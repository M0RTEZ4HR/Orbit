//! Private stdio connection to the user's local Codex app-server.
//! Only metadata and state transitions leave this module. No transcripts are logged.
use crate::{
    cli,
    model::{Error, Provider, Result, clean},
};
use serde_json::{Value, json};
use std::{
    env,
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        process::CommandExt,
    },
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

#[derive(Default, Clone)]
pub struct Catalog {
    pub models: Vec<Model>,
    pub chats: Vec<Chat>,
}

#[derive(Default, Clone)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub efforts: Vec<String>,
    pub default_effort: String,
    pub is_default: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Activity {
    #[default]
    Unknown,
    Idle,
    Running,
    LikelyRunning,
    Waiting,
    Completed,
    Interrupted,
    Failed,
}

impl Activity {
    pub fn active(self) -> bool {
        matches!(self, Self::Running | Self::LikelyRunning | Self::Waiting)
    }

    fn from_status(status: &Value) -> Self {
        match status["type"].as_str() {
            Some("active")
                if status["activeFlags"].as_array().is_some_and(|flags| {
                    flags.iter().any(|f| {
                        matches!(f.as_str(), Some("waitingOnApproval" | "waitingOnUserInput"))
                    })
                }) =>
            {
                Self::Waiting
            }
            Some("active") => Self::Running,
            Some("idle") => Self::Idle,
            Some("systemError") => Self::Failed,
            _ => Self::Unknown,
        }
    }

    fn from_latest(turn: &Value) -> Self {
        match turn["status"].as_str() {
            Some("inProgress") if turn["completedAt"].is_null() => Self::Running,
            Some("completed") => Self::Completed,
            Some("failed") => Self::Failed,
            Some("interrupted") => Self::Interrupted,
            _ => Self::Unknown,
        }
    }
}

#[derive(Default, Clone)]
pub struct Chat {
    pub id: String,
    /// Local display only. Do not send this string to remote clients.
    pub name: String,
    /// Activity visible to this server, not a global lock on other Codex clients.
    pub activity: Activity,
    /// Configured or last saved values, empty if Codex omitted them.
    /// These fields are not per-turn execution telemetry.
    pub model: String,
    pub effort: String,
    pub updated: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Running,
    Progress,
    Completed,
    Interrupted,
    Exhausted,
}

const CALL: Duration = Duration::from_secs(30);
const STEP: Duration = Duration::from_millis(100);
const MAX_LINE: u64 = 8 * 1024 * 1024;

mod proxy;
enum Wire {
    Message(Value),
    Ping(Vec<u8>),
}
struct Server {
    child: Child,
    socket: bool,
    lines: mpsc::Receiver<Wire>,
    seq: u64,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.child.stdin.take();
        // Give the server time to persist a completed turn and shut down on EOF.
        for _ in 0..20 {
            if self.child.try_wait().ok().flatten().is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

const OVERRIDE: &str = "reasoning_effort_override";
fn supports_override(features: &str) -> bool {
    features.lines().any(|line| {
        let mut cols = line.split_ascii_whitespace();
        cols.next() == Some(OVERRIDE)
            && cols.next() == Some("stable")
            && matches!(cols.next(), Some("true" | "false"))
            && cols.next().is_none()
    })
}

fn supports_steps(features: &str) -> bool {
    features.lines().any(|s| {
        let cols = s.split_whitespace().collect::<Vec<_>>();
        matches!(
            &cols[..],
            [
                "step_model_switching",
                "under",
                "development",
                "true" | "false"
            ] | [
                "step_model_switching",
                "stable" | "experimental" | "beta",
                "true" | "false"
            ]
        )
    })
}
#[derive(Default)]
struct Features {
    effort: bool,
    steps: bool,
}

// Only the Orbit worker accepts live changes. Older versions
// can accept turn/start.effort without recognizing the feature flag. Limit
// the optional capability probe and leave unsupported settings untouched.
fn probe_override(cmd: &Command, cancel: &AtomicBool) -> Features {
    let mut probe = Command::new(cmd.get_program());
    if let Some(dir) = cmd.get_current_dir() {
        probe.current_dir(dir);
    }
    for (key, value) in cmd.get_envs() {
        if value.is_none() {
            probe.env_remove(key);
        }
    }
    let Ok(mut child) = probe
        .creation_flags(CREATE_NO_WINDOW)
        .args(["features", "list"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return Features::default();
    };
    let mut stdout = child.stdout.take().expect("piped feature list");
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut output = String::new();
        let ok = stdout
            .by_ref()
            .take(128 * 1024)
            .read_to_string(&mut output)
            .is_ok();
        let _ = tx.send(Features {
            effort: ok && supports_override(&output),
            steps: ok && supports_steps(&output),
        });
    });
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end && !cancel.load(Ordering::Acquire) {
        match child.try_wait() {
            Ok(Some(status)) => {
                return if status.success() {
                    rx.recv_timeout(STEP).unwrap_or_default()
                } else {
                    Features::default()
                };
            }
            Ok(None) => thread::sleep(Duration::from_millis(25)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    Features::default()
}

impl Server {
    fn open(cancel: &AtomicBool, writable: bool) -> Result<Self> {
        Self::connect(cancel, writable, false)
    }
    fn connect(cancel: &AtomicBool, writable: bool, proxy: bool) -> Result<Self> {
        check(cancel)?;
        let mut cmd = Command::new(cli::locate(Provider::Codex)?);
        let home = env::var_os("USERPROFILE").ok_or(Error::Storage)?;
        // Preserve the user's Codex home and their existing sandbox / approval settings.
        // Avoid taking the identity or turn context from a parent Codex process.
        cmd.current_dir(home)
            .creation_flags(CREATE_NO_WINDOW)
            .args(["-c", r#"cli_auth_credentials_store="file""#, "app-server"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for key in [
            "OPENAI_API_KEY",
            "CODEX_API_KEY",
            "CODEX_THREAD_ID",
            "CODEX_TURN_ID",
            "CODEX_SESSION_ID",
            "CODEX_INTERNAL_ORIGINATOR_OVERRIDE",
        ] {
            cmd.env_remove(key);
        }
        if proxy {
            cmd.arg("proxy");
        } else if writable {
            let features = probe_override(&cmd, cancel);
            if features.effort {
                cmd.args(["--enable", OVERRIDE]);
            }
            if features.steps {
                cmd.args(["--enable", "step_model_switching"]);
            }
        }
        check(cancel)?;
        let (tx, lines) = mpsc::sync_channel(8);
        let mut server = Self {
            child: cmd.spawn().map_err(|_| Error::NoCli)?,
            socket: proxy,
            lines,
            seq: 0,
        };
        let stdout = server.child.stdout.take().ok_or(Error::NoCli)?;
        let upgrade = if proxy {
            Some(proxy::upgrade(
                server.child.stdin.as_mut().ok_or(Error::NoCli)?,
            )?)
        } else {
            None
        };
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            if let Some(expected) = upgrade {
                if proxy::verify(&mut reader, &expected).is_ok() {
                    let _ = ready_tx.send(());
                    let _ = proxy::read(&mut reader, &tx);
                }
                return;
            }
            loop {
                let mut line = Vec::new();
                match reader
                    .by_ref()
                    .take(MAX_LINE + 1)
                    .read_until(b'\n', &mut line)
                {
                    Ok(n) if n > 0 && n <= MAX_LINE as usize => {}
                    _ => break,
                }
                let Ok(msg) = serde_json::from_slice::<Value>(&line) else {
                    continue;
                };
                // Never forward token streams, progress text or command output.
                if msg.get("id").is_none()
                    && !matches!(
                        msg["method"].as_str(),
                        Some("item/started" | "item/completed" | "turn/completed")
                    )
                {
                    continue;
                }
                if tx.send(Wire::Message(msg)).is_err() {
                    break;
                }
            }
        });
        if proxy {
            ready_rx
                .recv_timeout(Duration::from_secs(3))
                .map_err(|_| Error::NoCli)?;
        }
        server.call("initialize",json!({"capabilities":{"experimentalApi":writable},"clientInfo":{"name":"codex_orbit","title":"Orbit","version":env!("CARGO_PKG_VERSION")}}),cancel)?;
        server.send(json!({"method":"initialized"}))?;
        Ok(server)
    }

    fn send(&mut self, data: Value) -> Result<()> {
        let stdin = self.child.stdin.as_mut().ok_or(Error::NoCli)?;
        if self.socket {
            return proxy::send(stdin, 1, data.to_string().as_bytes());
        }
        writeln!(stdin, "{data}").map_err(|_| Error::NoCli)?;
        stdin.flush().map_err(|_| Error::NoCli)
    }

    fn request(&mut self, method: &str, params: Value) -> Result<u64> {
        self.seq += 1;
        self.send(json!({"id":self.seq,"method":method,"params":params}))?;
        Ok(self.seq)
    }

    fn read(&mut self) -> Result<Option<Value>> {
        match self.lines.recv_timeout(STEP) {
            Ok(Wire::Ping(bytes)) => {
                proxy::send(self.child.stdin.as_mut().ok_or(Error::NoCli)?, 10, &bytes)?;
                Ok(None)
            }
            Ok(Wire::Message(message)) => {
                if let (Some(id), Some(_)) = (message.get("id"), message.get("method")) {
                    // Never implicitly approve tools, permissions or requests for user input.
                    self.send(json!({"id":id,"error":{"code":-32601,"message":"Interactive requests require Codex."}}))?;
                    return Err(Error::Unsupported);
                }
                Ok(Some(message))
            }
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(Error::NoCli),
        }
    }

    fn call(&mut self, method: &str, params: Value, cancel: &AtomicBool) -> Result<Value> {
        check(cancel)?;
        let id = self.request(method, params)?;
        let deadline = Instant::now() + CALL;
        while Instant::now() < deadline {
            check(cancel)?;
            if let Some(mut msg) = self.read()?
                && msg["id"] == id
            {
                return msg
                    .get_mut("result")
                    .map(Value::take)
                    .ok_or(Error::Unsupported);
            }
        }
        Err(Error::Timeout)
    }
}

fn key(v: &Value) -> Option<&str> {
    v.as_str()
        .filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
}

fn parse_model(v: &Value) -> Option<Model> {
    if v["hidden"] == true {
        return None;
    }
    let id = key(&v["model"]).or_else(|| key(&v["id"]))?;
    let mut efforts = Vec::new();
    for option in v["supportedReasoningEfforts"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if let Some(value) = key(&option["reasoningEffort"]).or_else(|| key(option))
            && !efforts.iter().any(|e| e == value)
        {
            efforts.push(value.to_owned());
        }
    }
    let default_effort = key(&v["defaultReasoningEffort"])
        .unwrap_or_default()
        .to_owned();
    if !default_effort.is_empty() && !efforts.contains(&default_effort) {
        efforts.push(default_effort.clone());
    }
    Some(Model {
        name: clean(key(&v["displayName"]).unwrap_or(id), 80),
        id: id.into(),
        efforts,
        default_effort,
        is_default: v["isDefault"].as_bool().unwrap_or(false),
    })
}

fn parse_chat(v: &Value) -> Option<Chat> {
    if v["ephemeral"] == true || !v["parentThreadId"].is_null() {
        return None;
    }
    let id = key(&v["id"])?;
    let suffix = id.get(id.len().saturating_sub(6)..).unwrap_or(id);
    let name = key(&v["name"])
        .or_else(|| Path::new(v["cwd"].as_str()?).file_name()?.to_str())
        .unwrap_or("Codex");
    Some(Chat {
        id: id.into(),
        name: format!("{} · {}", clean(name, 60), suffix),
        updated: v["updatedAt"].as_i64().unwrap_or_default(),
        activity: Activity::from_status(&v["status"]),
        model: key(&v["model"]).unwrap_or_default().to_owned(),
        effort: key(&v["reasoningEffort"]).unwrap_or_default().to_owned(),
    })
}

fn models(server: &mut Server, cancel: &AtomicBool) -> Result<Vec<Model>> {
    let mut available = Vec::new();
    let mut params = json!({"limit":100,"includeHidden":false});
    for _ in 0..32 {
        let result = server.call("model/list", params.clone(), cancel)?;
        for model in result["data"]
            .as_array()
            .ok_or(Error::Invalid)?
            .iter()
            .filter_map(parse_model)
        {
            if !available.iter().any(|m: &Model| m.id == model.id) {
                available.push(model);
            }
        }
        let Some(cursor) = result["nextCursor"].as_str().filter(|s| !s.is_empty()) else {
            return Ok(available);
        };
        if params["cursor"] == cursor {
            return Err(Error::Invalid);
        }
        params["cursor"] = json!(cursor);
    }
    Err(Error::Invalid)
}

fn latest_params(thread_id: &str) -> Value {
    json!({"threadId":thread_id,"limit":1,"sortDirection":"desc","itemsView":"notLoaded"})
}

// A separate stdio server can reconstruct an unfinished Desktop turn as
// "interrupted" without an end time. A recent, unmatched task_started for
// that exact turn is evidence, not authoritative cross-process telemetry.
const FRESH_WRITE: Duration = Duration::from_secs(300);
const MAX_TAIL: u64 = 8 * 1024 * 1024;

fn session_path<'a>(root: &Path, raw: &'a str, id: &str) -> Option<&'a Path> {
    let path = Path::new(raw.strip_prefix(r"\\?\").unwrap_or(raw));
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        return None;
    }
    let file = path.file_name()?.to_str()?;
    if !file.starts_with("rollout-")
        || !file.ends_with(&format!("-{id}.jsonl"))
        || !path.starts_with(root.join("sessions"))
    {
        return None;
    }
    crate::platform::check(path).ok()?;
    Some(path)
}

// Examine only fixed event headers and the task_started turn ID. Skip long
// payloads (e.g. assistant messages) without parsing their contents.
fn marker_activity(mut input: impl BufRead, turn: &str) -> std::io::Result<Activity> {
    #[derive(serde::Deserialize)]
    struct Start {
        payload: Turn,
    }
    #[derive(serde::Deserialize)]
    struct Turn {
        turn_id: String,
    }
    const EVENT: &[u8] = br#","type":"event_msg","payload":{"type":""#;
    let mut state = Activity::Unknown;
    let mut header = Vec::with_capacity(160);
    loop {
        header.clear();
        if input.by_ref().take(160).read_until(b'\n', &mut header)? == 0 {
            break;
        }
        let event = header
            .strip_prefix(br#"{"timestamp":""#)
            .and_then(|stamp| {
                let end = stamp.iter().position(|&b| b == b'"')?;
                let mut rest = &stamp[end + 1..];
                if let Some(value) = rest.strip_prefix(br#","ordinal":"#) {
                    let end = value.iter().position(|&b| b == b',')?;
                    rest = &value[end..];
                }
                rest.strip_prefix(EVENT)
            })
            .unwrap_or_default();
        if event.starts_with(b"task_started\"") {
            if !header.ends_with(b"\n") {
                input.by_ref().take(8192).read_until(b'\n', &mut header)?;
            }
            state = if serde_json::from_slice::<Start>(&header)
                .is_ok_and(|row| row.payload.turn_id == turn)
            {
                Activity::LikelyRunning
            } else {
                Activity::Unknown
            };
        } else if event.starts_with(b"task_complete\"")
            || event.starts_with(b"turn_aborted\"")
            || event.starts_with(b"task_aborted\"")
            || event.starts_with(b"turn_completed\"")
        {
            state = Activity::Interrupted;
        }
        if !header.ends_with(b"\n") {
            input.skip_until(b'\n')?;
        }
    }
    Ok(state)
}

fn recent_marker(raw: &str, thread: &str, turn: &str) -> Option<Activity> {
    let home = crate::store::Locations::system().ok()?.codex;
    let path = session_path(&home, raw, thread)?;
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file()
        || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || meta.modified().ok()?.elapsed().ok()? > FRESH_WRITE
    {
        return None;
    }
    let start = meta.len().saturating_sub(MAX_TAIL);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut reader = BufReader::new(file.take(meta.len() - start));
    if start != 0 {
        reader.skip_until(b'\n').ok()?;
    }
    marker_activity(reader, turn).ok()
}

fn latest_activity(turn: &Value, thread: &str, path: &str) -> Activity {
    let status = Activity::from_latest(turn);
    if status == Activity::Interrupted
        && turn["completedAt"].is_null()
        && turn["durationMs"].is_null()
        && turn["error"].is_null()
        && let Some(id) = key(&turn["id"])
        && let Some(inferred) = recent_marker(path, thread, id)
    {
        return inferred;
    }
    status
}

// A private app-server can report a Desktop thread as notLoaded even during
// an active turn. Only use the latest turn's explicit status. Time bounds the
// work here, but a timestamp alone never proves that a thread is running.
const PROBE_LIMIT: usize = 16;
const PROBE_AGE: i64 = 24 * 60 * 60;
fn enrich_recent(
    server: &mut Server,
    chats: &mut [(Chat, Option<String>)],
    cancel: &AtomicBool,
) -> Result<()> {
    let now = crate::model::now();
    let deadline = Instant::now() + Duration::from_millis(1500);
    let mut pending = Vec::new();
    for (i, (chat, unloaded)) in chats.iter().enumerate() {
        if unloaded.is_none() || !(-60..=PROBE_AGE).contains(&now.saturating_sub(chat.updated)) {
            continue;
        }
        check(cancel)?;
        let Ok(req) = server.request("thread/turns/list", latest_params(&chat.id)) else {
            break;
        };
        pending.push((req, i));
        if pending.len() == PROBE_LIMIT || Instant::now() >= deadline {
            break;
        }
    }
    while !pending.is_empty() && Instant::now() < deadline {
        check(cancel)?;
        let msg = match server.read() {
            Ok(Some(msg)) => msg,
            Ok(None) => continue,
            Err(_) => break,
        };
        if let Some(index) = pending.iter().position(|(req, _)| msg["id"] == *req) {
            let (_, i) = pending.swap_remove(index);
            let (chat, path) = &mut chats[i];
            chat.activity = latest_activity(
                &msg["result"]["data"][0],
                &chat.id,
                path.as_deref().unwrap_or_default(),
            );
        }
    }
    check(cancel)
}

pub fn discover(cancel: &AtomicBool) -> Result<Catalog> {
    let mut server = Server::open(cancel, false)?;
    let models = models(&mut server, cancel)?;
    let indexed = server.call(
        "thread/list",
        json!({"archived":false,"limit":100,"sortKey":"updated_at","useStateDbOnly":true}),
        cancel,
    );
    let result = match indexed {
        // Some CLI builds predate useStateDbOnly. Retry only this read-only
        // request, and only for a protocol rejection.
        Err(Error::Unsupported) => server.call(
            "thread/list",
            json!({"archived":false,"limit":100,"sortKey":"updated_at"}),
            cancel,
        )?,
        other => other?,
    };
    let mut rows: Vec<_> = result["data"]
        .as_array()
        .ok_or(Error::Invalid)?
        .iter()
        .filter_map(|v| {
            let path = (v["status"]["type"] == "notLoaded")
                .then(|| v["path"].as_str().unwrap_or_default().to_owned());
            Some((parse_chat(v)?, path))
        })
        .collect();
    drop(result);
    enrich_recent(&mut server, &mut rows, cancel)?;
    let mut chats: Vec<_> = rows.into_iter().map(|(c, _)| c).collect();
    chats.sort_by_key(|c| !c.activity.active());
    Ok(Catalog { models, chats })
}

// Ignore text that looks like an error and transient rate limits. Only a typed,
// terminal usage-limit failure from this exact turn can signal account depletion.
fn finish(turn: &Value) -> Result<Event> {
    match turn["status"].as_str() {
        Some("completed") => Ok(Event::Completed),
        Some("interrupted") => Ok(Event::Interrupted),
        Some("failed") if turn["error"]["codexErrorInfo"] == "usageLimitExceeded" => {
            Ok(Event::Exhausted)
        }
        Some("failed") => Err(Error::Recovery),
        _ => Err(Error::Invalid),
    }
}

fn update(msg: &Value, chat: &str, turn_id: &str) -> Result<Option<Event>> {
    let p = &msg["params"];
    if p["threadId"] != chat {
        return Ok(None);
    }
    match msg["method"].as_str() {
        Some("turn/completed") if p["turn"]["id"] == turn_id => finish(&p["turn"]).map(Some),
        Some("item/started" | "item/completed") if p["turnId"] == turn_id => {
            Ok(Some(Event::Progress))
        }
        _ => Ok(None),
    }
}

fn validate(thread: &Value, id: &str) -> Result<()> {
    if thread["id"] != id || thread["ephemeral"] == true || !thread["parentThreadId"].is_null() {
        return Err(Error::Mismatch);
    }
    match thread["status"]["type"].as_str() {
        Some("active") => Err(Error::Busy),
        Some("notLoaded" | "idle") => Ok(()),
        _ => Err(Error::Unsupported),
    }
}

fn start_params(chat: &str, model: &str, effort: &str, prompt: &str) -> Value {
    let mut params = json!({"threadId":chat,"input":[{"type":"text","text":prompt}]});
    if !model.is_empty() {
        params["model"] = json!(model)
    }
    if !effort.is_empty() {
        params["effort"] = json!(effort)
    }
    params
}

#[derive(Clone, Debug, PartialEq)]
pub struct Adjustment {
    pub serial: u64,
    pub model: String,
    pub effort: String,
}
pub struct Receipt {
    pub change: Adjustment,
    pub applied: bool,
}
pub struct TurnControl<'a> {
    pub cancel: &'a AtomicBool,
    pub changes: &'a mpsc::Receiver<Adjustment>,
    pub receipt: &'a dyn Fn(Receipt),
}
struct Pending {
    change: Adjustment,
    request: u64,
    sent: Instant,
}
impl Pending {
    fn confirm(&self, msg: &Value) -> Option<bool> {
        if msg["id"].as_u64() != Some(self.request) || msg.get("method").is_some() {
            return None;
        }
        Some(msg.get("error").is_none() && msg["result"]["status"] == "applied")
    }
}
fn settings_params(thread_id: &str, turn_id: Option<&str>, change: &Adjustment) -> Value {
    let mut v = json!({"threadId":thread_id,"model":change.model,"effort":change.effort});
    if let Some(id) = turn_id {
        v["turnId"] = json!(id)
    }
    v
}
impl TurnControl<'_> {
    fn service(&self, pending: &mut Option<Pending>, server: &mut Server, chat: &str, id: &str) {
        if pending
            .as_ref()
            .is_some_and(|p| p.sent.elapsed() > Duration::from_secs(8))
        {
            let p = pending.take().unwrap();
            (self.receipt)(Receipt {
                change: p.change,
                applied: false,
            });
        }
        if pending.is_none()
            && let Some(change) = self.changes.try_iter().last()
        {
            let params = settings_params(chat, Some(id), &change);
            match server.request("turn/settings/update", params) {
                Ok(request) => {
                    *pending = Some(Pending {
                        change,
                        request,
                        sent: Instant::now(),
                    })
                }
                Err(_) => (self.receipt)(Receipt {
                    change,
                    applied: false,
                }),
            }
        }
    }
}

fn start_turn(
    server: &mut Server,
    params: Value,
    control: TurnControl<'_>,
    mut emit: impl FnMut(Event),
) -> Result<()> {
    let cancel = control.cancel;
    let chat = params["threadId"]
        .as_str()
        .ok_or(Error::Invalid)?
        .to_owned();
    check(cancel)?;
    let request = server.request("turn/start", params)?;
    // Some servers publish events before confirming a short turn. Retain only
    // matching completion metadata while we wait for the caller-owned turn ID.
    let mut early = None;
    let deadline = Instant::now() + CALL;
    let turn = loop {
        if Instant::now() >= deadline {
            return Err(Error::Timeout);
        }
        let Some(mut msg) = server.read()? else {
            continue;
        };
        if msg["id"] == request {
            if msg["error"]["data"]["codexErrorInfo"] == "usageLimitExceeded" {
                emit(Event::Exhausted);
                return Err(Error::Quota);
            }
            if msg.get("error").is_some() {
                return Err(Error::Unsupported);
            }
            break msg["result"]["turn"].take();
        }
        if msg["method"] == "turn/completed" && msg["params"]["threadId"] == chat {
            early = Some(msg["params"]["turn"].take());
        }
    };
    let id = key(&turn["id"]).ok_or(Error::Invalid)?;
    let terminal = |event: Event| match event {
        Event::Completed => Ok(()),
        Event::Interrupted => Err(Error::Cancelled),
        Event::Exhausted => Err(Error::Quota),
        _ => Err(Error::Invalid),
    };
    emit(Event::Running);
    if let Some(t) = early
        .as_ref()
        .filter(|t| t["id"] == id)
        .or_else(|| (turn["status"] != "inProgress").then_some(&turn))
    {
        let event = finish(t)?;
        emit(event);
        return terminal(event);
    }
    let mut deadline = Instant::now() + Duration::from_secs(24 * 3600);
    let mut interrupt = None;
    let mut pending: Option<Pending> = None;
    let mut last_progress = None;
    loop {
        if interrupt.is_none() && (cancel.load(Ordering::Acquire) || Instant::now() >= deadline) {
            interrupt =
                Some(server.request("turn/interrupt", json!({"threadId":chat,"turnId":id}))?);
            deadline = Instant::now() + Duration::from_secs(10);
        }
        if Instant::now() >= deadline {
            return Err(Error::Timeout);
        }
        if interrupt.is_none() {
            control.service(&mut pending, server, &chat, id)
        }
        let Some(msg) = server.read()? else { continue };
        if let Some(applied) = pending.as_ref().and_then(|p| p.confirm(&msg)) {
            let p = pending.take().unwrap();
            (control.receipt)(Receipt {
                change: p.change,
                applied,
            });
            continue;
        }
        if interrupt.is_some() && msg["id"].as_u64() == interrupt && msg.get("error").is_some() {
            return Err(Error::Recovery);
        }
        match update(&msg, &chat, id)? {
            Some(Event::Progress) => {
                if last_progress.is_none_or(|t: Instant| t.elapsed() >= Duration::from_secs(10)) {
                    emit(Event::Progress);
                    last_progress = Some(Instant::now());
                }
            }
            Some(event) => {
                emit(event);
                return terminal(event);
            }
            None => {}
        }
    }
}

fn check_latest(latest: &Value, automatic: bool) -> Result<()> {
    let last = latest["data"]
        .as_array()
        .ok_or(Error::Invalid)?
        .first()
        .ok_or(Error::Missing)?;
    match last["status"].as_str() {
        Some("failed" | "interrupted") => Ok(()),
        Some("completed") if automatic => Err(Error::Conflict),
        Some("completed") => Ok(()),
        _ => Err(Error::Busy),
    }
}

fn check_inactive(latest: &Value, chat_id: &str, path: &str, automatic: bool) -> Result<()> {
    check_latest(latest, automatic)?;
    // A recently updated session whose lifecycle markers are outside the
    // bounded tail is inconclusive. Avoid a duplicate turn in that case.
    let status = latest_activity(&latest["data"][0], chat_id, path);
    if status.active() || status == Activity::Unknown {
        return Err(Error::Busy);
    }
    Ok(())
}

fn project_path(path: &Value) -> Result<&str> {
    let value = path.as_str().ok_or(Error::Missing)?;
    if !Path::new(value).is_absolute() || value.contains('\0') {
        return Err(Error::Invalid);
    }
    Ok(value)
}

// A configuration-only request never starts a turn. It can only attach
// to an idle thread after the same safety checks as a regular continuation.
fn attach(
    chat_id: &str,
    model: &str,
    effort: &str,
    automatic: bool,
    cancel: &AtomicBool,
) -> Result<Server> {
    let mut server = Server::open(cancel, true)?;
    let meta = server.call(
        "thread/read",
        json!({"threadId":chat_id,"includeTurns":false}),
        cancel,
    )?;
    validate(&meta["thread"], chat_id)?;
    // Check before opening a session. A separate server must never resume
    // a turn that still appears to be running in the Desktop client.
    let path = meta["thread"]["path"].as_str().unwrap_or_default();
    if meta["thread"]["status"]["type"] == "notLoaded" {
        let latest = server.call("thread/turns/list", latest_params(chat_id), cancel)?;
        check_inactive(&latest, chat_id, path, automatic)?;
    }
    // A newly launched server's working directory is not the project. Bind
    // the resume request to the selected thread's recorded workspace only.
    let cwd = project_path(&meta["thread"]["cwd"])?;
    let session = server.call(
        "thread/resume",
        json!({"threadId":chat_id,"excludeTurns":true,"cwd":cwd}),
        cancel,
    )?;
    validate(&session["thread"], chat_id)?;
    if Path::new(project_path(&session["cwd"])?) != Path::new(cwd) {
        return Err(Error::Mismatch);
    }
    // The list can differ after changing accounts. Never substitute a model or
    // silently downgrade the requested effort when the new account lacks it.
    if !model.is_empty() || !effort.is_empty() {
        let selected = if model.is_empty() {
            key(&session["model"]).ok_or(Error::Invalid)?
        } else {
            model
        };
        let available = models(&mut server, cancel)?;
        if !available.iter().any(|m| {
            m.id == selected && (effort.is_empty() || m.efforts.iter().any(|e| e == effort))
        }) {
            return Err(Error::Unsupported);
        }
    }
    let latest = server.call("thread/turns/list", latest_params(chat_id), cancel)?;
    check_inactive(&latest, chat_id, path, automatic)?;
    Ok(server)
}
fn selected(thread: &Value, id: &str, change: &Adjustment) -> bool {
    thread["id"] == id
        && thread["model"] == change.model
        && thread["reasoningEffort"] == change.effort
}
pub fn configure_idle(id: &str, change: &Adjustment, cancel: &AtomicBool) -> Result<()> {
    let mut s = attach(id, &change.model, &change.effort, false, cancel)?;
    s.call(
        "thread/settings/update",
        settings_params(id, None, change),
        cancel,
    )?;
    let r = s.call(
        "thread/read",
        json!({"threadId":id,"includeTurns":false}),
        cancel,
    )?;
    if selected(&r["thread"], id, change) {
        Ok(())
    } else {
        Err(Error::Mismatch)
    }
}

/// Use only an existing Codex control endpoint. Never install a daemon, open
/// network access, or load an external turn into a second writer.
pub fn endpoint_available() -> bool {
    crate::store::Locations::system().is_ok_and(|loc| {
        loc.codex
            .join("app-server-control")
            .join("app-server-control.sock")
            .exists()
    })
}
pub fn configure_external(id: &str, change: &Adjustment, cancel: &AtomicBool) -> Result<()> {
    if !endpoint_available() {
        return Err(Error::Missing);
    }
    let mut s = Server::connect(cancel, true, true)?;
    let meta = s.call(
        "thread/read",
        json!({"threadId":id,"includeTurns":false}),
        cancel,
    )?;
    let thread = &meta["thread"];
    if thread["id"] != id
        || thread["status"]["type"] != "active"
        || thread["ephemeral"] == true
        || !thread["parentThreadId"].is_null()
    {
        return Err(Error::Mismatch);
    }
    let last = s.call("thread/turns/list", latest_params(id), cancel)?;
    let turn = &last["data"][0];
    if turn["status"] != "inProgress" {
        return Err(Error::Busy);
    }
    let turn_id = key(&turn["id"]).ok_or(Error::Missing)?;
    if !models(&mut s, cancel)?
        .iter()
        .any(|m| m.id == change.model && m.efforts.contains(&change.effort))
    {
        return Err(Error::Unsupported);
    }
    let reply = s.call(
        "turn/settings/update",
        settings_params(id, Some(turn_id), change),
        cancel,
    )?;
    if reply["status"] == "applied" {
        Ok(())
    } else {
        Err(Error::Unsupported)
    }
}

pub fn resume(
    chat_id: &str,
    model: &str,
    effort: &str,
    prompt: &str,
    automatic: bool,
    control: TurnControl<'_>,
    emit: impl FnMut(Event),
) -> Result<()> {
    let cancel = control.cancel;
    if chat_id.is_empty() || prompt.trim().is_empty() || prompt.len() > 8192 {
        return Err(Error::Invalid);
    }
    let mut server = attach(chat_id, model, effort, automatic, cancel)?;
    start_turn(
        &mut server,
        start_params(chat_id, model, effort, prompt),
        control,
        emit,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_updates_are_minimal_and_receipts_are_exact() {
        let change = Adjustment {
            model: "demo".into(),
            effort: "persistent".into(),
            serial: 2,
        };
        assert_eq!(
            settings_params("chat", Some("turn"), &change),
            json!({"threadId":"chat","turnId":"turn","effort":"persistent","model":"demo"})
        );
        assert_eq!(
            settings_params("chat", None, &change),
            json!({"threadId":"chat","model":"demo","effort":"persistent"})
        );
        let pending = Pending {
            request: 11,
            change,
            sent: Instant::now(),
        };
        assert_eq!(
            pending.confirm(&json!({"id":12,"result":{"status":"applied"}})),
            None
        );
        assert_eq!(
            pending.confirm(&json!({"id":11,"result":{"status":"targetUnavailable"}})),
            Some(false)
        );
        assert_eq!(
            pending.confirm(&json!({"id":11,"result":{"status":"applied"}})),
            Some(true)
        );
        assert_eq!(
            pending.confirm(&json!({"id":11,"error":{"code":-32600}})),
            Some(false)
        );
        assert!(!selected(
            &json!({"id":"chat","model":"demo","reasoningEffort":"medium"}),
            "chat",
            &pending.change
        ));
        assert!(supports_steps(
            "step_model_switching  under development  false"
        ));
        assert!(supports_steps("step_model_switching  stable  true"));
        assert!(!supports_steps("xstep_model_switching  stable  true"));
        assert!(!supports_steps("step_model_switching  removed  false"));
    }
    #[test]
    fn recent_markers_require_a_matching_unfinished_turn() {
        let start = r#"{"timestamp":"t","ordinal":22,"type":"event_msg","payload":{"type":"task_started","root_turn_id":"b","turn_id":"a"}}"#;
        let legacy = start.replace(r#","ordinal":22"#, "");
        let probe = |line: &str| marker_activity(line.as_bytes(), "a").unwrap();
        assert_eq!(probe(start), Activity::LikelyRunning);
        assert_eq!(probe(&legacy), Activity::LikelyRunning);
        assert!(Activity::LikelyRunning.active());
        assert_eq!(
            marker_activity(start.as_bytes(), "b").unwrap(),
            Activity::Unknown
        );
        assert_eq!(probe(""), Activity::Unknown);
        let unrelated = format!(
            r#"{{"timestamp":"t","type":"response_item","payload":{{"text":"{}"}}}}"#,
            "x".repeat(64000)
        );
        assert_eq!(
            probe(&format!("{unrelated}\n{start}\n{unrelated}\n")),
            Activity::LikelyRunning
        );
        assert_eq!(
            probe(&start.replace("event_msg", "response_item")),
            Activity::Unknown
        );
        for terminal in [
            "task_complete",
            "turn_aborted",
            "task_aborted",
            "turn_completed",
        ] {
            let stop = start.replace("task_started", terminal);
            assert_eq!(probe(&format!("{start}\n{stop}\n")), Activity::Interrupted);
        }
    }

    #[test]
    fn marker_source_is_restricted_to_the_selected_local_rollout() {
        let temp = crate::platform::Scratch::new(&std::env::temp_dir()).unwrap();
        let home = &temp.0;
        let file = home.join("sessions").join("rollout-test-ab-cd.jsonl");
        let name = file.to_str().unwrap();
        assert_eq!(session_path(home, name, "ab-cd"), Some(file.as_path()));
        assert!(session_path(home, name, "ab-ce").is_none());
        assert!(session_path(home, name, "../ab-cd").is_none());
        assert!(session_path(home, &name.replace("sessions", "other"), "ab-cd").is_none());
        assert!(session_path(home, &name.replace("sessions", r"sessions\.."), "ab-cd").is_none());
        assert!(session_path(home, &name.replace("rollout-", "rollout-:"), "ab-cd").is_none());
        assert!(session_path(home, &name.replace(".jsonl", ".txt"), "ab-cd").is_none());
    }

    #[test]
    fn only_stable_effort_overrides_are_activated() {
        assert!(supports_override(
            "other beta false\nreasoning_effort_override    stable  true\r\n"
        ));
        assert!(supports_override("reasoning_effort_override stable false"));
        assert!(!supports_override(
            "reasoning_effort_override under development false"
        ));
        assert!(!supports_override("reasoning_effort_override beta true"));
        assert!(!supports_override(
            "another_reasoning_effort_override stable true"
        ));
        assert!(!supports_override(""));
    }

    #[test]
    fn thread_metadata_and_activity_are_separate() {
        let mut data = json!({"id":"sample","name":"Example","model":"demo","reasoningEffort":"future","updatedAt":1234,"status":{"type":"notLoaded"}});
        let chat = parse_chat(&data).unwrap();
        assert_eq!(
            (chat.model.as_str(), chat.effort.as_str()),
            ("demo", "future")
        );
        assert_eq!(chat.activity, Activity::Unknown);
        for (name, status) in [
            ("idle", Activity::Idle),
            ("active", Activity::Running),
            ("systemError", Activity::Failed),
            ("new_status", Activity::Unknown),
        ] {
            data["status"] = json!({"type":name});
            assert_eq!(parse_chat(&data).unwrap().activity, status);
        }
        for flag in ["waitingOnApproval", "waitingOnUserInput"] {
            data["status"] = json!({"type":"active","activeFlags":[flag]});
            assert_eq!(parse_chat(&data).unwrap().activity, Activity::Waiting);
        }
        assert!(Activity::Waiting.active());
        assert!(Activity::Running.active());
        let bare = parse_chat(&json!({"id":"t","model":null,"reasoningEffort":null})).unwrap();
        assert!(bare.model.is_empty() && bare.effort.is_empty() && !bare.activity.active());
    }

    #[test]
    fn latest_status_requests_load_no_content() {
        assert_eq!(
            latest_params("t"),
            json!({"threadId":"t","itemsView":"notLoaded","sortDirection":"desc","limit":1})
        );
        for (name, status) in [
            ("inProgress", Activity::Running),
            ("interrupted", Activity::Interrupted),
            ("completed", Activity::Completed),
            ("failed", Activity::Failed),
            ("unknown", Activity::Unknown),
        ] {
            assert_eq!(Activity::from_latest(&json!({"status":name})), status);
        }
        assert_eq!(
            Activity::from_latest(&json!({"status":"inProgress","completedAt":10})),
            Activity::Unknown
        );
        assert_eq!(Activity::from_latest(&Value::Null), Activity::Unknown);
    }

    #[test]
    fn arbitrary_effort_levels_preserve_server_order() {
        let levels = [
            "none",
            "minimal",
            "low",
            "medium",
            "high",
            "xhigh",
            "unlimited",
            "future-level",
        ];
        let options: Vec<_> = levels
            .iter()
            .map(|level| json!({"reasoningEffort":level}))
            .collect();
        let m=parse_model(&json!({"id":"test","isDefault":true,"supportedReasoningEfforts":options,"defaultReasoningEffort":"medium"})).unwrap();
        assert!(m.is_default);
        assert_eq!(m.efforts, levels);
    }
    #[test]
    fn dynamic_efforts_and_thread_defaults() {
        let model=parse_model(&json!({
            "id":"picker","model":"model-slug","defaultReasoningEffort":"high",
            "supportedReasoningEfforts":[{"reasoningEffort":"high"},{"reasoningEffort":"persistent"},{"reasoningEffort":"high"}]
        })).unwrap();
        assert_eq!(model.id, "model-slug");
        assert_eq!(model.efforts, ["high", "persistent"]);
        assert!(parse_model(&json!({"id":"hidden","hidden":true})).is_none());
        let params = start_params("t", "", "", "Resume");
        for absent in ["sandboxPolicy", "approvalPolicy", "model", "effort", "cwd"] {
            assert!(params.get(absent).is_none());
        }
        let custom = start_params("t", "model-slug", "persistent", "a\nb");
        assert_eq!(custom["effort"], "persistent");
        assert_eq!(custom["input"][0]["text"], "a\nb");
    }

    #[test]
    fn match_exact_turn_and_only_explicit_exhaustion() {
        let mut msg = json!({"method":"turn/completed","params":{"threadId":"t","turn":{
            "id":"v","status":"failed","error":{"message":"usageLimitExceeded","codexErrorInfo":"rateLimitExceeded"}
        }}});
        assert_eq!(update(&msg, "t", "v"), Err(Error::Recovery));
        msg["params"]["turn"]["error"]["codexErrorInfo"] = json!("usageLimitExceeded");
        assert_eq!(update(&msg, "other", "v"), Ok(None));
        assert_eq!(update(&msg, "t", "other"), Ok(None));
        assert_eq!(update(&msg, "t", "v"), Ok(Some(Event::Exhausted)));
        msg["params"]["turn"]["status"] = json!("interrupted");
        assert_eq!(update(&msg, "t", "v"), Ok(Some(Event::Interrupted)));
        msg["params"]["turn"]["status"] = json!("completed");
        assert_eq!(update(&msg, "t", "v"), Ok(Some(Event::Completed)));
    }

    #[test]
    fn automatic_resume_never_repeats_completed_work() {
        let done = json!({"data":[{"status":"completed"},{"status":"failed"}]});
        assert_eq!(check_latest(&done, true), Err(Error::Conflict));
        assert_eq!(check_latest(&done, false), Ok(()));
        for status in ["failed", "interrupted"] {
            assert_eq!(
                check_latest(&json!({"data":[{"status":status}]}), true),
                Ok(())
            );
        }
        assert_eq!(
            check_latest(&json!({"data":[{"status":"inProgress"}]}), false),
            Err(Error::Busy)
        );
        assert_eq!(check_latest(&json!({"data":[]}), true), Err(Error::Missing));
    }

    #[test]
    fn no_prompt_preview_or_accidental_fallback() {
        assert!(project_path(&json!("relative/path")).is_err());
        assert!(project_path(&json!(r"D:\sample project")).is_ok());
        let thread = json!({"id":"t","preview":"private prompt","status":{"type":"active"}});
        assert!(!parse_chat(&thread).unwrap().name.contains("private prompt"));
        assert_eq!(validate(&thread, "else"), Err(Error::Mismatch));
        assert_eq!(validate(&thread, "t"), Err(Error::Busy));
        assert!(parse_chat(&json!({"id":"child","parentThreadId":"p"})).is_none());
        assert_eq!(
            resume(
                "t",
                "",
                "",
                "text",
                true,
                TurnControl {
                    cancel: &AtomicBool::new(true),
                    changes: &mpsc::channel().1,
                    receipt: &|_| panic!()
                },
                |_| panic!()
            ),
            Err(Error::Cancelled)
        );
        assert_eq!(
            resume(
                "",
                "",
                "",
                "text",
                false,
                TurnControl {
                    cancel: &AtomicBool::new(false),
                    changes: &mpsc::channel().1,
                    receipt: &|_| panic!()
                },
                |_| panic!()
            ),
            Err(Error::Invalid)
        );
    }
}
