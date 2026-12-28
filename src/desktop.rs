//! Native Desktop discovery and confirmed restart. Never target standalone CLI processes.
use crate::{
    model::{Error, Result},
    platform::{process_sid, wide},
};
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    ptr::null_mut,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Storage::Packaging::Appx::*,
    System::{Diagnostics::ToolHelp::*, RemoteDesktop::ProcessIdToSessionId, Threading::*},
    UI::WindowsAndMessaging::*,
};
const FAMILY: &str = "OpenAI.Codex_2p2nqsd0c76g0";
pub fn packages() -> Vec<PathBuf> {
    let mut paths = vec![];
    unsafe {
        let family = wide(FAMILY);
        let (mut n, mut size) = (0, 0);
        GetPackagesByPackageFamily(family.as_ptr(), &mut n, null_mut(), &mut size, null_mut());
        if n == 0 || n > 128 || size > 1_000_000 {
            return paths;
        }
        let mut names = vec![null_mut(); n as usize];
        let mut buf = vec![0u16; size as usize];
        if GetPackagesByPackageFamily(
            family.as_ptr(),
            &mut n,
            names.as_mut_ptr(),
            &mut size,
            buf.as_mut_ptr(),
        ) != 0
        {
            return paths;
        }
        for name in names.into_iter().take(n as usize) {
            let mut path = [0u16; 4096];
            let mut len = path.len() as u32;
            if GetPackagePathByFullName(name, &mut len, path.as_mut_ptr()) == 0 && len > 1 {
                paths.push(PathBuf::from(OsString::from_wide(
                    &path[..len as usize - 1],
                )));
            }
        }
    }
    paths.sort_by_cached_key(|p| {
        std::cmp::Reverse(
            p.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .split('_')
                .nth(1)
                .unwrap_or_default()
                .split('.')
                .filter_map(|v| v.parse::<u32>().ok())
                .collect::<Vec<_>>(),
        )
    });
    paths
}

fn same_desktop(path: &Path) -> bool {
    let path = path.to_string_lossy().to_lowercase();
    let Some(local) = std::env::var_os("LOCALAPPDATA") else {
        return false;
    };
    [r"Programs\Codex\Codex.exe", r"OpenAI\Codex\Codex.exe"]
        .iter()
        .any(|x| Path::new(&local).join(x).to_string_lossy().to_lowercase() == path)
}

#[derive(Clone, PartialEq, Eq, Debug)]
enum Launch {
    Store,
    Direct(PathBuf),
}
impl Launch {
    fn start(&self) -> Result<()> {
        let mut cmd = match self {
            Self::Store => {
                let sys = std::env::var_os("SystemRoot").ok_or(Error::Desktop)?;
                let mut cmd = std::process::Command::new(PathBuf::from(sys).join("explorer.exe"));
                cmd.arg(format!(r"shell:AppsFolder\{FAMILY}!App"));
                cmd
            }
            Self::Direct(path) => {
                let mut cmd = std::process::Command::new(path);
                cmd.current_dir(path.parent().ok_or(Error::Desktop)?);
                cmd
            }
        };
        cmd.spawn().map_err(|_| Error::Desktop)?;
        Ok(())
    }
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
struct Instance {
    pid: u32,
    handle: Handle,
    path: PathBuf,
    launch: Launch,
}
impl Instance {
    fn alive(&self) -> bool {
        unsafe { WaitForSingleObject(self.handle.0, 0) != WAIT_OBJECT_0 }
    }
    fn force_exit(&self) -> Result<()> {
        if !self.alive() {
            return Ok(());
        }
        // The original process handle stays alive across the grace period. Never act on a reused PID.
        unsafe {
            let h = OpenProcess(
                PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION,
                0,
                self.pid,
            );
            if h.is_null() {
                return if self.alive() {
                    Err(Error::Desktop)
                } else {
                    Ok(())
                };
            }
            let end = Handle(h);
            if !self.alive() {
                return Ok(());
            }
            if image_path(end.0)? != self.path || (TerminateProcess(end.0, 0) == 0 && self.alive())
            {
                return Err(Error::Desktop);
            }
        }
        Ok(())
    }
}

fn image_path(h: HANDLE) -> Result<PathBuf> {
    let mut buf = vec![0u16; 32768];
    let mut n = buf.len() as u32;
    if unsafe { QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut n) } == 0 {
        return Err(Error::Desktop);
    }
    Ok(PathBuf::from(OsString::from_wide(&buf[..n as usize])))
}

fn session(pid: u32) -> Option<u32> {
    let mut id = 0;
    (unsafe { ProcessIdToSessionId(pid, &mut id) } != 0).then_some(id)
}

unsafe extern "system" fn request_exit(hwnd: HWND, context: LPARAM) -> i32 {
    unsafe {
        let processes = &*(context as *const Vec<Instance>);
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if processes.iter().any(|app| app.pid == pid && app.alive())
            && GetWindow(hwnd, GW_OWNER).is_null()
        {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
    }
    1
}

#[derive(Default)]
pub struct Desktop {
    pub expected_source: Option<u64>,
    #[cfg(test)]
    fixture: Option<PathBuf>,
}

impl Desktop {
    pub fn for_switch(expected_source: Option<u64>) -> Self {
        Self {
            expected_source,
            #[cfg(test)]
            fixture: Some(PathBuf::new()), // Worker tests never target a real Desktop.
        }
    }
    fn installed(&self) -> Option<Launch> {
        #[cfg(test)]
        if let Some(path) = &self.fixture {
            return path.is_file().then(|| Launch::Direct(path.clone()));
        }
        if packages().iter().any(|p| {
            ["app/ChatGPT.exe", "app/Codex.exe"]
                .iter()
                .any(|name| p.join(name).is_file())
        }) {
            return Some(Launch::Store);
        }
        let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
        [r"Programs\Codex\Codex.exe", r"OpenAI\Codex\Codex.exe"]
            .iter()
            .map(|s| root.join(s))
            .find(|p| p.is_file())
            .map(Launch::Direct)
    }
    fn candidate(&self, name: &str) -> bool {
        #[cfg(test)]
        if self.fixture.is_some() {
            return name.eq_ignore_ascii_case("orbit-desktop-fixture.exe");
        }
        matches!(name, "codex.exe" | "chatgpt.exe")
    }
    fn identify(&self, path: &Path, h: HANDLE, bundles: &[PathBuf]) -> Option<Launch> {
        #[cfg(test)]
        if let Some(expected) = &self.fixture {
            return (path == expected).then(|| Launch::Direct(expected.clone()));
        }
        if same_desktop(path) {
            return Some(Launch::Direct(path.to_owned()));
        }
        let app = path.parent()?;
        if !app.file_name()?.eq_ignore_ascii_case("app") {
            return None;
        }
        let root = app.parent()?;
        let mut buf = [0u16; 512];
        let mut n = buf.len() as u32;
        let member = unsafe { GetPackageFamilyName(h, &mut n, buf.as_mut_ptr()) } == 0
            && n > 1
            && String::from_utf16_lossy(&buf[..n as usize - 1]).eq_ignore_ascii_case(FAMILY);
        (member
            || bundles
                .iter()
                .any(|p| p.as_os_str().eq_ignore_ascii_case(root.as_os_str())))
        .then_some(Launch::Store)
    }

    fn instances(&self) -> Result<Vec<Instance>> {
        let mut found = Vec::new();
        let bundles = packages();
        unsafe {
            let me = session(GetCurrentProcessId()).ok_or(Error::Desktop)?;
            let sid = process_sid(GetCurrentProcess())?;
            let raw = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if raw == INVALID_HANDLE_VALUE {
                return Err(Error::Desktop);
            }
            let snap = Handle(raw);
            let mut row = PROCESSENTRY32W {
                dwSize: size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut more = Process32FirstW(snap.0, &mut row);
            while more != 0 {
                let end = row
                    .szExeFile
                    .iter()
                    .position(|c| *c == 0)
                    .unwrap_or(row.szExeFile.len());
                let name = String::from_utf16_lossy(&row.szExeFile[..end]).to_lowercase();
                let pid = row.th32ProcessID;
                if self.candidate(&name) && session(pid) == Some(me) {
                    let h = OpenProcess(
                        PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                        0,
                        pid,
                    );
                    if h.is_null() {
                        if GetLastError() != ERROR_INVALID_PARAMETER {
                            return Err(Error::Desktop);
                        }
                    } else {
                        let handle = Handle(h);
                        if WaitForSingleObject(h, 0) == WAIT_TIMEOUT {
                            let path = image_path(h)?;
                            if let Some(launch) = self.identify(&path, h, &bundles)
                                && process_sid(h)? == sid
                            {
                                found.push(Instance {
                                    pid,
                                    handle,
                                    path,
                                    launch,
                                });
                            }
                        }
                    }
                }
                more = Process32NextW(snap.0, &mut row);
            }
            if GetLastError() != ERROR_NO_MORE_FILES {
                return Err(Error::Desktop);
            }
        }
        Ok(found)
    }
    fn close_group(&self, apps: &Vec<Instance>, cancel: &AtomicBool) -> Result<()> {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        unsafe {
            EnumWindows(Some(request_exit), apps as *const _ as isize);
        }
        let until = Instant::now() + Duration::from_secs(4);
        while apps.iter().any(Instance::alive) && Instant::now() < until {
            if cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            thread::sleep(Duration::from_millis(75));
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        if self.expected_source.is_some() && apps.iter().any(Instance::alive) {
            return Err(Error::Desktop);
        }
        for app in apps {
            app.force_exit()?
        }
        let until = Instant::now() + Duration::from_secs(8);
        while apps.iter().any(Instance::alive) {
            if Instant::now() >= until {
                return Err(Error::Desktop);
            }
            thread::sleep(Duration::from_millis(80));
        }
        Ok(())
    }

    fn stop(&self, apps: &Vec<Instance>, cancel: &AtomicBool) -> Result<()> {
        self.close_group(apps, cancel)?;
        // A tray helper can be created after the initial process snapshot.
        // Require a quiet interval and allow just one additional close of that installation.
        let mut retried = false;
        loop {
            let mut remaining = self.instances()?;
            if remaining.is_empty() {
                thread::sleep(Duration::from_millis(280));
                remaining = self.instances()?;
                if remaining.is_empty() {
                    return Ok(());
                }
            }
            if retried
                || remaining
                    .iter()
                    .any(|p| p.launch != apps[0].launch || p.path != apps[0].path)
            {
                return Err(Error::Conflict);
            }
            retried = true;
            self.close_group(&remaining, cancel)?;
        }
    }

    fn open_checked(&self, launch: &Launch) -> Result<()> {
        launch.start()?;
        let until = Instant::now() + Duration::from_secs(15);
        while Instant::now() < until {
            thread::sleep(Duration::from_millis(240));
            if let Ok(list) = self.instances()
                && list.iter().any(|p| p.launch == *launch && p.alive())
            {
                thread::sleep(Duration::from_millis(650));
                if list.iter().any(|p| p.launch == *launch && p.alive()) {
                    return Ok(());
                }
            }
        }
        Err(Error::Desktop)
    }

    /// Automatic switches require an unchanged active account and a graceful exit.
    pub fn switch(
        &self,
        db: &mut crate::store::Vault,
        id: u64,
        cancel: &AtomicBool,
        mut post: impl FnMut(crate::engine::Notice),
    ) -> Result<crate::engine::Notice> {
        use crate::{engine::Notice, model::Provider};
        if db.provider(id)? != Provider::Codex {
            return Err(Error::Mismatch);
        }
        let previous = db.preflight(id)?;
        if self.expected_source.is_some() && previous != self.expected_source {
            return Err(Error::Conflict);
        }
        let apps = self.instances()?;
        let launch = apps
            .first()
            .map(|a| a.launch.clone())
            .or_else(|| self.installed());
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        if !apps.is_empty() {
            if apps.iter().any(|app| Some(&app.launch) != launch.as_ref()) {
                return Err(Error::Conflict);
            }
            post(Notice::Waiting);
            if let Err(e) = self.stop(&apps, cancel) {
                if let Some(app) = &launch
                    && self.instances().is_ok_and(|l| l.is_empty())
                {
                    let _ = app.start();
                }
                return Err(e);
            }
        }
        let result = if cancel.load(Ordering::Acquire) {
            Err(Error::Cancelled)
        } else {
            self.instances().and_then(|list| {
                if list.is_empty() {
                    db.switch_checked(id, previous)
                } else {
                    Err(Error::Conflict)
                }
            })
        };
        if let Err(err) = result {
            if !apps.is_empty()
                && let Some(app) = launch
                && self.instances().is_ok_and(|l| l.is_empty())
            {
                let _ = app.start();
            }
            return Err(err);
        }
        let mut outcome = Notice::Switched;
        if let Some(app) = launch {
            post(Notice::Opening);
            if self.open_checked(&app).is_err() {
                outcome = Notice::Reopen;
            }
        }
        if db.active_id(Provider::Codex)? != Some(id) {
            return Err(Error::Mismatch);
        }
        Ok(outcome)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        credential::fixture,
        engine::Notice,
        model::Provider,
        platform::Scratch,
        store::{Locations, Vault},
    };
    use std::fs;
    const P: Provider = Provider::Codex;

    struct Demo {
        temp: Scratch,
        desktop: Desktop,
        db: Vault,
        id: u64,
    }
    impl Demo {
        fn new(mode: &str) -> Self {
            let temp = Scratch::new(&std::env::temp_dir()).unwrap();
            let root = &temp.0;
            let exe = root.join("orbit-desktop-fixture.exe");
            let binary = std::env::var_os("ORBIT_TEST_DESKTOP").expect("run scripts/verify.ps1");
            fs::copy(binary, &exe).unwrap();
            fs::write(root.join("fixture-mode"), mode).unwrap();
            let mut db = Vault::open(Locations::isolated(root)).unwrap();
            let first = db.register(P, fixture("original")).unwrap();
            let id = db.register(P, fixture("target")).unwrap();
            db.switch(first).unwrap();
            Self {
                temp,
                desktop: Desktop {
                    fixture: Some(exe),
                    ..Default::default()
                },
                db,
                id,
            }
        }
        fn start(&self) {
            self.desktop
                .open_checked(&self.desktop.installed().unwrap())
                .unwrap();
            assert!(self.seen().ends_with(" original"));
        }
        fn seen(&self) -> String {
            fs::read_to_string(self.temp.0.join("seen")).unwrap()
        }
        fn switch(&mut self) -> Result<Notice> {
            self.desktop
                .switch(&mut self.db, self.id, &AtomicBool::new(false), |_| {})
        }
    }
    impl Drop for Demo {
        fn drop(&mut self) {
            let _ = fs::write(self.temp.0.join("finish"), "done");
            for _ in 0..40 {
                if self.desktop.instances().is_ok_and(|v| v.is_empty()) {
                    break;
                }
                thread::sleep(Duration::from_millis(50));
            }
        }
    }

    #[test]
    #[ignore = "requires a locally built mock desktop"]
    fn desktop_flow_running_and_unrelated_process() {
        let other = Demo::new("exit");
        other.start();
        let mut d = Demo::new("exit");
        d.start();
        assert_eq!(d.switch(), Ok(Notice::Switched));
        assert!(d.temp.0.join("close-requested").is_file());
        assert!(d.seen().ends_with(" target"));
        assert_eq!(d.db.active_id(P), Ok(Some(d.id)));
        assert!(!other.temp.0.join("close-requested").exists());
        assert_eq!(other.desktop.instances().unwrap().len(), 1);
    }
    #[test]
    #[ignore = "requires a locally built mock desktop"]
    fn desktop_flow_closed_and_cli_only() {
        let mut d = Demo::new("exit");
        assert_eq!(d.switch(), Ok(Notice::Switched));
        assert!(d.seen().ends_with(" target"));
        let mut no_app = Demo::new("exit");
        fs::remove_file(no_app.desktop.fixture.as_ref().unwrap()).unwrap();
        assert_eq!(no_app.switch(), Ok(Notice::Switched));
        assert!(!no_app.temp.0.join("seen").exists());
    }
    #[test]
    #[ignore = "requires a locally built mock desktop"]
    fn desktop_flow_automatic_graceful_switch() {
        let mut d = Demo::new("exit");
        d.start();
        d.desktop.expected_source = Some(1);
        assert_eq!(d.switch(), Ok(Notice::Switched));
        assert_eq!(d.db.active_id(P), Ok(Some(d.id)));
        assert!(d.seen().ends_with(" target"));
    }
    #[test]
    #[ignore = "requires a locally built mock desktop"]
    fn desktop_flow_automatic_never_forces_exit() {
        let mut d = Demo::new("tray");
        d.start();
        d.desktop.expected_source = Some(10);
        assert_eq!(d.switch(), Err(Error::Conflict));
        d.desktop.expected_source = Some(1);
        assert_eq!(d.switch(), Err(Error::Desktop));
        assert_eq!(d.db.active_id(P), Ok(Some(1)));
        assert!(!d.desktop.instances().unwrap().is_empty());
    }
    #[test]
    #[ignore = "requires a locally built mock desktop"]
    fn desktop_flow_tray_and_cancel() {
        let mut d = Demo::new("tray");
        d.start();
        let previous = d.seen();
        let flag = AtomicBool::new(false);
        let r = d.desktop.switch(&mut d.db, d.id, &flag, |notice| {
            if notice == Notice::Waiting {
                flag.store(true, Ordering::Release);
            }
        });
        assert_eq!(r, Err(Error::Cancelled));
        assert_eq!(d.seen(), previous);
        assert!(!d.temp.0.join("close-requested").exists());
        assert_eq!(d.db.active_id(P), Ok(Some(1)));
        assert_eq!(d.switch(), Ok(Notice::Switched));
        assert!(d.temp.0.join("close-requested").exists());
        assert!(d.seen().ends_with(" target"));
    }
    #[test]
    #[ignore = "requires a locally built mock desktop"]
    fn desktop_flow_new_tray_helper() {
        let mut d = Demo::new("respawn");
        d.start();
        assert_eq!(d.switch(), Ok(Notice::Switched));
        assert!(d.temp.0.join("respawned").is_file());
        assert!(d.seen().ends_with(" target"));
        assert_eq!(d.db.active_id(P), Ok(Some(d.id)));
    }

    #[test]
    #[ignore = "requires a locally built mock desktop"]
    fn desktop_flow_block_unmanaged_and_recover_commit() {
        let mut d = Demo::new("exit");
        d.start();
        let path = d.db.paths.codex.join("auth.json");
        fs::write(&path, fixture("unexpected")).unwrap();
        assert_eq!(d.switch(), Err(Error::Unmanaged));
        assert!(!d.temp.0.join("close-requested").exists());
        fs::write(&path, fixture("original")).unwrap();
        let vault = d.db.paths.root.join("profiles.vault");
        fs::remove_file(&vault).unwrap();
        fs::create_dir(vault).unwrap();
        let before = d.seen();
        assert_eq!(d.switch(), Err(Error::Storage));
        for _ in 0..100 {
            if d.seen() != before {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        assert_ne!(d.seen(), before);
        assert!(d.seen().ends_with(" original"));
        assert_eq!(d.db.active_id(P), Ok(Some(1)));
    }
    #[test]
    #[ignore = "read-only probe for a running Codex Desktop"]
    fn detects_running_desktop() {
        let desktop = Desktop::default();
        let apps = desktop.instances().unwrap();
        assert!(!apps.is_empty());
        assert_eq!(desktop.installed().as_ref(), Some(&apps[0].launch));
    }
    #[test]
    fn does_not_match_standalone_cli() {
        assert!(!same_desktop(Path::new(
            r"C:\tmp\WindowsApps\OpenAI.Codex_123\app\ChatGPT.exe"
        )));
        assert!(!same_desktop(Path::new(
            r"C:\Program Files\WindowsApps\OpenAI.Codex_123\app\resources\codex.exe"
        )));
        assert!(!same_desktop(Path::new(r"C:\sample\Codex.exe")));
    }
}
