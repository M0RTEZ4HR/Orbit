//! Optional Telegram remote. Only authorized, typed commands cross into the app.
//! A dedicated bot is required. On launch we discard its pending update queue.
use crate::{
    model::{Error, Result, now},
    platform::{atomic, nonce, protect, read, wide},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    ffi::c_void,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering},
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::Networking::WinHttp::*;

const FRESH: i64 = 60;
// Receipts are local, never serialized. Each tap, even after a bot or
// owner change, has a distinct identity independent of Telegram's IDs.
static NEXT_RECEIPT: AtomicI64 = AtomicI64::new(1);

pub type Keyboard = Vec<Vec<(String, Command)>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Menu,
    Back,
    Help,
    Page(usize, usize),
    Confirm(Box<Command>),
    Stale,
    Status,
    Models,
    Model(String),
    Efforts,
    Effort(String),
    Stop,
    Resume,
    Pause,
    Auto(bool),
    Persistent(bool),
    Run(usize, usize, String),
    Chats,
    Active,
    Refresh,
    Chat(usize),
}

fn parse(text: &str) -> Option<Command> {
    if text.len() > 160 || text.chars().any(char::is_control) {
        return None;
    }
    let mut words = text.split_ascii_whitespace();
    let verb = words.next()?;
    if verb == "/run" {
        let chat = words.next()?.parse().ok()?;
        let model = words.next()?.parse().ok()?;
        let level = words.next()?;
        if chat == 0
            || model == 0
            || level.len() > 48
            || words.next().is_some()
            || !level
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        {
            return None;
        }
        return Some(Command::Run(chat, model, level.to_ascii_lowercase()));
    }
    let arg = words.next();
    if words.next().is_some() {
        return None;
    }
    let safe = |v: &str| {
        v.len() <= 128
            && v.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_./:".contains(&b))
            && !v.contains("..")
            && v.starts_with(|ch: char| ch.is_ascii_alphanumeric())
    };
    Some(match (verb, arg) {
        ("/start" | "/menu", None) => Command::Menu,
        ("/help", None) => Command::Help,
        ("/status", None) => Command::Status,
        ("/models", None) => Command::Models,
        ("/model", Some(v)) if safe(v) => Command::Model(v.to_owned()),
        ("/efforts" | "/levels", None) => Command::Efforts,
        ("/active", None) => Command::Active,
        ("/refresh", None) => Command::Refresh,
        ("/effort", Some(v)) if safe(v) => Command::Effort(v.to_ascii_lowercase()),
        ("/pause", None) => Command::Pause,
        ("/resume", None) => Command::Resume,
        ("/stop", None) => Command::Stop,
        ("/persistent" | "/continue", Some("on")) => Command::Persistent(true),
        ("/persistent" | "/continue", Some("off")) => Command::Persistent(false),
        ("/auto", Some("on")) => Command::Auto(true),
        ("/auto", Some("off")) => Command::Auto(false),
        ("/chats", None) => Command::Chats,
        ("/chat", Some(v)) if v.bytes().all(|b| b.is_ascii_digit()) => {
            Command::Chat(v.parse::<usize>().ok().filter(|n| *n != 0)?)
        }
        _ => return None,
    })
}

#[derive(Default)]
struct Cursor {
    offset: i64,
    last_message: i64,
}
impl Cursor {
    fn advance(&mut self, update: &Value) -> Option<()> {
        // Advance for ignored updates too. Never let an unauthorized chat block the queue.
        let id = update["update_id"].as_i64()?;
        if id < self.offset {
            return None;
        }
        self.offset = id.checked_add(1)?;
        Some(())
    }
    fn take<'a>(&mut self, update: &'a Value, owner: i64, time: i64) -> Option<(i64, &'a str)> {
        self.advance(update)?;
        let msg = &update["message"];
        let sent = msg["date"].as_i64()?;
        let serial = msg["message_id"].as_i64()?;
        if owner <= 0
            || msg["chat"]["type"] != "private"
            || msg["chat"]["id"] != owner
            || msg["from"]["id"] != owner
            || msg["from"]["is_bot"] != false
            || serial <= self.last_message
            || !(-5..=FRESH).contains(&time.saturating_sub(sent))
            || [
                "sender_chat",
                "via_bot",
                "forward_origin",
                "forward_date",
                "edit_date",
                "business_connection_id",
                "sender_business_bot",
                "guest_bot_caller_user",
            ]
            .iter()
            .any(|key| msg.get(*key).is_some())
        {
            return None;
        }
        self.last_message = serial;
        Some((sent, msg["text"].as_str()?))
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Settings {
    enabled: bool,
    owner: i64,
    token: String,
}
impl Settings {
    fn validate(&self) -> Result<()> {
        if !self.enabled && self.owner == 0 && self.token.is_empty() {
            return Ok(());
        }
        let (id, key) = self.token.split_once(':').ok_or(Error::Invalid)?;
        if !(1..(1_i64 << 52)).contains(&self.owner)
            || !(1..=20).contains(&id.len())
            || !id.bytes().all(|b| b.is_ascii_digit())
            || !id.parse::<i64>().is_ok_and(|n| n > 0)
            || !(24..=128).contains(&key.len())
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        {
            return Err(Error::Invalid);
        }
        Ok(())
    }
}

pub struct Bot {
    file: PathBuf,
    settings: Settings,
    worker: Option<Worker>,
}

impl Bot {
    pub fn load(root: &Path) -> Result<Self> {
        let file = root.join("telegram.vault");
        let settings: Settings = match read(&file, 4096)? {
            None => Settings::default(),
            Some(protected) => {
                let plain = protect(&protected, false)?;
                serde_json::from_slice(&plain).map_err(|_| Error::Invalid)?
            }
        };
        settings.validate()?;
        let worker = Worker::start(&settings)?;
        Ok(Self {
            file,
            settings,
            worker,
        })
    }
    pub fn configure(&mut self, enabled: bool, owner: i64, token: String) -> Result<()> {
        let token = match token.trim() {
            "" if enabled || owner != 0 => self.settings.token.clone(),
            value => value.to_owned(),
        };
        let next = Settings {
            enabled,
            owner,
            token,
        };
        next.validate()?;
        let plain = serde_json::to_vec(&next).map_err(|_| Error::Storage)?;
        atomic(&self.file, &protect(&plain, true)?)?;
        self.worker = None;
        self.settings = next;
        self.worker = Worker::start(&self.settings)?;
        Ok(())
    }
    pub fn enabled(&self) -> bool {
        self.settings.enabled
    }
    pub fn owner(&self) -> i64 {
        self.settings.owner
    }
    pub fn connected(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|w| w.connected.load(Ordering::Acquire))
    }
    /// Only a verified callback can supply an edit receipt. A typed command
    /// always opens a fresh panel, even if a previous tap is still queued.
    pub fn next(&self) -> Option<(Command, Option<i64>)> {
        let worker = self.worker.as_ref()?;
        while let Ok((date, command, tap)) = worker.inbox.try_recv() {
            let fresh = (-5..=FRESH).contains(&now().saturating_sub(date));
            if let Some((generation, receipt)) = tap {
                if worker.receipt.load(Ordering::Acquire) != receipt {
                    continue;
                }
                if !fresh || worker.generation.load(Ordering::Acquire) != generation {
                    return Some((Command::Stale, Some(receipt)));
                }
            }
            if fresh {
                return Some((command, tap.map(|(_, id)| id)));
            }
        }
        None
    }
    /// Local changes must revoke both visible buttons and already queued taps.
    pub fn invalidate(&self) {
        if let Some(worker) = self.worker.as_ref() {
            worker.generation.fetch_add(1, Ordering::AcqRel);
        }
    }
    /// Use only for public-safe status summaries. Never send a prompt or profile.
    pub fn send(&self, text: &str) {
        self.menu(text, Vec::new());
    }
    pub fn menu(&self, text: &str, keys: Keyboard) {
        self.reply(text, keys, None);
    }
    pub fn reply(&self, text: &str, mut keys: Keyboard, target: Option<i64>) {
        let Some(worker) = self.worker.as_ref() else {
            return;
        };
        if target.is_some_and(|receipt| {
            receipt <= 0 || worker.receipt.load(Ordering::Acquire) != receipt
        }) {
            return;
        }
        if text.trim().is_empty()
            || text.contains(&self.settings.token)
            || keys.iter().map(Vec::len).sum::<usize>() > 100
            || keys.iter().any(|row| !(1..=8).contains(&row.len()))
            || keys
                .iter()
                .flatten()
                .any(|(label, _)| label.trim().is_empty() || label.contains(&self.settings.token))
        {
            return;
        }
        let generation = (!keys.is_empty() || target.is_some()).then(|| {
            if target.is_none() {
                worker.receipt.store(0, Ordering::Release)
            }
            worker
                .generation
                .fetch_add(1, Ordering::AcqRel)
                .wrapping_add(1)
        });
        // Navigation always updates one message. Lists are paginated by the
        // presenter. Keep a hard length guard even for unusual model names.
        if target.is_some() {
            let mut panel = String::new();
            let mut units = 0;
            for ch in text.chars() {
                units += ch.len_utf16();
                if units > 4095 {
                    panel.push('…');
                    break;
                }
                panel.push(ch);
            }
            let _ = worker.outbox.try_send(Outgoing {
                text: panel,
                keys,
                generation,
                target,
            });
            return;
        }
        // Split standalone reports on scalar boundaries. Attach the controls only to the last part.
        let mut chars = text.chars().peekable();
        while chars.peek().is_some() {
            let text = chars.by_ref().take(2000).collect::<String>();
            let keys = if chars.peek().is_none() {
                std::mem::take(&mut keys)
            } else {
                Vec::new()
            };
            if worker
                .outbox
                .try_send(Outgoing {
                    text,
                    keys,
                    generation,
                    target: None,
                })
                .is_err()
            {
                break;
            }
        }
    }
}

struct Outgoing {
    text: String,
    keys: Keyboard,
    generation: Option<u64>,
    target: Option<i64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Message {
    id: i64,
    date: i64,
    edited: Option<i64>,
}
impl Message {
    fn read(msg: &Value) -> Option<Self> {
        let id = msg["message_id"].as_i64().filter(|n| *n > 0)?;
        let date = msg["date"].as_i64().filter(|n| *n > 0)?;
        let edited = match msg.get("edit_date") {
            None => None,
            Some(value) => Some(value.as_i64().filter(|t| *t >= date)?),
        };
        Some(Self { id, date, edited })
    }
    fn displayed_at(self) -> i64 {
        self.edited.unwrap_or(self.date)
    }
    fn confirms_edit(self, prior: Self) -> bool {
        self.id == prior.id
            && self.date == prior.date
            && self.edited.is_some_and(|edit| edit >= prior.displayed_at())
    }
}

// A button is an opaque reference to one command that stays in this process.
// Neither serialized commands nor Telegram-supplied button labels are trusted.
struct SentMenu {
    generation: u64,
    message: Option<Message>,
    created: Instant,
    actions: Vec<(String, Command)>,
}
impl SentMenu {
    fn prepare(generation: u64, keys: Keyboard, body: &mut Value) -> Option<Self> {
        let mut actions = Vec::new();
        let mut rows = Vec::new();
        for row in keys {
            let mut buttons = Vec::new();
            for (label, command) in row {
                let id = nonce().ok()?;
                let mut key = json!({"text":label,"callback_data":id});
                let style = match &command {
                    Command::Stop => Some("danger"),
                    Command::Resume => Some("success"),
                    Command::Model(_) | Command::Effort(_) | Command::Chat(_)
                        if label.starts_with('✓') =>
                    {
                        Some("primary")
                    }
                    _ => None,
                };
                if let Some(style) = style {
                    key["style"] = json!(style);
                }
                buttons.push(key);
                actions.push((id, command));
            }
            rows.push(buttons);
        }
        body["reply_markup"] = json!({"inline_keyboard":rows});
        // Telegram entities use UTF-16 code units. Keep model names and
        // translated labels literal, including markup-like characters.
        if !actions.is_empty()
            && let Some((title, _)) = body["text"].as_str().and_then(|s| s.split_once('\n'))
        {
            let length = title.trim_end().encode_utf16().count();
            if length > 0 {
                body["entities"] = json!([{"type":"bold","offset":0,"length":length}]);
            }
        }
        Some(Self {
            generation,
            message: None,
            created: Instant::now(),
            actions,
        })
    }
    // Bind only after Telegram confirms delivery in the intended private chat.
    fn bind(mut self, reply: &Value, owner: i64, bot: i64, prior: Option<Message>) -> Option<Self> {
        if !private_menu(reply, owner, bot) {
            return None;
        }
        let message = Message::read(reply)?;
        if !match prior {
            Some(old) => message.confirms_edit(old),
            None => message.edited.is_none(),
        } {
            return None;
        }
        self.message = Some(message);
        self.created = Instant::now();
        Some(self)
    }
    fn press(&mut self, query: &Value, generation: u64, time: i64) -> Option<Command> {
        let message = self.message?;
        let data = query["data"].as_str()?;
        if message != Message::read(&query["message"])?
            || self.generation != generation
            || !(-5..=FRESH).contains(&time.saturating_sub(message.displayed_at()))
            || self.created.elapsed().as_secs() > FRESH as u64
        {
            return None;
        }
        let i = self.actions.iter().position(|(id, _)| id == data)?;
        // One tap consumes the entire menu, including sibling buttons.
        Some(std::mem::take(&mut self.actions).swap_remove(i).1)
    }

    fn command(&mut self, query: &Value, current: u64, time: i64) -> Option<Incoming> {
        let message = self.message?;
        if let Some(cmd) = self.press(query, current, time) {
            return Some((
                message.displayed_at(),
                cmd,
                Some((current, NEXT_RECEIPT.fetch_add(1, Ordering::Relaxed))),
            ));
        }
        // A repeated press or delayed callback must not replace a newer
        // menu. Only a known action on the current panel can ask to refresh it.
        if Message::read(&query["message"])? != message
            || !self.actions.iter().any(|(id, _)| query["data"] == *id)
        {
            return None;
        }
        self.actions.clear();
        Some((
            time,
            Command::Stale,
            Some((current, NEXT_RECEIPT.fetch_add(1, Ordering::Relaxed))),
        ))
    }
}

fn private_menu(msg: &Value, owner: i64, bot: i64) -> bool {
    owner > 0
        && bot > 0
        && msg["chat"]["type"] == "private"
        && msg["chat"]["id"] == owner
        && msg["from"]["id"] == bot
        && msg["from"]["is_bot"] == true
        && [
            "forward_origin",
            "forward_date",
            "via_bot",
            "sender_chat",
            "business_connection_id",
            "sender_business_bot",
            "guest_bot_caller_user",
        ]
        .iter()
        .all(|key| msg.get(*key).is_none())
}

fn owner_callback(query: &Value, owner: i64, bot: i64) -> Option<&str> {
    if query["from"]["id"] != owner
        || query["from"]["is_bot"] != false
        || query.get("inline_message_id").is_some()
        || query.get("game_short_name").is_some()
        || !private_menu(&query["message"], owner, bot)
    {
        return None;
    }
    query["id"]
        .as_str()
        .filter(|id| (1..=128).contains(&id.len()))
}

// A timestamp, a typed command, and (only for callbacks) the exact menu
// generation and opaque receipt that produced it.
type Incoming = (i64, Command, Option<(u64, i64)>);
struct Worker {
    stop: Arc<AtomicBool>,
    connected: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
    receipt: Arc<AtomicI64>,
    inbox: Receiver<Incoming>,
    outbox: SyncSender<Outgoing>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}
impl Worker {
    fn start(settings: &Settings) -> Result<Option<Self>> {
        Self::start_with(settings, request)
    }
    fn start_with(
        settings: &Settings,
        mut call: impl FnMut(&str, &str, Value) -> Option<Value> + Send + 'static,
    ) -> Result<Option<Self>> {
        if !settings.enabled {
            return Ok(None);
        }
        let stop = Arc::new(AtomicBool::new(false));
        let connected = Arc::new(AtomicBool::new(false));
        let generation = Arc::new(AtomicU64::new(0));
        let receipt = Arc::new(AtomicI64::new(0));
        let (send, inbox) = sync_channel(16);
        let (outbox, receive) = sync_channel(32);
        let worker = Self {
            stop: stop.clone(),
            connected: connected.clone(),
            generation: generation.clone(),
            receipt: receipt.clone(),
            inbox,
            outbox,
        };
        let owner = settings.owner;
        let token = settings.token.clone();
        let bot = token
            .split_once(':')
            .and_then(|(id, _)| id.parse::<i64>().ok())
            .filter(|&x| x > 0)
            .ok_or(Error::Invalid)?;
        thread::Builder::new()
            .name("orbit-bot".into())
            .spawn(move || {
                let mut cursor = Cursor::default();
                let mut menu: Option<SentMenu> = None;
                let mut bootstrap = true;
                let mut retry = 1;
                while !stop.load(Ordering::Acquire) {
                    let online = call(&token, "getUpdates", poll_params(&cursor, bootstrap));
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    let Some(Value::Array(updates)) = online else {
                        connected.store(false, Ordering::Release);
                        thread::sleep(Duration::from_secs(retry));
                        retry = (retry * 2).min(30);
                        continue;
                    };
                    connected.store(true, Ordering::Release);
                    retry = 1;
                    let mut wait_reply = false;
                    for update in &updates {
                        if let Some(query) = update.get("callback_query") {
                            if cursor.advance(update).is_none() || bootstrap {
                                continue;
                            }
                            let Some(id) = owner_callback(query, owner, bot) else {
                                continue;
                            };
                            let time = now();
                            let current = generation.load(Ordering::Acquire);
                            let tap = match &mut menu {
                                Some(m) => m.command(query, current, time),
                                None => Some((time, Command::Stale, None)),
                            };
                            if let Some(tap) = tap {
                                if let Some((_, id)) = tap.2 {
                                    receipt.store(id, Ordering::Release)
                                }
                                wait_reply |= send.try_send(tap).is_ok();
                            }
                            let _ = call(
                                &token,
                                "answerCallbackQuery",
                                json!({"callback_query_id": id}),
                            );
                            continue;
                        }
                        let next = cursor.take(update, owner, now());
                        if bootstrap {
                            continue;
                        }
                        if let Some((date, text)) = next
                            && let Some(command) = parse(text)
                                .or_else(|| text.starts_with('/').then_some(Command::Help))
                        {
                            wait_reply |= send.try_send((date, command, None)).is_ok();
                        }
                    }
                    bootstrap = false;
                    // Bound the work per cycle, keeping inbound control responsive.
                    for n in 0..2 {
                        // Allow the UI to prepare a localized answer before starting a long poll.
                        let wait = if n == 0 && wait_reply {
                            Duration::from_millis(350)
                        } else {
                            Duration::ZERO
                        };
                        let Ok(item) = receive.recv_timeout(wait) else {
                            break;
                        };
                        if stop.load(Ordering::Acquire) {
                            return;
                        }
                        let current = generation.load(Ordering::Acquire);
                        if item.generation.is_some_and(|v| v != current) {
                            continue;
                        }
                        let mut body = json!({
                            "chat_id": owner, "text": item.text,
                            "link_preview_options": {"is_disabled": true}
                        });
                        if let Some(target) = item.target {
                            // The receipt stays valid for a delayed result
                            // only until the user navigates elsewhere.
                            if receipt.load(Ordering::Acquire) != target {
                                continue;
                            }
                            let Some(prior) = menu.as_ref().and_then(|m| m.message) else {
                                continue;
                            };
                            body["message_id"] = json!(prior.id);
                            let Some(edited) =
                                SentMenu::prepare(current, item.keys.clone(), &mut body)
                            else {
                                continue;
                            };
                            if let Some(bound) = call(&token, "editMessageText", body.clone())
                                .and_then(|reply| edited.bind(&reply, owner, bot, Some(prior)))
                            {
                                menu = Some(bound);
                                continue;
                            }
                            // Editing may fail if Telegram removed the message.
                            // Send a fresh protected panel with different nonces.
                            // Never run the original command twice.
                            if stop.load(Ordering::Acquire)
                                || generation.load(Ordering::Acquire) != current
                            {
                                continue;
                            }
                            menu = None;
                            body.as_object_mut().unwrap().remove("message_id");
                        }
                        body["protect_content"] = json!(true);
                        let keyboard = if item.keys.is_empty() && item.target.is_none() {
                            None
                        } else {
                            let Some(keys) = SentMenu::prepare(current, item.keys, &mut body)
                            else {
                                continue;
                            };
                            Some(keys)
                        };
                        let Some(reply) = call(&token, "sendMessage", body) else {
                            connected.store(false, Ordering::Release);
                            break;
                        };
                        if let Some(sent) = keyboard {
                            if item.target.is_none() {
                                receipt.store(0, Ordering::Release)
                            }
                            menu = sent.bind(&reply, owner, bot, None);
                        }
                        thread::sleep(Duration::from_millis(1050));
                    }
                }
            })?;
        Ok(Some(worker))
    }
}

fn poll_params(cursor: &Cursor, first: bool) -> Value {
    // A negative offset discards old queued updates without executing them.
    json!({
        "offset":if first {-1} else {cursor.offset},
        "limit":if first {1} else {16},
        "timeout":if first {0} else {2},
        "allowed_updates":["message","callback_query"]
    })
}

struct Handle(*mut c_void);
impl Handle {
    fn new(raw: *mut c_void) -> Option<Self> {
        (!raw.is_null()).then(|| Self(raw))
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

fn request(token: &str, method: &str, body: Value) -> Option<Value> {
    // HTTPS only, no redirects, cookies or ambient Windows credentials.
    // Never expose request paths or Telegram response strings to logs.
    let payload = serde_json::to_vec(&body).ok()?;
    let len = u32::try_from(payload.len()).ok()?;
    let path = wide(format!("/bot{token}/{method}"));
    let headers = wide("Content-Type: application/json\r\n");
    // Each synchronous handle outlives its children and borrowed buffers.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            wide("Orbit").as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        if WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 9000) == 0 {
            return None;
        }
        let connection = Handle::new(WinHttpConnect(
            session.0,
            wide("api.telegram.org").as_ptr(),
            443,
            0,
        ))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            wide("POST").as_ptr(),
            path.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let flags =
            WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
        if WinHttpSetOption(
            request.0,
            WINHTTP_OPTION_DISABLE_FEATURE,
            (&flags as *const u32).cast(),
            4,
        ) == 0
            || WinHttpSendRequest(
                request.0,
                headers.as_ptr(),
                u32::MAX,
                payload.as_ptr().cast(),
                len,
                len,
                0,
            ) == 0
            || WinHttpReceiveResponse(request.0, null_mut()) == 0
        {
            return None;
        }
        let mut status = 0u32;
        let mut size = 4;
        if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut size,
            null_mut(),
        ) == 0
            || status != 200
        {
            return None;
        }
        let begin = Instant::now();
        let mut response = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            let mut n = 0;
            if WinHttpReadData(request.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n) == 0
                || response.len() + n as usize > 1024 * 1024
                || begin.elapsed() > Duration::from_secs(15)
            {
                return None;
            }
            if n == 0 {
                break;
            }
            response.extend_from_slice(&buf[..n as usize]);
        }
        let mut reply: Value = serde_json::from_slice(&response).ok()?;
        if reply["ok"] != true {
            return None;
        }
        Some(reply.get_mut("result")?.take())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn run_is_only_a_typed_recipe() {
        assert_eq!(
            super::parse("/run 2 1 HIGH"),
            Some(super::Command::Run(2, 1, "high".into()))
        );
        for cmd in [
            "/run 0 1 high",
            "/run 1 0 high",
            "/run 1 2 high;cmd",
            "/run 1 2 high extra",
        ] {
            assert!(super::parse(cmd).is_none());
        }
    }
    use super::*;

    fn sample(id: i64) -> Value {
        json!({
            "update_id": id,
            "message": {
                "date": 1_000,
                "message_id": id,
                "chat": {"id": 42, "type":"private"},
                "from": {"id": 42, "is_bot": false},
                "text": "/status"
            }
        })
    }

    #[test]
    fn bot_requires_fresh_private_owner_message() {
        let mut c = Cursor::default();
        assert_eq!(c.take(&sample(1), 42, 1002), Some((1000, "/status")));
        assert_eq!(c.take(&sample(1), 42, 1002), None);
        assert_eq!(c.take(&sample(2), 43, 1002), None);
        assert_eq!(c.take(&sample(3), 42, 1061), None);
        assert_eq!(c.take(&sample(4), 42, 994), None);
        let mut duplicate = sample(5);
        duplicate["message"]["message_id"] = json!(1);
        assert_eq!(c.take(&duplicate, 42, 1002), None);
        for (i, (key, replacement)) in [
            ("from", json!({"id":43,"is_bot":false})),
            ("from", json!({"id":42,"is_bot":true})),
            ("chat", json!({"id":43,"type":"private"})),
            ("chat", json!({"id":42,"type":"group"})),
            ("forward_origin", json!({"type":"user"})),
            ("via_bot", json!({"id":101})),
            ("edit_date", json!(1001)),
            ("business_connection_id", json!("fixture")),
        ]
        .into_iter()
        .enumerate()
        {
            let mut update = sample(6 + i as i64);
            update["message"][key] = replacement;
            assert_eq!(c.take(&update, 42, 1002), None);
        }
        assert_eq!(c.offset, 14);
        assert_eq!(c.take(&sample(14), 42, 1002), Some((1000, "/status")));
    }

    #[test]
    fn mock_poll_skips_pending_and_replies_only_to_owner() {
        let settings = Settings {
            owner: 42,
            enabled: true,
            token: "107:mock".into(),
        };
        let (tx, rx) = sync_channel(8);
        let mut polls = 0;
        let worker = Worker::start_with(&settings, move |_, method, params| {
            tx.try_send((method.to_owned(), params)).ok()?;
            polls += 1;
            let command = |id, text: &str| {
                let mut u = sample(id);
                u["message"]["date"] = json!(now());
                u["message"]["text"] = json!(text);
                u
            };
            match polls {
                1 => Some(json!([command(77, "/stop")])),
                2 => Some(json!([
                    command(77, "/stop"),
                    command(78, "/status"),
                    command(79, "/help"),
                    command(80, "/unknown")
                ])),
                _ => None,
            }
        })
        .unwrap()
        .unwrap();
        let next = || rx.recv_timeout(Duration::from_secs(3)).unwrap();
        let (method, initial) = next();
        assert_eq!(method, "getUpdates");
        assert_eq!(initial["offset"], -1);
        assert_eq!(
            initial["allowed_updates"],
            json!(["message", "callback_query"])
        );
        assert_eq!(next().1["offset"], 78);
        for cmd in [Command::Status, Command::Help, Command::Help] {
            assert_eq!(
                worker.inbox.recv_timeout(Duration::from_secs(2)).unwrap().1,
                cmd
            );
        }
        assert!(worker.inbox.try_recv().is_err());
    }

    fn delivered(date: i64) -> Value {
        json!({"message_id":81,"date":date,"chat":{"id":42,"type":"private"},"from":{"id":107,"is_bot":true}})
    }

    fn callback(date: i64, data: &str) -> Value {
        json!({"from":{"id":42,"is_bot":false},"message":delivered(date),"id":"query","data":data})
    }

    #[test]
    fn owner_only_menu_is_single_use_and_never_executes_raw_data() {
        let mut body = json!({});
        let keys = vec![vec![
            ("فعال".into(), Command::Active),
            ("تنفيذ".into(), Command::Confirm(Box::new(Command::Resume))),
        ]];
        let pending = SentMenu::prepare(9, keys, &mut body).unwrap();
        let mut sent = pending.bind(&delivered(1000), 42, 107, None).unwrap();
        let buttons = &body["reply_markup"]["inline_keyboard"][0];
        let id = buttons[0]["callback_data"].as_str().unwrap();
        let second = buttons[1]["callback_data"].as_str().unwrap();
        assert_eq!(id.len(), 32);
        assert_ne!(id, second);
        let valid = callback(1000, id);
        assert_eq!(owner_callback(&valid, 42, 107), Some("query"));
        for (path, replacement) in [
            ("/from/id", json!(43)),
            ("/from/is_bot", json!(true)),
            ("/message/chat/id", json!(43)),
            ("/message/chat/type", json!("group")),
            ("/message/from/is_bot", json!(false)),
            ("/message/from/id", json!(108)),
        ] {
            let mut q = valid.clone();
            *q.pointer_mut(path).unwrap() = replacement;
            assert!(owner_callback(&q, 42, 107).is_none());
        }
        let mut changed = valid.clone();
        changed["message"]["message_id"] = json!(82);
        assert_eq!(sent.press(&changed, 9, 1002), None);
        assert_eq!(sent.press(&callback(1000, "/resume"), 9, 1002), None);
        assert_eq!(sent.press(&callback(1001, id), 9, 1002), None);
        assert_eq!(sent.press(&valid, 8, 1002), None);
        assert_eq!(sent.press(&valid, 9, 1061), None);
        assert_eq!(sent.press(&valid, 9, 1002), Some(Command::Active));
        assert_eq!(sent.press(&valid, 9, 1002), None);
        assert_eq!(sent.press(&callback(1000, second), 9, 1002), None);
    }

    #[test]
    fn mock_transport_delivers_localized_keyboard_and_acknowledges_owner_tap() {
        let settings = Settings {
            owner: 42,
            enabled: true,
            token: "107:mock".into(),
        };
        let (tx, rx) = sync_channel(4);
        let mut tap = None;
        let worker = Worker::start_with(&settings, move |_, method, params| match method {
            "getUpdates" if params["offset"] == -1 => Some(json!([])),
            "getUpdates" => {
                if let Some(q) = tap.take() {
                    return Some(json!([{"update_id":100,"callback_query":q}]));
                }
                thread::sleep(Duration::from_millis(10));
                Some(json!([]))
            }
            "sendMessage" => {
                let date = now();
                let id =
                    params["reply_markup"]["inline_keyboard"][0][0]["callback_data"].as_str()?;
                tap = Some(callback(date, id));
                tx.send(params).ok()?;
                Some(delivered(date))
            }
            "answerCallbackQuery" => {
                tx.send(params).ok()?;
                Some(json!(true))
            }
            _ => None,
        })
        .unwrap()
        .unwrap();
        let bot = Bot {
            file: PathBuf::new(),
            settings,
            worker: Some(worker),
        };
        bot.menu("گفتگوها", vec![vec![("فعال".into(), Command::Page(2, 1))]]);
        let next = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let body = next();
        assert_eq!(body["text"], "گفتگوها");
        assert_eq!(body["chat_id"], 42);
        assert_eq!(body["protect_content"], true);
        assert_eq!(
            body["reply_markup"]["inline_keyboard"][0][0]["text"],
            "فعال"
        );
        assert_eq!(next(), json!({"callback_query_id":"query"}));
        assert!(matches!(bot.next(), Some((Command::Page(2, 1), Some(_)))));
    }

    #[test]
    fn edit_freshness_requires_the_exact_confirmed_revision() {
        let mut body = json!({});
        let keys = vec![vec![("بازگشت".into(), Command::Back)]];
        let old = Message::read(&delivered(1_000)).unwrap();
        let mut reply = delivered(1_000);
        reply["edit_date"] = json!(1_120);
        for (path, wrong) in [
            ("/date", json!(999)),
            ("/message_id", json!(99)),
            ("/edit_date", json!(999)),
            ("/chat/id", json!(43)),
            ("/from/id", json!(108)),
        ] {
            let mut malformed = reply.clone();
            *malformed.pointer_mut(path).unwrap() = wrong;
            let pending = SentMenu::prepare(8, keys.clone(), &mut body).unwrap();
            assert!(pending.bind(&malformed, 42, 107, Some(old)).is_none());
        }
        let pending = SentMenu::prepare(8, keys.clone(), &mut body).unwrap();
        assert!(pending.bind(&reply, 42, 107, None).is_none());
        let pending = SentMenu::prepare(8, keys, &mut body).unwrap();
        let mut sent = pending.bind(&reply, 42, 107, Some(old)).unwrap();
        let key = body["reply_markup"]["inline_keyboard"][0][0]["callback_data"]
            .as_str()
            .unwrap();
        let mut q = callback(1000, key);
        assert!(sent.command(&q, 8, 1121).is_none());
        q["message"]["edit_date"] = json!(1_119);
        assert!(sent.command(&q, 8, 1121).is_none());
        q["message"] = reply;
        assert_eq!(sent.press(&q, 8, 1181), None);
        assert!(matches!(
            sent.command(&q, 8, 1121),
            Some((1120, Command::Back, Some((8, _))))
        ));
        assert!(sent.command(&q, 8, 1122).is_none());
    }

    #[test]
    fn mock_two_navigation_edits_and_protected_fallback_are_bound_to_the_tap() {
        let settings = Settings {
            owner: 42,
            enabled: true,
            token: "107:mock".into(),
        };
        let (tx, rx) = sync_channel(24);
        let mut taps = Vec::new();
        let mut serial = 120;
        let mut edits = 0;
        let mut last = None;
        let mut sent = 0;
        let mut original = 0;
        let worker = Worker::start_with(&settings, move |_, method, params| {
            if method == "getUpdates" {
                if params["offset"] == -1 {
                    return Some(json!([]));
                }
                if taps.is_empty() {
                    thread::sleep(Duration::from_millis(10))
                }
                return Some(Value::Array(std::mem::take(&mut taps)));
            }
            tx.send((method.to_owned(), params.clone())).ok()?;
            let mut message = match method {
                "sendMessage" => {
                    sent += 1;
                    if sent == 1 {
                        original = now()
                    }
                    let mut m = delivered(now());
                    m["message_id"] = json!(80 + sent);
                    m
                }
                "editMessageText" => {
                    edits += 1;
                    if edits == 4 {
                        return None;
                    }
                    let mut m = delivered(original);
                    m["edit_date"] = json!(now());
                    m
                }
                "answerCallbackQuery" => return Some(json!(true)),
                _ => return None,
            };
            if let Some(id) =
                params["reply_markup"]["inline_keyboard"][0][0]["callback_data"].as_str()
            {
                message["reply_markup"] = params["reply_markup"].clone();
                let mut q = callback(original, id);
                q["message"] = message.clone();
                if let Some(previous) = last.replace(q.clone()) {
                    // Replaying the previous callback can only get an acknowledgement.
                    serial += 1;
                    taps.push(json!({"update_id":serial,"callback_query":previous}));
                }
                serial += 1;
                taps.push(json!({"update_id":serial,"callback_query":q}));
            }
            Some(message)
        })
        .unwrap()
        .unwrap();
        let bot = Bot {
            file: PathBuf::new(),
            settings,
            worker: Some(worker),
        };
        let next = |expected: &str| {
            let (method, body) = rx.recv_timeout(Duration::from_secs(6)).unwrap();
            assert_eq!(method, expected);
            body
        };
        let keys = |cmd| vec![vec![("کنترل".into(), cmd)]];
        bot.menu("🟢 شروع\n<demo&model>", keys(Command::Chats));
        let original = next("sendMessage");
        assert_eq!(original["protect_content"], true);
        assert_eq!(
            original["entities"],
            json!([{"type":"bold","offset":0,"length":7}])
        );
        assert!(original.get("parse_mode").is_none());
        next("answerCallbackQuery");
        let (cmd, mut target) = bot.next().unwrap();
        assert_eq!(cmd, Command::Chats);
        assert!(target.is_some());
        bot.send("notification");
        bot.reply("به‌روزرسانی…", vec![], target);
        let notification = next("sendMessage");
        assert_eq!(notification["text"], "notification");
        assert!(notification.get("message_id").is_none());
        let pending = next("editMessageText");
        assert_eq!(pending["message_id"], 81);
        assert_eq!(pending["reply_markup"]["inline_keyboard"], json!([]));
        bot.reply("گفتگوها", keys(Command::Back), target);
        for (label, button) in [("گفتگوها", Command::Back), ("شروع", Command::Status)] {
            let edit = next("editMessageText");
            assert_eq!(edit["text"], label);
            assert_eq!(edit["message_id"], 81);
            assert_eq!(edit["chat_id"], 42);
            assert!(edit.get("protect_content").is_none());
            assert!(edit["reply_markup"]["inline_keyboard"].is_array());
            next("answerCallbackQuery");
            next("answerCallbackQuery");
            let (clicked, latest) = bot.next().unwrap();
            assert_eq!(clicked, button);
            assert_ne!(latest, target);
            bot.reply("expired result", keys(Command::Status), target);
            target = latest;
            assert_eq!(bot.next(), None);
            if button == Command::Back {
                bot.reply("شروع", keys(Command::Status), target)
            }
        }
        bot.reply("وضعیت", keys(Command::Back), target);
        let failed = next("editMessageText");
        let fresh = next("sendMessage");
        assert_eq!(fresh["protect_content"], true);
        assert!(fresh.get("message_id").is_none());
        assert_ne!(fresh["reply_markup"], failed["reply_markup"]);
        next("answerCallbackQuery");
        next("answerCallbackQuery");
        assert!(matches!(bot.next(), Some((Command::Back, Some(_)))));
        assert_eq!(bot.next(), None);
    }

    #[test]
    fn only_bounded_typed_commands() {
        for (text, expected) in [
            ("/start", Command::Menu),
            ("/menu", Command::Menu),
            ("/help", Command::Help),
            ("/status", Command::Status),
            ("/models", Command::Models),
            ("/efforts", Command::Efforts),
            ("/active", Command::Active),
            ("/refresh", Command::Refresh),
            ("/effort 5", Command::Effort("5".into())),
            ("/model demo-1.2", Command::Model("demo-1.2".into())),
            ("/effort HIGH", Command::Effort("high".into())),
            ("/effort Persistent", Command::Effort("persistent".into())),
            ("/pause", Command::Pause),
            ("/stop", Command::Stop),
            ("/resume", Command::Resume),
            ("/auto off", Command::Auto(false)),
            ("/auto on", Command::Auto(true)),
            ("/chats", Command::Chats),
            ("/chat 12", Command::Chat(12)),
        ] {
            assert_eq!(parse(text), Some(expected));
        }
        for text in [
            "/stop@other",
            "/help now",
            "/start extra",
            "run",
            "/exec hello",
            "/resume extra",
            "/chat 0",
            "/chat -1",
            "/chat 5 6",
            "/auto yes",
            "/effort",
            "/model ../secret",
            "/effort high;echo",
            "/model x\n/stop",
            "/status\n",
            "/model $token",
        ] {
            assert_eq!(parse(text), None);
        }
        assert_eq!(parse(&format!("/model {}", "x".repeat(180))), None);
    }

    #[test]
    fn disabled_config_round_trip_without_network() {
        let dir = crate::platform::Scratch::new(&std::env::temp_dir()).unwrap();
        let mut bot = Bot::load(&dir.0).unwrap();
        assert!(!bot.enabled() && !bot.connected());
        assert_eq!(bot.owner(), 0);
        let token = format!("42:{}", "x".repeat(32));
        for bad in ["", "42:short", "42:one/two", "invalid"] {
            assert_eq!(bot.configure(true, 42, bad.into()), Err(Error::Invalid));
        }
        for id in ["0", "99999999999999999999"] {
            let bad = format!("{id}:{}", "x".repeat(32));
            assert_eq!(bot.configure(true, 42, bad), Err(Error::Invalid));
        }
        assert_eq!(bot.configure(true, -1, token.clone()), Err(Error::Invalid));
        bot.configure(false, 42, token.clone()).unwrap();
        let cipher = read(&bot.file, 4096).unwrap().unwrap();
        assert!(!String::from_utf8_lossy(&cipher).contains(&token));
        let mut bot = Bot::load(&dir.0).unwrap();
        assert_eq!(bot.owner(), 42);
        bot.configure(false, 42, String::new()).unwrap();
        assert!(bot.settings.token == token);
        assert_eq!(bot.next(), None);
        bot.send("offline");
        bot.configure(false, 0, String::new()).unwrap();
        let cleared = Bot::load(&dir.0).unwrap();
        assert!(!cleared.enabled() && cleared.settings.token.is_empty());
    }

    #[test]
    fn ui_handoff_drops_expired_commands_and_secret_echoes() {
        let (tx, inbox) = sync_channel(2);
        let (outbox, rx) = sync_channel(2);
        let worker = Worker {
            stop: Arc::new(AtomicBool::new(false)),
            connected: Arc::new(AtomicBool::new(true)),
            generation: Arc::new(AtomicU64::new(0)),
            receipt: Arc::new(AtomicI64::new(81)),
            inbox,
            outbox,
        };
        let bot = Bot {
            file: PathBuf::new(),
            settings: Settings {
                owner: 42,
                enabled: true,
                token: "fixture".into(),
            },
            worker: Some(worker),
        };
        tx.try_send((now() - FRESH - 1, Command::Resume, None))
            .unwrap();
        tx.try_send((now(), Command::Stop, None)).unwrap();
        assert_eq!(bot.next(), Some((Command::Stop, None)));
        assert_eq!(bot.next(), None);
        tx.try_send((now(), Command::Resume, Some((0, 81))))
            .unwrap();
        tx.try_send((now(), Command::Status, None)).unwrap();
        bot.invalidate();
        assert_eq!(bot.next(), Some((Command::Stale, Some(81))));
        assert_eq!(bot.next(), Some((Command::Status, None)));
        bot.send("text containing fixture");
        bot.reply(
            "from a previous bot",
            vec![vec![("back".into(), Command::Back)]],
            Some(82),
        );
        bot.menu("ok", vec![vec![("fixture".into(), Command::Menu)]]);
        assert!(rx.try_recv().is_err());
        let pages = "ش".repeat(2002);
        let keys = vec![vec![("العودة".into(), Command::Menu)]];
        bot.menu(&pages, keys.clone());
        let (a, b) = (rx.try_recv().unwrap(), rx.try_recv().unwrap());
        assert_eq!(a.text + &b.text, pages);
        assert!(a.keys.is_empty());
        assert_eq!(b.keys, keys);
    }
}
