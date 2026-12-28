//! One operation, one isolated home, one bounded process lifetime. Never log child output.
use crate::{credential, desktop, model::*, platform as os, quota};
use serde_json::{Value, json};
use std::{
    env,
    io::{BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
const MAX_LINE: u64 = 2 * 1024 * 1024;
const STEP: Duration = Duration::from_millis(60);
const READ_TIMEOUT: Duration = Duration::from_secs(28);

pub fn file(dir: &Path, p: Provider) -> PathBuf {
    if p == Provider::Codex {
        dir.join(p.filename())
    } else {
        dir.join(".gemini/antigravity-cli").join(p.filename())
    }
}
pub(crate) fn locate(p: Provider) -> Result<PathBuf> {
    let codex = p == Provider::Codex;
    let key = if codex {
        "CODEX_CLI_PATH"
    } else {
        "ANTIGRAVITY_EXECUTABLE"
    };
    let mut candidates = Vec::new();
    let mut names = if codex {
        vec!["codex.exe".to_string()]
    } else {
        vec!["antigravity.exe".into(), "agy.exe".into()]
    };
    if let Some(path) = env::var_os(key).filter(|s| !s.is_empty()) {
        let path = PathBuf::from(path);
        if path.is_absolute() {
            if path.is_file()
                && path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
            {
                return Ok(path);
            }
            return Err(Error::NoCli);
        }
        if path.components().count() != 1 {
            return Err(Error::NoCli);
        }
        names = vec![path.with_extension("exe").to_string_lossy().into_owned()];
    } else if codex && let Some(local) = env::var_os("LOCALAPPDATA") {
        let bin = Path::new(&local).join("OpenAI/Codex/bin");
        let mut installed: Vec<_> = std::fs::read_dir(&bin)
            .into_iter()
            .flatten()
            .flatten()
            .map(|s| s.path().join("codex.exe"))
            .filter(|x| x.is_file())
            .collect();
        installed.sort_by_cached_key(|p| {
            std::cmp::Reverse(p.metadata().and_then(|m| m.modified()).ok())
        });
        candidates.extend(installed);
        candidates.extend(
            desktop::packages()
                .iter()
                .map(|x| x.join("app/resources/codex.exe")),
        );
        candidates.push(bin.join("codex.exe"));
    }
    for dir in
        env::split_paths(&env::var_os("PATH").unwrap_or_default()).filter(|s| s.is_absolute())
    {
        for name in &names {
            candidates.push(dir.join(name));
        }
        if codex {
            for suffix in ["vendor", "node_modules/@openai/codex-win32-x64/vendor"] {
                candidates.push(
                    dir.join("node_modules/@openai/codex")
                        .join(suffix)
                        .join("x86_64-pc-windows-msvc/codex/codex.exe"),
                );
            }
        }
    }
    if !codex && let Some(home) = env::var_os("USERPROFILE") {
        for bin in [".local/bin", ".antigravity/bin", "bin"] {
            for name in &names {
                candidates.push(Path::new(&home).join(bin).join(name));
            }
        }
    }
    candidates
        .into_iter()
        .find(|x| os::executable(x))
        .ok_or(Error::NoCli)
}

fn command(dir: &Path, p: Provider) -> Result<Command> {
    let mut cmd = Command::new(locate(p)?);
    cmd.creation_flags(CREATE_NO_WINDOW)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for (key, _) in env::vars_os() {
        let name = key.to_string_lossy().to_ascii_uppercase();
        if [
            "CODEX_",
            "OPENAI_",
            "AGY_",
            "ANTIGRAVITY_",
            "SSH_",
            "GEMINI_",
            "GOOGLE_",
            "CHATGPT_",
        ]
        .iter()
        .any(|prefix| name.starts_with(prefix))
        {
            cmd.env_remove(key);
        }
    }
    cmd.env("HOME", dir).env("USERPROFILE", dir);
    if p == Provider::Codex {
        cmd.env("CODEX_HOME", dir);
        for cfg in [
            r#"cli_auth_credentials_store="file""#,
            "features.plugins=false",
            "features.remote_plugin=false",
            "features.apps=false",
            "features.shell_snapshot=false",
        ] {
            cmd.args(["-c", cfg]);
        }
    } else {
        cmd.env("AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "1")
            .env("AGY_CLI_DISABLE_AUTO_UPDATE", "true")
            .env("AGY_UNIFIED_LOGIN", "0");
    }
    Ok(cmd)
}

struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        self.0.stdin.take();
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
fn check(cancel: &AtomicBool, deadline: Instant) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(Error::Cancelled)
    } else if Instant::now() >= deadline {
        Err(Error::Timeout)
    } else {
        Ok(())
    }
}

fn run(mut cmd: Command, cancel: &AtomicBool, login: bool) -> Result<Vec<u8>> {
    let end = Instant::now()
        + if login {
            Duration::from_secs(300)
        } else {
            READ_TIMEOUT
        };
    let mut child = Process(cmd.spawn().map_err(|_| Error::NoCli)?);
    let out = child.0.stdout.take().ok_or(Error::NoCli)?;
    let (send, recv) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if out.take(MAX_LINE + 1).read_to_end(&mut bytes).is_ok()
            && bytes.len() <= MAX_LINE as usize
        {
            let _ = send.send(bytes);
        }
    });
    loop {
        check(cancel, end)?;
        if let Some(status) = child.0.try_wait()? {
            if !status.success() {
                return Err(if login { Error::Login } else { Error::Quota });
            }
            return recv
                .recv_timeout(Duration::from_secs(1))
                .map_err(|_| Error::Quota);
        }
        thread::sleep(STEP);
    }
}

pub fn login(root: &Path, p: Provider, cancel: &AtomicBool) -> Result<Vec<u8>> {
    let dir = os::Scratch::new(root)?;
    let mut cmd = command(&dir.0, p)?;
    cmd.arg("login");
    run(cmd, cancel, true)?;
    let bytes = os::read(&file(&dir.0, p), credential::MAX)?.ok_or(Error::Login)?;
    credential::parse(p, &bytes)?;
    Ok(bytes)
}

struct Rpc<'a> {
    proc: Process,
    lines: mpsc::Receiver<Value>,
    cancel: &'a AtomicBool,
    deadline: Instant,
    seq: u32,
}
impl<'a> Rpc<'a> {
    fn start(mut cmd: Command, cancel: &'a AtomicBool) -> Result<Self> {
        let mut proc = Process(
            cmd.arg("app-server")
                .stdin(Stdio::piped())
                .spawn()
                .map_err(|_| Error::NoCli)?,
        );
        let stdout = proc.0.stdout.take().ok_or(Error::NoCli)?;
        let (tx, lines) = mpsc::sync_channel(16);
        thread::spawn(move || {
            let mut input = BufReader::new(stdout);
            loop {
                let mut buf = vec![];
                match input
                    .by_ref()
                    .take(MAX_LINE + 1)
                    .read_until(b'\n', &mut buf)
                {
                    Ok(n) if n > 0 && n <= MAX_LINE as usize => {}
                    _ => break,
                }
                if let Ok(v) = serde_json::from_slice::<Value>(&buf)
                    && tx.send(v).is_err()
                {
                    break;
                }
            }
        });
        let mut rpc = Self {
            proc,
            lines,
            cancel,
            deadline: Instant::now() + READ_TIMEOUT,
            seq: 0,
        };
        rpc.call("initialize",json!({"clientInfo":{"name":"codex_orbit","title":"Orbit","version":env!("CARGO_PKG_VERSION")}}))?;
        rpc.send(&json!({"method":"initialized"}))?;
        Ok(rpc)
    }
    fn send(&mut self, v: &Value) -> Result<()> {
        let pipe = self.proc.0.stdin.as_mut().ok_or(Error::Quota)?;
        writeln!(pipe, "{v}").map_err(|_| Error::Quota)?;
        pipe.flush().map_err(|_| Error::Quota)
    }
    fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        let mut alternate = false;
        loop {
            self.seq += 1;
            let mut request = json!({"method":method,"id":self.seq});
            if !alternate {
                request["params"] = params.clone()
            }
            self.send(&request)?;
            loop {
                check(self.cancel, self.deadline)?;
                let msg = match self.lines.recv_timeout(STEP) {
                    Ok(v) => v,
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    _ => return Err(Error::Quota),
                };
                if msg["id"] != self.seq || msg.get("method").is_some() {
                    continue;
                }
                if !alternate
                    && msg["error"]["code"] == -32602
                    && matches!(method, "account/read" | "account/rateLimits/read")
                {
                    alternate = true;
                    break;
                }
                return msg.get("result").cloned().ok_or(Error::Quota);
            }
        }
    }
}
pub fn usage(dir: &Path, p: Provider, expected: &Identity, cancel: &AtomicBool) -> Result<Usage> {
    let mut cmd = command(dir, p)?;
    if p == Provider::Antigravity {
        cmd.args(["usage", "--json"]);
        let bytes = run(cmd, cancel, false)?;
        let data = serde_json::from_slice(&bytes).map_err(|_| Error::Quota)?;
        return quota::antigravity(&data);
    }
    let mut rpc = Rpc::start(cmd, cancel)?;
    let account = rpc.call("account/read", json!({"refreshToken":false}))?;
    if account["account"].is_null() {
        return Err(Error::Login);
    }
    let limits = rpc.call("account/rateLimits/read", json!({}))?;
    quota::codex(&account, &limits, expected)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires installed CLI; only operates inside an empty temporary home"]
    fn installed_codex() {
        let session = os::Scratch::new(&env::temp_dir()).unwrap();
        let cancel = AtomicBool::new(false);
        let mut rpc = Rpc::start(command(&session.0, Provider::Codex).unwrap(), &cancel).unwrap();
        let result = rpc
            .call("account/read", json!({"refreshToken":false}))
            .unwrap();
        assert!(result["account"].is_null());
    }
}
