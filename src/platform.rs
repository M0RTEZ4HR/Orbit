//! The only filesystem primitives allowed to handle a credential. No shell commands.
use crate::model::{Error, Result};
use std::{
    ffi::{OsStr, c_void},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::FromRawHandle,
    },
    path::{Component, Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authorization::*, Credentials::*, Cryptography::*, *},
    Storage::FileSystem::*,
    System::Threading::*,
};

pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

pub fn executable(path: &Path) -> bool {
    path.is_file()
        && OpenOptions::new()
            .access_mode(FILE_EXECUTE)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .open(path)
            .is_ok()
}

struct Local(*mut c_void);
impl Drop for Local {
    fn drop(&mut self) {
        unsafe {
            LocalFree(self.0);
        }
    }
}

fn current_sid() -> Result<String> {
    process_sid(unsafe { GetCurrentProcess() })
}
pub fn process_sid(process: HANDLE) -> Result<String> {
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            return Err(Error::Privacy);
        }
        let mut len = 0;
        GetTokenInformation(token, TokenUser, null_mut(), 0, &mut len);
        if len < size_of::<TOKEN_USER>() as u32 {
            CloseHandle(token);
            return Err(Error::Privacy);
        }
        let mut storage = vec![0usize; (len as usize).div_ceil(size_of::<usize>())];
        let info = storage.as_mut_ptr().cast::<TOKEN_USER>();
        let ok = GetTokenInformation(token, TokenUser, info.cast(), len, &mut len);
        CloseHandle(token);
        let mut raw = null_mut();
        if ok == 0 || ConvertSidToStringSidW((*info).User.Sid, &mut raw) == 0 {
            return Err(Error::Privacy);
        }
        let _owned = Local(raw.cast());
        let mut n = 0;
        while *raw.add(n) != 0 {
            n += 1;
        }
        Ok(String::from_utf16_lossy(std::slice::from_raw_parts(raw, n)))
    }
}

fn descriptor() -> Result<Local> {
    let s = wide(format!("D:P(A;OICI;FA;;;{})", current_sid()?));
    let mut sd = null_mut();
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(s.as_ptr(), 1, &mut sd, null_mut())
    } == 0
    {
        return Err(Error::Privacy);
    }
    Ok(Local(sd))
}
impl Local {
    fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0,
            bInheritHandle: 0,
        }
    }
}

/// Check every existing component. Never accept UNC, relative, parent, ADS or junction paths.
pub fn check(path: &Path) -> Result<()> {
    if !path.is_absolute() {
        return Err(Error::Privacy);
    }
    let mut part = PathBuf::new();
    for c in path.components() {
        match c {
            Component::Prefix(p) if matches!(p.kind(), std::path::Prefix::Disk(_)) => {
                part.push(c);
                continue;
            }
            Component::RootDir => {}
            Component::Normal(n) if !n.to_string_lossy().contains(':') => {}
            _ => return Err(Error::Privacy),
        }
        part.push(c);
        match fs::symlink_metadata(&part) {
            Ok(m) if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 => {
                return Err(Error::Privacy);
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err(Error::Storage),
        }
    }
    Ok(())
}

pub fn private_dir(path: &Path) -> Result<()> {
    check(path)?;
    if path.is_dir() {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        private_dir(parent)?;
    }
    let sd = descriptor()?;
    if unsafe { CreateDirectoryW(wide(path).as_ptr(), &sd.attributes()) } == 0 {
        return Err(Error::Privacy);
    }
    check(path)
}

pub fn read(path: &Path, max: usize) -> Result<Option<Vec<u8>>> {
    check(path)?;
    let f = match OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
    {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(Error::Storage),
    };
    let m = f.metadata()?;
    if !m.is_file()
        || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || m.len() > max as u64
    {
        return Err(Error::Privacy);
    }
    let mut buf = Vec::with_capacity(m.len() as usize);
    f.take(max as u64 + 1).read_to_end(&mut buf)?;
    if buf.len() > max {
        return Err(Error::Storage);
    }
    Ok(Some(buf))
}

pub fn nonce() -> Result<String> {
    let mut b = [0u8; 16];
    if unsafe {
        BCryptGenRandom(
            null_mut(),
            b.as_mut_ptr(),
            16,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    } != 0
    {
        return Err(Error::Privacy);
    }
    Ok(format!("{:032x}", u128::from_ne_bytes(b)))
}

pub fn atomic(path: &Path, data: &[u8]) -> Result<()> {
    check(path)?;
    let dir = path.parent().ok_or(Error::Storage)?;
    private_dir(dir)?;
    let tmp = dir.join(format!(".orbit-{}.tmp", nonce()?));
    let sd = descriptor()?;
    let handle = unsafe {
        CreateFileW(
            wide(&tmp).as_ptr(),
            GENERIC_WRITE,
            0,
            &sd.attributes(),
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(Error::Storage);
    }
    let result = (|| {
        let mut file = unsafe { File::from_raw_handle(handle) };
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        check(path)?;
        if unsafe {
            MoveFileExW(
                wide(&tmp).as_ptr(),
                wide(path).as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        } == 0
        {
            return Err(Error::Storage);
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

pub fn protect(input: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    let blob = CRYPT_INTEGER_BLOB {
        cbData: input.len().try_into().map_err(|_| Error::Storage)?,
        pbData: input.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &blob,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &blob,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 || out.pbData.is_null() {
            return Err(Error::Privacy);
        }
        let _owned = Local(out.pbData.cast());
        let buf = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let v = buf.to_vec();
        if !encrypt {
            for b in buf {
                std::ptr::write_volatile(b, 0)
            }
        }
        Ok(v)
    }
}

const AGY: &str = "gemini:antigravity";
pub fn keyring_read() -> Result<Option<Vec<u8>>> {
    unsafe {
        let mut p = null_mut();
        if CredReadW(wide(AGY).as_ptr(), CRED_TYPE_GENERIC, 0, &mut p) == 0 {
            return if GetLastError() == ERROR_NOT_FOUND {
                Ok(None)
            } else {
                Err(Error::Storage)
            };
        }
        let result = if (*p).CredentialBlob.is_null() || (*p).CredentialBlobSize == 0 {
            Err(Error::Invalid)
        } else {
            Ok(Some(
                std::slice::from_raw_parts((*p).CredentialBlob, (*p).CredentialBlobSize as usize)
                    .to_vec(),
            ))
        };
        CredFree(p.cast());
        result
    }
}
pub fn keyring_write(value: Option<&[u8]>) -> Result<()> {
    let mut name = wide(AGY);
    let mut user = wide("antigravity");
    let ok = unsafe {
        if let Some(bytes) = value {
            let record = CREDENTIALW {
                Type: CRED_TYPE_GENERIC,
                TargetName: name.as_mut_ptr(),
                UserName: user.as_mut_ptr(),
                CredentialBlob: bytes.as_ptr().cast_mut(),
                CredentialBlobSize: bytes.len() as u32,
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                ..Default::default()
            };
            CredWriteW(&record, 0) != 0
        } else {
            CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) != 0
                || GetLastError() == ERROR_NOT_FOUND
        }
    };
    if ok { Ok(()) } else { Err(Error::Storage) }
}

pub struct Scratch(pub PathBuf);
impl Scratch {
    pub fn new(parent: &Path) -> Result<Self> {
        private_dir(parent)?;
        let dir = parent.join(format!("session-{}", nonce()?));
        private_dir(&dir)?;
        Ok(Self(dir))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        if check(&self.0).is_ok() {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip_invalid_input_and_atomic_replacement() {
        let tmp = Scratch::new(&std::env::temp_dir()).unwrap();
        let path = tmp.0.join("fixture");
        let cipher = protect(b"local fixture", true).unwrap();
        assert_eq!(protect(&cipher, false).unwrap(), b"local fixture");
        assert!(protect(b"not a vault", false).is_err());
        atomic(&path, b"one").unwrap();
        atomic(&path, b"two").unwrap();
        assert_eq!(read(&path, 10).unwrap().unwrap(), b"two");
        assert!(read(&path, 1).is_err());
        assert!(check(&tmp.0.join("..").join("outside")).is_err());
        assert!(check(&tmp.0.join("missing").join("..").join("outside")).is_err());
        assert!(check(Path::new("relative")).is_err());
    }
    #[test]
    #[ignore = "manual storage comparison"]
    fn compare_layouts() {
        use std::time::Instant;
        let tmp = Scratch::new(&std::env::temp_dir()).unwrap();
        let seed = vec![b'x'; 4096];
        for count in [1, 8, 32] {
            for strategy in ["individual", "snapshot", "journal"] {
                let mut cost = Vec::new();
                for _ in 0..21 {
                    let t = Instant::now();
                    match strategy {
                        "individual" => {
                            for i in 0..count {
                                atomic(&tmp.0.join(i.to_string()), &protect(&seed, true).unwrap())
                                    .unwrap();
                            }
                        }
                        "snapshot" => atomic(
                            &tmp.0.join("s"),
                            &protect(&seed.repeat(count), true).unwrap(),
                        )
                        .unwrap(),
                        _ => {
                            let mut log = OpenOptions::new()
                                .create(true)
                                .append(true)
                                .open(tmp.0.join("journal"))
                                .unwrap();
                            for _ in 0..count {
                                let bytes = protect(&seed, true).unwrap();
                                log.write_all(&(bytes.len() as u32).to_le_bytes()).unwrap();
                                log.write_all(&bytes).unwrap();
                            }
                            log.sync_all().unwrap();
                        }
                    }
                    cost.push(t.elapsed().as_micros());
                }
                cost.sort();
                println!("{strategy} n={count} p50={} p95={} us", cost[10], cost[19]);
            }
        }
    }
}
