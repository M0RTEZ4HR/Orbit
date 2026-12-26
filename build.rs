//! Build a multi-resolution icon from our two quota arcs with subpixel sampling.
use std::{env, fs, path::PathBuf, process::Command};

fn sample(x: f64, y: f64) -> [u8; 4] {
    let r = x.hypot(y);
    let a = (y.atan2(x) + std::f64::consts::TAU) % std::f64::consts::TAU;
    let d = |x: f64, y: f64| (x.abs() - 0.60).max(0.).hypot((y.abs() - 0.60).max(0.));
    let color = if (x - 0.46).hypot(y + 0.46) < 0.132
        || ((r - 0.65).abs() < 0.09 && !(4.99..5.99).contains(&a))
    {
        [0x61, 0xed, 0xcc]
    } else if (r - 0.34).abs() < 0.09 && !(1.68..2.68).contains(&a) {
        [0xae, 0xa1, 0xff]
    } else if d(x, y) < 0.36 {
        [0x10, 0x17, 0x23]
    } else {
        return [0; 4];
    };
    [color[2], color[1], color[0], 255]
}
fn icon() -> Vec<u8> {
    let sizes = [16u32, 20, 24, 32, 48, 64, 128, 256];
    let mut bytes = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut frames = vec![];
    for n in sizes {
        let mut data = Vec::new();
        for v in [40, n, 2 * n, 0x00200001, 0, n * n * 4, 0, 0, 0, 0] {
            data.extend(v.to_le_bytes())
        }
        for y in (0..n).rev() {
            for x in 0..n {
                let mut sum = [0u32; 4];
                for i in 0..4 {
                    for j in 0..4 {
                        let unit = |a: u32, b: u32| {
                            (f64::from(4 * a + b) + 0.5) / (2. * f64::from(n)) - 1.
                        };
                        let pixel = sample(unit(x, i), unit(y, j));
                        for c in 0..4 {
                            sum[c] += u32::from(pixel[c]);
                        }
                    }
                }
                let samples = (sum[3] / 255).max(1);
                data.extend(sum[..3].iter().map(|v| (v / samples) as u8));
                data.push((sum[3] / 16) as u8);
            }
        }
        data.resize(data.len() + (n.div_ceil(32) * 4 * n) as usize, 0);
        bytes.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        bytes.extend((data.len() as u32).to_le_bytes());
        bytes.extend(((6 + 16 * sizes.len() + frames.len()) as u32).to_le_bytes());
        frames.extend(data);
    }
    bytes.extend(frames);
    bytes
}
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(dir.join("orbit.ico"), icon()).unwrap();
    let version = env!("CARGO_PKG_VERSION");
    let tuple = version.replace('.', ",");
    fs::write(
        dir.join("orbit.rc"),
        format!(
            r#"1 ICON "orbit.ico"
1 VERSIONINFO
FILEVERSION {tuple},0
PRODUCTVERSION {tuple},0
FILEOS 0x40004
FILETYPE 1
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904B0"
  BEGIN
   VALUE "CompanyName", "M0RTEZ4HR\0"
   VALUE "FileDescription", "Orbit - Codex Profile Hub\0"
   VALUE "FileVersion", "{version}\0"
   VALUE "ProductVersion", "{version}\0"
   VALUE "LegalCopyright", "Copyright (c) 2026 M0RTEZ4HR\0"
   VALUE "OriginalFilename", "Orbit.exe\0"
   VALUE "ProductName", "Orbit\0"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x0409, 1200
 END
END"#
        ),
    )
    .unwrap();
    let root = PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap_or_default())
        .join(r"Windows Kits\10\bin");
    let rc = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join(r"x64\rc.exe"))
        .filter(|p| p.is_file())
        .max()
        .unwrap_or_else(|| "rc.exe".into());
    let ok = Command::new(rc)
        .current_dir(&dir)
        .args(["/nologo", "/fo", "orbit.res", "orbit.rc"])
        .status()
        .expect("Install the Windows SDK");
    assert!(ok.success());
    println!("cargo:rustc-link-arg={}", dir.join("orbit.res").display());
}
