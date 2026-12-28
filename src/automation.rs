//! Device-local, opt-in automation. The worker that owns the account vault is
//! the only component permitted to rotate profiles. A turn has its own cancel flag.
use crate::{
    model::*,
    platform as os,
    rotation::Mode,
    sessions::{self, Catalog, Event},
    telegram::{Bot, Command},
};
mod live;
mod menu;
mod monitor;
/// Translate known values for display only. Forward the exact CLI value at launch.
pub fn effort_label(level: &str, l: Locale) -> &str {
    match level {
        "none" => l.pick("None", "بدون استدلال", "دون استدلال"),
        "minimal" => l.pick("Minimal", "حداقلی", "أدنى"),
        "low" => l.pick("Low", "کم", "منخفض"),
        "medium" => l.pick("Medium", "متوسط", "متوسط"),
        "high" => l.pick("High", "زیاد", "مرتفع"),
        "xhigh" => l.pick("Extra high", "خیلی زیاد", "مرتفع جدًا"),
        "max" => l.pick("Max", "حداکثر", "أقصى"),
        "ultra" => l.pick("Ultra", "فوق‌العاده", "فائق"),
        "persistent" => l.pick("Persistent", "پیوسته", "مستمر"),
        "unlimited" => l.pick("Unlimited", "نامحدود", "بلا حدود"),
        "auto" => l.pick("Auto", "خودکار", "تلقائي"),
        _ => level,
    }
}
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    thread,
};

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Project {
    pub thread: String,
    pub model: String,
    pub effort: String,
    pub prompt: String,
    pub persistent: bool,
}
#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Plan {
    pub mode: Mode,
    pub paused: bool,
    pub jobs: Vec<Project>,
    pub selected: usize,
}
impl Plan {
    pub fn current(&self) -> Option<&Project> {
        self.jobs.get(self.selected)
    }
    pub fn enabled(&self) -> bool {
        !self.paused && self.mode != Mode::Off
    }
    fn bind(&mut self, thread: &str) {
        self.selected = self
            .jobs
            .iter()
            .position(|p| p.thread == thread)
            .unwrap_or_else(|| {
                self.jobs.push(Project {
                    thread: thread.into(),
                    ..Project::default()
                });
                self.jobs.len() - 1
            });
    }
}
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Field {
    Owner,
    Token,
    Prompt,
}
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum List {
    Threads,
    Models,
    Efforts,
}
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Op {
    Mode(Mode),
    Reload,
    Choose(List, usize),
    Clear,
    Persistent,
    Pause,
    Start,
    Stop,
    Bot,
    Forget,
}
enum Update {
    Settings(sessions::Receipt),
    State(Event),
    Done(Result<()>),
}
#[derive(PartialEq, Eq, Debug, Default, Clone, Copy)]
pub enum Phase {
    #[default]
    Ready,
    Starting,
    Running,
    Completed,
    Interrupted,
    Exhausted,
    Failed,
    Stopping,
}
impl Phase {
    pub fn label(self, l: Locale) -> &'static str {
        match self {
            Self::Ready => l.pick("Ready", "آماده", "جاهز"),
            Self::Starting => l.pick("Starting…", "شروع…", "جارٍ البدء…"),
            Self::Running => l.pick("Running", "در حال اجرا", "قيد التنفيذ"),
            Self::Completed => l.pick("Completed", "تکمیل شد", "اكتمل"),
            Self::Interrupted => l.pick("Stopped", "متوقف", "متوقف"),
            Self::Exhausted => l.pick("Quota reached", "پایان سهمیه", "نفدت الحصة"),
            Self::Failed => l.pick("Needs attention", "نیاز به بررسی", "تحقق من الحالة"),
            Self::Stopping => l.pick("Stopping…", "توقف…", "جارٍ الإيقاف…"),
        }
    }
}

pub struct Control {
    locale: Locale,
    live: live::Live,
    navigation: menu::Navigation,
    scan: Option<monitor::Scan>,
    running: Option<Project>,
    pub scan_error: Option<Error>,
    pub revision: u64,
    pub last_sync: i64,
    attempt: i64,
    notify_refresh: bool,
    pub plan: Plan,
    pub catalog: Catalog,
    pub phase: Phase,
    pub bot: Option<Bot>,
    pub owner: i64,
    pub progress: u64,
    pub quota: [Option<u8>; 2],
    pub next_check: i64,
    pub remote_cancel: bool,
    root: Option<PathBuf>,
    receiver: Option<Receiver<Update>>,
    cancel: Arc<AtomicBool>,
    demo: bool,
    error: Option<Error>,
    reported: i64,
}
impl Drop for Control {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
impl Control {
    pub fn new(demo: bool) -> Self {
        let mut c = Self {
            locale: Locale::default(),
            live: live::Live::default(),
            navigation: menu::Navigation::default(),
            scan: None,
            running: None,
            scan_error: None,
            revision: 0,
            last_sync: if demo { now() } else { 0 },
            attempt: 0,
            notify_refresh: false,
            plan: Plan::default(),
            catalog: Catalog::default(),
            phase: Phase::Ready,
            bot: None,
            owner: 0,
            progress: 0,
            quota: [None, None],
            next_check: now() + 60,
            remote_cancel: false,
            root: None,
            receiver: None,
            cancel: Arc::default(),
            demo,
            error: None,
            reported: 0,
        };
        if demo {
            c.catalog.models.push(sessions::Model {
                id: "sample".into(),
                name: "Example model".into(),
                is_default: true,
                efforts: [
                    "low",
                    "medium",
                    "high",
                    "xhigh",
                    "max",
                    "ultra",
                    "persistent",
                ]
                .into_iter()
                .map(str::to_string)
                .collect(),
                default_effort: "medium".into(),
            });
            c.catalog.chats.push(sessions::Chat {
                id: "sample".into(),
                name: "Sample workspace".into(),
                activity: sessions::Activity::Completed,
                model: "sample".into(),
                effort: "medium".into(),
                updated: now(),
            });
            c.catalog.chats.push(sessions::Chat {
                id: "secondary".into(),
                name: "UI review · Demo".into(),
                activity: sessions::Activity::Running,
                model: "sample".into(),
                effort: "high".into(),
                updated: now(),
            });
            c.catalog.chats.push(sessions::Chat {
                id: "third".into(),
                name: "Test suite · Demo".into(),
                activity: sessions::Activity::Waiting,
                model: "sample".into(),
                effort: "low".into(),
                updated: now(),
            });
        }
        c
    }
    pub fn init(&mut self) -> Result<()> {
        if self.demo {
            return Ok(());
        }
        let root = crate::store::Locations::system()?.root;
        os::private_dir(&root)?;
        if let Some(bytes) = os::read(&root.join("automation.vault"), 1 << 20)? {
            let data = os::protect(&bytes, false)?;
            let p: Plan = serde_json::from_slice(&data).map_err(|_| Error::Storage)?;
            if p.selected >= p.jobs.len().max(1) || p.jobs.len() > 100 {
                return Err(Error::Invalid);
            }
            self.plan = p;
        }
        self.root = Some(root.clone());
        let bot = Bot::load(&root)?;
        self.owner = bot.owner();
        self.bot = Some(bot);
        if self.bot_enabled() {
            self.discover()
        }
        Ok(())
    }
    pub fn language(&mut self, locale: Locale) {
        if self.locale != locale {
            self.locale = locale;
            self.invalidate_menu();
        }
    }
    fn invalidate_menu(&mut self) {
        self.notify_refresh = false;
        self.navigation.refresh = None;
        self.navigation.progress = None;
        self.live.reply_to = None;
        if let Some(b) = &self.bot {
            b.invalidate()
        }
    }
    fn save(&mut self, p: Plan) -> Result<()> {
        if !self.demo {
            let root = self.root.as_ref().ok_or(Error::Storage)?;
            let bytes = serde_json::to_vec(&p).map_err(|_| Error::Storage)?;
            if bytes.len() > 512 * 1024 {
                return Err(Error::Invalid);
            }
            os::atomic(&root.join("automation.vault"), &os::protect(&bytes, true)?)?;
        }
        self.invalidate_menu();
        self.plan = p;
        Ok(())
    }
    pub fn busy(&self) -> bool {
        self.receiver.is_some()
    }
    pub fn bot_enabled(&self) -> bool {
        self.bot.as_ref().is_some_and(Bot::enabled)
    }
    pub fn connected(&self) -> bool {
        self.bot.as_ref().is_some_and(Bot::connected)
    }
    pub fn input(&mut self, field: Field, value: String) -> Result<()> {
        if self.busy() {
            return Err(Error::Busy);
        }
        match field {
            Field::Owner => {
                let n = value.trim().parse::<i64>().map_err(|_| Error::Invalid)?;
                if n <= 0 || self.bot_enabled() {
                    return Err(Error::Invalid);
                }
                self.owner = n;
            }
            Field::Token => {
                if self.bot_enabled() || self.owner <= 0 || value.trim().is_empty() {
                    return Err(Error::Invalid);
                }
                self.bot
                    .as_mut()
                    .ok_or(Error::Unsupported)?
                    .configure(false, self.owner, value)?;
            }
            Field::Prompt => {
                let mut p = self.plan.clone();
                p.jobs.get_mut(p.selected).ok_or(Error::Missing)?.prompt = clean(&value, 1024);
                self.save(p)?;
            }
        }
        Ok(())
    }
    fn resume(&mut self, automatic: bool) -> Result<()> {
        if self.busy() || self.settings_busy() {
            return Err(Error::Busy);
        }
        let j = self.plan.current().cloned().ok_or(Error::Missing)?;
        if j.thread.is_empty() {
            return Err(Error::Invalid);
        }
        if self.chat(&j).is_some_and(|c| self.activity(c).active()) {
            return Err(Error::Active);
        }
        // The metadata from the picker can be stale. The session worker
        // checks live state again before starting a turn.
        if self.demo {
            self.phase = Phase::Completed;
            return Ok(());
        }
        let (tx, rx) = mpsc::channel();
        self.invalidate_menu();
        let (settings_tx, settings_rx) = mpsc::channel();
        self.live = live::Live::owner(settings_tx);
        self.running = Some(Project {
            thread: j.thread.clone(),
            model: j.model.clone(),
            effort: j.effort.clone(),
            ..Project::default()
        });
        self.phase = Phase::Starting;
        self.error = None;
        self.progress = 0;
        self.cancel = Arc::default();
        let cancel = self.cancel.clone();
        self.receiver = Some(rx);
        let locale = self.locale;
        thread::spawn(move || {
            let prompt = if j.prompt.is_empty() {
                locale.pick("Resume the last unfinished request in this thread. Inspect the current project state first. Do not repeat completed actions. If already done, stop.",
                "ابتدا وضعیت فعلی پروژه را بررسی کن. آخرین درخواست ناتمام این گفتگو را ادامه بده. کارهای انجام‌شده را تکرار نکن. اگر کار تمام شده است، متوقف شو.",
                "تحقّق أولًا من حالة المشروع الحالية. تابع آخر طلب غير مكتمل في هذه المحادثة. لا تكرّر الخطوات المكتملة. إذا انتهى العمل فتوقّف.")
            } else {
                &j.prompt
            };
            let result = sessions::resume(
                &j.thread,
                &j.model,
                &j.effort,
                prompt,
                automatic,
                sessions::TurnControl {
                    cancel: &cancel,
                    changes: &settings_rx,
                    receipt: &|r| {
                        let _ = tx.send(Update::Settings(r));
                    },
                },
                |e| {
                    let _ = tx.send(Update::State(e));
                },
            );
            let _ = tx.send(Update::Done(result));
        });
        Ok(())
    }
    pub fn stop(&mut self) {
        if self.busy() {
            self.cancel.store(true, Ordering::Release);
            self.phase = Phase::Stopping;
        }
    }
    pub fn apply(&mut self, op: Op) -> Result<()> {
        let mut p = self.plan.clone();
        if self.settings_busy()
            && matches!(
                op,
                Op::Choose(List::Threads, _) | Op::Clear | Op::Start | Op::Choose(List::Models, 0)
            )
        {
            return Err(Error::Busy);
        }
        if self.busy()
            && !matches!(
                op,
                Op::Stop
                    | Op::Reload
                    | Op::Pause
                    | Op::Forget
                    | Op::Bot
                    | Op::Mode(Mode::Off)
                    | Op::Persistent
                    | Op::Choose(List::Models | List::Efforts, _)
            )
        {
            return Err(Error::Busy);
        }
        match op {
            Op::Mode(m) => {
                p.mode = m;
                p.paused = false;
                self.next_check = now() + 15;
            }
            Op::Pause => {
                p.paused = !p.paused;
                self.next_check = now() + 15;
            }
            Op::Persistent => {
                let j = p.jobs.get_mut(p.selected).ok_or(Error::Missing)?;
                j.persistent = !j.persistent;
            }
            Op::Clear => {
                if p.current().is_some() {
                    p.jobs.remove(p.selected);
                }
                p.selected = 0;
                p.paused = true;
            }
            Op::Choose(List::Threads, i) => {
                let c = self.catalog.chats.get(i).ok_or(Error::Invalid)?;
                p.bind(&c.id);
                if p.jobs.len() > 100 {
                    return Err(Error::Invalid);
                }
            }
            Op::Choose(List::Models, i) => {
                let j = p.jobs.get_mut(p.selected).ok_or(Error::Missing)?;
                if i == 0 {
                    j.model.clear();
                    j.effort.clear();
                } else {
                    let m = self.catalog.models.get(i - 1).ok_or(Error::Invalid)?;
                    j.model.clone_from(&m.id);
                    j.effort.clone_from(&m.default_effort);
                }
            }
            Op::Choose(List::Efforts, i) => {
                let m = self.model().ok_or(Error::Unsupported)?;
                let job = p.jobs.get_mut(p.selected).ok_or(Error::Missing)?;
                job.effort = m.efforts.get(i).ok_or(Error::Invalid)?.clone();
                job.model.clone_from(&m.id);
            }
            Op::Reload => {
                self.discover();
                return Ok(());
            }
            Op::Start => return self.resume(false),
            Op::Stop => {
                self.stop();
                p.paused = true;
            }
            Op::Bot => {
                self.invalidate_menu();
                let b = self.bot.as_mut().ok_or(Error::Unsupported)?;
                if self.owner == 0 || b.owner() != self.owner {
                    return Err(Error::Invalid);
                }
                b.configure(!b.enabled(), self.owner, String::new())?;
                if b.enabled() && !self.busy() {
                    self.discover()
                }
                return Ok(());
            }
            Op::Forget => {
                self.invalidate_menu();
                self.bot
                    .as_mut()
                    .ok_or(Error::Unsupported)?
                    .configure(false, 0, String::new())?;
                self.owner = 0;
                return Ok(());
            }
        }
        self.save(p)?;
        self.choose_settings(op);
        Ok(())
    }

    fn tell(&self, text: &str) {
        if let Some(b) = &self.bot {
            b.send(text)
        }
    }
    pub fn after_switch(&mut self) -> Result<()> {
        self.invalidate();
        self.tell(self.locale.pick(
            "Codex account switched and verified.",
            "حساب کدکس تغییر کرد و تأیید شد.",
            "تم تبديل حساب كودكس والتحقّق منه.",
        ));
        self.next_check = now() + 120;
        if self.plan.enabled()
            && self.plan.current().is_some_and(|j| j.persistent)
            && let Err(e) = self.resume(true)
        {
            self.tell(self.locale.pick(
                "Could not continue. Check the project on your PC.",
                "ادامهٔ کار ممکن نبود. پروژه را در رایانه بررسی کنید.",
                "تعذّرت المتابعة. تحقّق من المشروع على الكمبيوتر.",
            ));
            self.phase = Phase::Failed;
            return Err(e);
        }
        Ok(())
    }
    pub fn poll(&mut self, locked: bool) -> Option<Error> {
        self.collect_scan();
        self.poll_settings();
        while let Some(rx) = &self.receiver {
            let msg = match rx.try_recv() {
                Ok(v) => v,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => Update::Done(Err(Error::Busy)),
            };
            match msg {
                Update::Settings(receipt) => self.accept_receipt(receipt),
                Update::State(e) => {
                    self.phase = match e {
                        Event::Running => Phase::Running,
                        Event::Progress => {
                            self.progress += 1;
                            Phase::Running
                        }
                        Event::Completed => Phase::Completed,
                        Event::Interrupted => Phase::Interrupted,
                        Event::Exhausted => Phase::Exhausted,
                    };
                    if e == Event::Progress && now() - self.reported >= 60 {
                        self.reported = now();
                        if let Some(id) = self.navigation.progress {
                            self.reply_current(id)
                        } else {
                            self.tell(&self.summary())
                        }
                    }
                }
                Update::Done(result) => {
                    self.receiver = None;
                    self.running = None;
                    self.attempt = 0;
                    self.phase = match result {
                        _ if self.cancel.load(Ordering::Acquire) => Phase::Interrupted,
                        Err(Error::Quota) => {
                            self.next_check = now();
                            Phase::Exhausted
                        }
                        Err(Error::Cancelled) => Phase::Interrupted,
                        Err(e) => {
                            self.error = Some(e);
                            Phase::Failed
                        }
                        Ok(()) => self.phase,
                    };
                    self.live.requests = None;
                    self.live.pending = None;
                    let target = self
                        .live
                        .reply_to
                        .take()
                        .or(self.navigation.progress.take());
                    self.live = live::Live::default();
                    if let Some(id) = target {
                        self.reply_current(id)
                    } else {
                        self.tell(&self.summary())
                    }
                }
            }
        }
        if let Some((cmd, target)) = self.bot.as_ref().and_then(Bot::next) {
            self.process_command(cmd, target, locked)
        }
        self.error.take()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encrypted_plan_round_trip() {
        let dir = os::Scratch::new(&std::env::temp_dir()).unwrap();
        let mut c = Control::new(false);
        c.root = Some(dir.0.clone());
        let mut p = Plan {
            mode: Mode::Best,
            ..Default::default()
        };
        p.bind("synthetic-thread");
        p.jobs[0].prompt = "private demonstration message".into();
        c.save(p).unwrap();
        let cipher = os::read(&dir.0.join("automation.vault"), 1 << 20)
            .unwrap()
            .unwrap();
        assert!(!String::from_utf8_lossy(&cipher).contains("synthetic-thread"));
        let restored: Plan = serde_json::from_slice(&os::protect(&cipher, false).unwrap()).unwrap();
        assert_eq!(restored.mode, Mode::Best);
        assert_eq!(
            restored.current().unwrap().prompt,
            "private demonstration message"
        );
    }
    #[test]
    fn allowlist_and_separate_project_settings() {
        let mut c = Control::new(true);
        assert!(c.remote(Command::Chat(1), false).is_err());
        assert!(c.remote(Command::Auto(true), false).is_err());
        c.apply(Op::Choose(List::Threads, 0)).unwrap();
        c.input(Field::Prompt, "Private sample".into()).unwrap();
        c.remote(Command::Model("sample".into()), false).unwrap();
        c.remote(Command::Effort("high".into()), false).unwrap();
        assert!(
            c.remote(Command::Effort("unsupported".into()), false)
                .is_err()
        );
        c.plan.bind("another");
        assert!(c.plan.current().unwrap().effort.is_empty());
        c.remote(Command::Chat(1), false).unwrap();
        assert_eq!(c.plan.current().unwrap().effort, "high");
        assert!(!c.summary().contains("Private sample"));
        assert!(c.remote(Command::Resume, true).is_err());
        c.apply(Op::Mode(Mode::Loop)).unwrap();
        assert!(c.remote(Command::Run(3, 1, "high".into()), false).is_err());
        assert!(
            c.remote(Command::Run(1, 1, "broken".into()), false)
                .is_err()
        );
        c.remote(Command::Run(1, 1, "high".into()), false).unwrap();
        c.remote(Command::Persistent(true), false).unwrap();
        c.after_switch().unwrap();
        assert_eq!(c.phase, Phase::Completed);
        c.remote(Command::Stop, false).unwrap();
        assert!(!c.plan.enabled());
    }
}
