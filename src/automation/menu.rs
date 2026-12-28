//! Telegram views contain only linked slot numbers, public model identifiers
//! and state. A callback selects a typed command kept by the local worker.
use super::*;
use crate::{sessions::Activity, telegram::Keyboard};
use Command::*;

const CHATS: usize = 0;
const ACTIVE: usize = 1;
const MODELS: usize = 2;
const LEVELS: usize = 3;
const PER_PAGE: usize = 8;

pub(super) struct Panel {
    pub text: String,
    pub keys: Keyboard,
}
type Button = (String, Command);
fn button(name: impl Into<String>, command: Command) -> Button {
    (name.into(), command)
}
fn confirm(name: &str, command: Command) -> Button {
    button(name, Confirm(Box::new(command)))
}
fn mark(yes: bool) -> &'static str {
    if yes { "✓ " } else { "" }
}
fn short(id: &str) -> String {
    let mut letters = id.chars().filter(|ch| {
        !ch.is_control() && !matches!(ch,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
    });
    let mut value = letters.by_ref().take(42).collect::<String>();
    if letters.next().is_some() {
        value.push('…')
    }
    if value.is_empty() {
        "—".into()
    } else {
        value
    }
}
fn level_name(id: &str, l: Locale) -> String {
    let local = effort_label(id, l);
    if !local.eq_ignore_ascii_case(id) {
        format!("{} ({})", local, short(id))
    } else {
        short(local)
    }
}
fn toggle(l: Locale, b: bool) -> &'static str {
    if b {
        l.pick("On", "روشن", "مفعّل")
    } else {
        l.pick("Off", "خاموش", "معطّل")
    }
}
fn home(l: Locale) -> Button {
    button(l.pick("Main menu", "منوی اصلی", "القائمة الرئيسية"), Menu)
}
fn models(l: Locale) -> Button {
    button(l.pick("Models", "مدل‌ها", "النماذج"), Models)
}
fn efforts(l: Locale) -> Button {
    button(l.pick("Reasoning", "سطح استدلال", "مستوى الاستدلال"), Efforts)
}
fn refresh(l: Locale) -> Button {
    button(l.pick("Refresh", "به‌روزرسانی", "تحديث"), Refresh)
}
fn chats(l: Locale) -> Button {
    button(
        l.pick("Linked chats", "گفتگوهای متصل", "المحادثات المرتبطة"),
        Chats,
    )
}
fn active(l: Locale) -> Button {
    button(
        l.pick("Active chats", "گفتگوهای فعال", "المحادثات النشطة"),
        Active,
    )
}
fn panel(text: String, keys: Keyboard) -> Panel {
    Panel { text, keys }
}

/// Keep only navigable views in history. Back never executes a prior action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Screen {
    #[default]
    Home,
    Help,
    List(usize, usize),
    Selected,
}
#[derive(Default)]
pub(super) struct Navigation {
    screen: Screen,
    trail: Vec<Screen>,
    confirm: bool,
    pub(super) refresh: Option<i64>,
    pub(super) progress: Option<i64>,
}
impl Navigation {
    fn visit(&mut self, s: Screen) {
        self.confirm = false;
        if s == Screen::Home {
            self.trail.clear();
        } else if self.screen != s {
            if self.trail.len() >= 12 {
                self.trail.remove(0);
            }
            self.trail.push(self.screen)
        }
        self.screen = s;
    }
    fn back(&mut self) {
        if self.confirm {
            self.confirm = false;
        } else {
            self.screen = self.trail.pop().unwrap_or_default();
        }
    }
    fn changed(&mut self, cmd: &Command) {
        let next = match cmd {
            Back => {
                self.back();
                return;
            }
            Menu | Status | Stale => Screen::Home,
            Help => Screen::Help,
            Active => Screen::List(ACTIVE, 0),
            Chats => Screen::List(CHATS, 0),
            Models => Screen::List(MODELS, 0),
            Efforts => Screen::List(LEVELS, 0),
            Page(k, n) => Screen::List(*k, *n),
            Confirm(_) => {
                self.confirm = true;
                return;
            }
            Refresh => return,
            Model(id) if !id.is_empty() => Screen::List(LEVELS, 0),
            Effort(_) if matches!(self.screen, Screen::List(LEVELS, _)) => self.screen,
            Chat(_) | Model(_) | Effort(_) | Run(..) => Screen::Selected,
            _ => self.screen,
        };
        self.visit(next)
    }
}
fn back(l: Locale) -> Button {
    button(l.pick("‹  Back", "بازگشت  ›", "رجوع  ›"), Back)
}
impl Control {
    fn current_screen(&self) -> Result<Panel> {
        let l = self.locale;
        match self.navigation.screen {
            Screen::Home => Ok(self.dashboard("")),
            Screen::Selected => {
                Ok(self.dashboard(l.pick("Selected chat", "گفتگوی انتخاب‌شده", "المحادثة المحددة")))
            }
            Screen::Help => Ok(self.help()),
            Screen::List(k, p) => self.list(k, p),
        }
    }
    fn with_navigation(&self, mut p: Panel) -> Panel {
        if !p.keys.is_empty() && (self.navigation.screen != Screen::Home || self.navigation.confirm)
        {
            let l = self.locale;
            p.keys.retain(|row| !matches!(row.as_slice(), [(_, Menu)]));
            p.keys.push(vec![back(l), home(l)]);
        }
        p
    }
    pub(super) fn reply_current(&self, id: i64) {
        if let Some(b) = &self.bot
            && let Ok(p) = self.current_screen()
        {
            let p = self.with_navigation(p);
            b.reply(&p.text, p.keys, Some(id))
        }
    }
    pub(super) fn remote(&mut self, cmd: Command, locked: bool) -> Result<Panel> {
        if cmd == Back {
            self.navigation.back();
            return self.current_screen().map(|p| self.with_navigation(p));
        }
        let mut p = self.execute(cmd.clone(), locked)?;
        self.navigation.changed(&cmd);
        if matches!(cmd, Effort(_) | Chat(_) | Model(_)) {
            p = self.current_screen()?;
        }
        Ok(self.with_navigation(p))
    }
    pub(super) fn process_command(&mut self, cmd: Command, target: Option<i64>, locked: bool) {
        self.notify_refresh = false;
        self.navigation.refresh = None;
        self.navigation.progress = None;
        self.live.reply_to = None;
        if target.is_none() && !matches!(cmd, Back) {
            self.navigation = Navigation::default()
        }
        let response = self.remote(cmd.clone(), locked);
        if response.is_ok() {
            if self.busy()
                && !self.navigation.confirm
                && matches!(self.navigation.screen, Screen::Home | Screen::Selected)
            {
                self.navigation.progress = target;
            }
            if cmd == Refresh {
                self.navigation.refresh = target;
            }
            if matches!(cmd, Model(_) | Effort(_)) && self.live.pending.is_some() {
                self.live.reply_to = target
            }
        }
        let p = response.unwrap_or_else(|e| {
            self.navigation.confirm = false;
            self.with_navigation(self.error_panel(e))
        });
        if let Some(b) = &self.bot {
            b.reply(&p.text, p.keys, target)
        }
    }
}

impl Control {
    pub(super) fn slot_report(&self, index: usize, j: &Project) -> String {
        let l = self.locale;
        let chat = self.chat(j);
        let (model, effort) = chat.map(|c| self.observed(c)).unwrap_or_default();
        let (next, level) = self.effective(j);
        let state = chat.map_or(Activity::Unknown, |c| self.activity(c));
        format!(
            "{}{} {} · {}\n{}  {} / {}\n{}  {} / {}\n{}  {}",
            mark(index == self.plan.selected),
            l.pick("Chat", "گفتگو", "المحادثة"),
            index + 1,
            state.label(l),
            l.pick("Codex", "گزارش کدکس", "إعدادات كودكس"),
            short(model),
            level_name(effort, l),
            l.pick("Orbit selection", "انتخاب اوربیت", "اختيار أوربت"),
            short(next),
            level_name(level, l),
            l.pick("Auto-continue", "ادامهٔ خودکار", "المتابعة التلقائية"),
            toggle(l, j.persistent)
        )
    }
    pub(super) fn summary(&self) -> String {
        let l = self.locale;
        let mut lines = vec![format!("Orbit   •   {}", self.phase.label(l))];
        if self.progress > 0 {
            lines.push(format!(
                "{}  {}",
                l.pick("Events", "رویدادها", "الأحداث"),
                self.progress
            ));
        }
        let mode = match self.plan.mode {
            Mode::Off => l.pick("Manual", "دستی", "يدوي"),
            Mode::Loop => l.pick("Round robin", "حلقه‌ای", "بالتناوب"),
            Mode::Best => l.pick("Most quota left", "بیشترین سهمیه", "أكبر حصة متبقية"),
        };
        let paused = if self.plan.paused && self.plan.mode != Mode::Off {
            l.pick(" · Paused", " · متوقف", " · معلّق")
        } else {
            ""
        };
        lines.push(format!(
            "{}  {mode}{paused}",
            l.pick("Switching", "جابه‌جایی", "التبديل")
        ));
        lines.push(String::new());
        lines.push(match self.plan.current() {
            Some(j) => self.slot_report(self.plan.selected, j),
            None => l
                .pick(
                    "Link a chat in Orbit under Automation → Chats.",
                    "در برنامهٔ Orbit از بخش «خودکار» و سپس «گفتگوها» یک گفتگو انتخاب کنید.",
                    "اربط محادثة في Orbit من «الأتمتة» ثم «المحادثات».",
                )
                .into(),
        });
        if self.plan.current().is_some() {
            lines.push(format!("◆  {}", self.live_label(l)))
        }
        if self.stale() {
            lines.push(
                l.pick(
                    "Refresh to check the latest settings.",
                    "برای دریافت آخرین وضعیت، به‌روزرسانی کنید.",
                    "حدّث البيانات لعرض آخر حالة.",
                )
                .into(),
            )
        }
        lines.join("\n")
    }
    pub(super) fn tell_dashboard(&mut self, notice: &str) {
        let target = self.navigation.refresh.take();
        if let Some(b) = &self.bot {
            let Ok(mut p) = self.current_screen() else {
                return;
            };
            p.text = format!("{notice}\n\n{}", p.text);
            let p = self.with_navigation(p);
            b.reply(&p.text, p.keys, target)
        }
    }
    fn dashboard(&self, notice: &str) -> Panel {
        let l = self.locale;
        let [short, week] = self
            .quota
            .map(|n| n.map(|x| format!("{x}%")).unwrap_or_else(|| "—".into()));
        let prefix = if notice.is_empty() {
            String::new()
        } else {
            format!("{notice}\n\n")
        };
        let text = format!(
            "{}{}\n\n{}\n{}  {}  ·  {}  {}",
            prefix,
            self.summary(),
            l.pick("Remaining quota", "سهمیهٔ باقی‌مانده", "الحصة المتبقية"),
            l.pick("5 h", "۵ ساعت", "٥ ساعات"),
            short,
            l.pick("7 d", "۷ روز", "٧ أيام"),
            week
        );
        let mut keys = vec![vec![active(l), chats(l)]];
        if let Some(j) = self.plan.current() {
            keys.push(vec![models(l), efforts(l)]);
            let auto = if j.persistent {
                l.pick(
                    "Disable auto-continue",
                    "خاموش کردن ادامهٔ خودکار",
                    "تعطيل المتابعة التلقائية",
                )
            } else {
                l.pick(
                    "Enable auto-continue",
                    "روشن کردن ادامهٔ خودکار",
                    "تفعيل المتابعة التلقائية",
                )
            };
            keys.push(vec![confirm(auto, Persistent(!j.persistent))]);
            if self.busy() {
                keys.push(vec![confirm(
                    l.pick("Stop Orbit turn", "توقف اجرای Orbit", "إيقاف دور Orbit"),
                    Stop,
                )]);
            } else if !self.chat(j).is_some_and(|c| self.activity(c).active()) {
                keys.push(vec![confirm(
                    l.pick("Continue chat", "ادامهٔ گفتگو", "متابعة المحادثة"),
                    Resume,
                )]);
            }
        }
        if self.plan.mode != Mode::Off {
            let action = if self.plan.paused {
                l.pick("Resume switching", "ازسرگیری جابه‌جایی", "استئناف التبديل")
            } else {
                l.pick("Pause switching", "توقف جابه‌جایی", "تعليق التبديل")
            };
            keys.push(vec![confirm(action, Auto(self.plan.paused))]);
        }
        keys.push(vec![
            refresh(l),
            button(l.pick("Help", "راهنما", "المساعدة"), Help),
        ]);
        panel(text, keys)
    }

    fn help(&self) -> Panel {
        let l = self.locale;
        let title = l.pick(
            "Orbit  ·  Quick guide",
            "اوربیت  ·  راهنمای سریع",
            "أوربت  ·  دليل سريع",
        );
        let text=l.pick(
        "1. Link a chat in Orbit on your PC.\n2. Tap a chat number, then Models or Reasoning.\n3. Check the status above the buttons. A check mark shows your choice. Codex confirms live changes separately.\n\nBack returns one screen. Send /start for a new menu after 60 seconds.",
        "۱. در برنامهٔ اوربیت یک گفتگو را متصل کنید.\n۲. شمارهٔ گفتگو و سپس مدل یا سطح استدلال را انتخاب کنید.\n۳. وضعیت را بالای دکمه‌ها ببینید. تیک، انتخاب شماست. نتیجهٔ اعمال در کدکس جداگانه نمایش داده می‌شود.\n\nبا «بازگشت» یک مرحله برگردید. بعد از ۶۰ ثانیه برای منوی تازه /start بفرستید.",
        "١. اربط محادثة في أوربت على الكمبيوتر.\n٢. اختر رقم المحادثة ثم النموذج أو مستوى الاستدلال.\n٣. راجع الحالة فوق الأزرار. تشير علامة ✓ إلى اختيارك. يظهر تأكيد كودكس للتطبيق المباشر بشكل منفصل.\n\nاضغط «رجوع» للعودة خطوة واحدة. بعد ٦٠ ثانية أرسل /start لفتح قائمة جديدة.");
        panel(
            format!("{title}\n\n{text}"),
            vec![vec![chats(l), active(l)]],
        )
    }

    fn confirmation(&self, command: Command) -> Result<Panel> {
        let l = self.locale;
        let q = match command {
            Resume => l.pick(
                "Start a new turn with the saved message?",
                "نوبت تازه‌ای با پیام ذخیره‌شده شروع شود؟",
                "هل تريد بدء دور جديد بالرسالة المحفوظة؟",
            ),
            Stop => l.pick(
                "Stop Orbit’s turn and pause switching?",
                "اجرای Orbit و جابه‌جایی خودکار متوقف شوند؟",
                "هل تريد إيقاف دور Orbit وتعليق التبديل؟",
            ),
            Persistent(true) => l.pick(
                "Continue unfinished work after an automatic switch?",
                "پس از جابه‌جایی خودکار، کار ناتمام ادامه پیدا کند؟",
                "هل تريد متابعة العمل غير المكتمل بعد التبديل التلقائي؟",
            ),
            Persistent(false) => l.pick(
                "Disable auto-continue for this chat?",
                "ادامهٔ خودکار این گفتگو خاموش شود؟",
                "هل تريد تعطيل المتابعة التلقائية لهذه المحادثة؟",
            ),
            Auto(true) => l.pick(
                "Resume automatic account switching?",
                "جابه‌جایی خودکار حساب‌ها از سر گرفته شود؟",
                "هل تريد استئناف تبديل الحسابات تلقائيًا؟",
            ),
            Auto(false) => l.pick(
                "Pause automatic account switching?",
                "جابه‌جایی خودکار حساب‌ها متوقف شود؟",
                "هل تريد تعليق تبديل الحسابات تلقائيًا؟",
            ),
            _ => return Err(Error::Invalid),
        };
        Ok(panel(
            format!("{}\n\n{q}", self.summary()),
            vec![vec![
                button(l.pick("Confirm", "تأیید", "تأكيد"), command),
                button(l.pick("Cancel", "لغو", "إلغاء"), Menu),
            ]],
        ))
    }
    fn list(&self, kind: usize, page: usize) -> Result<Panel> {
        let l = self.locale;
        let mut keys = vec![];
        let mut lines = vec![];
        let indices = (0..self.plan.jobs.len())
            .filter(|&i| {
                kind != ACTIVE
                    || self
                        .chat(&self.plan.jobs[i])
                        .is_some_and(|c| self.activity(c).active())
            })
            .collect::<Vec<_>>();
        let current = self.plan.current();
        let total = match kind {
            ACTIVE | CHATS => indices.len(),
            MODELS => self.catalog.models.len(),
            LEVELS => self.model().map_or(0, |m| m.efforts.len()),
            _ => return Err(Error::Invalid),
        };
        let title = match kind {
            ACTIVE => active(l),
            CHATS => chats(l),
            MODELS => models(l),
            _ => efforts(l),
        }
        .0;
        let size = if matches!(kind, CHATS | ACTIVE) {
            4
        } else {
            PER_PAGE
        };
        let pages = total.div_ceil(size).max(1);
        let page = page.min(pages - 1);
        let start = page * size;
        let end = (start + size).min(total);
        lines.push(format!("Orbit   •   {title}   ·   {total}"));
        if self.stale() {
            lines.push(
                l.pick(
                    "Readings may be out of date. Refresh before choosing.",
                    "ممکن است اطلاعات قدیمی باشد. پیش از انتخاب به‌روزرسانی کنید.",
                    "قد تكون البيانات قديمة. حدّثها قبل الاختيار.",
                )
                .into(),
            )
        }
        if matches!(kind, CHATS | ACTIVE) {
            if total == 0 {
                lines.push(
                    if kind == ACTIVE && !self.plan.jobs.is_empty() {
                        l.pick(
                            "No linked chat is currently reported active.",
                            "در حال حاضر هیچ گفتگوی متصلی فعال گزارش نشده است.",
                            "لا توجد محادثات مرتبطة مُبلّغ عنها كنشطة حاليًا.",
                        )
                    } else {
                        l.pick(
                            "Select a chat in Orbit first.",
                            "ابتدا یک گفتگو را در Orbit انتخاب کنید.",
                            "اختر محادثة في Orbit أولًا.",
                        )
                    }
                    .into(),
                );
            }
            for &i in &indices[start..end] {
                let job = &self.plan.jobs[i];
                let state = self
                    .chat(job)
                    .map_or(Activity::Unknown, |c| self.activity(c));
                let label = format!(
                    "{}{} {} · {}",
                    mark(i == self.plan.selected),
                    l.pick("Chat", "گفتگو", "المحادثة"),
                    i + 1,
                    state.label(l)
                );
                lines.push(self.slot_report(i, job));
                keys.push(vec![button(label, Chat(i + 1))]);
            }
        } else {
            let Some(job) = current else {
                return Ok(self.dashboard(l.pick(
                    "Select a linked chat first.",
                    "ابتدا یک گفتگوی متصل را انتخاب کنید.",
                    "اختر محادثة مرتبطة أولًا.",
                )));
            };
            let (model, level) = self.effective(job);
            lines.push(self.slot_report(self.plan.selected, job));
            lines.push(format!("◆  {}", self.live_label(l)));
            if kind == MODELS {
                for (i, m) in self.catalog.models.iter().enumerate().take(end).skip(start) {
                    let name = format!("{}{} · {}", mark(m.id == model), i + 1, short(&m.id));
                    let levels = l.pick("levels", "سطح", "مستويات");
                    keys.push(vec![button(
                        format!("{name} · {} {levels}", m.efforts.len()),
                        Model(m.id.clone()),
                    )]);
                }
                keys.push(vec![button(
                    l.pick(
                        "Use chat settings",
                        "استفاده از تنظیمات گفتگو",
                        "استخدام إعدادات المحادثة",
                    ),
                    Model(String::new()),
                )]);
            } else if let Some(m) = self.model() {
                let mut row = Vec::new();
                if !m.default_effort.is_empty() {
                    lines.push(format!(
                        "{}  {}",
                        l.pick("Default", "پیش‌فرض", "الافتراضي"),
                        level_name(&m.default_effort, l)
                    ));
                }
                for (i, id) in m.efforts.iter().enumerate().take(end).skip(start) {
                    let name = level_name(id, l);
                    let label = format!("{}{} · {}", mark(id == level), i + 1, name);
                    let wide = label.chars().count() > 17;
                    if wide && !row.is_empty() {
                        keys.push(std::mem::take(&mut row))
                    }
                    row.push(button(label, Effort(id.clone())));
                    if wide || row.len() == 2 {
                        keys.push(std::mem::take(&mut row))
                    }
                }
                if !row.is_empty() {
                    keys.push(row)
                }
            }
            if total == 0 {
                lines.push(
                    l.pick(
                        "Refresh or choose an available model.",
                        "به‌روزرسانی کنید یا یک مدل در دسترس انتخاب کنید.",
                        "حدّث البيانات أو اختر نموذجًا متاحًا.",
                    )
                    .into(),
                )
            }
        }
        if pages > 1 {
            let mut nav = vec![];
            lines.push(format!(
                "{} {}/{}",
                l.pick("Page", "صفحه", "الصفحة"),
                page + 1,
                pages
            ));
            if page > 0 {
                nav.push(button(
                    l.pick("Previous", "قبلی", "السابقة"),
                    Page(kind, page - 1),
                ))
            }
            if page + 1 < pages {
                nav.push(button(
                    l.pick("Next", "بعدی", "التالية"),
                    Page(kind, page + 1),
                ))
            }
            keys.push(nav);
        }
        let other = match kind {
            ACTIVE => chats(l),
            CHATS => active(l),
            MODELS => efforts(l),
            _ => models(l),
        };
        keys.push(vec![other, refresh(l)]);
        keys.push(vec![home(l)]);
        Ok(panel(lines.join("\n\n"), keys))
    }
    pub(super) fn error_panel(&self, e: Error) -> Panel {
        let l = self.locale;
        self.dashboard(match e {
            Error::Missing => l.pick(
                "Choose a linked chat first.",
                "ابتدا یک گفتگوی متصل انتخاب کنید.",
                "اختر محادثة مرتبطة أولًا.",
            ),
            Error::Active => l.pick(
                "This chat already has an active turn.",
                "این گفتگو در حال اجراست.",
                "هناك دور نشط في هذه المحادثة.",
            ),
            Error::Busy => l.pick(
                "Orbit is busy. Try again shortly.",
                "Orbit مشغول است. کمی بعد دوباره تلاش کنید.",
                "تطبيق Orbit مشغول. أعد المحاولة بعد قليل.",
            ),
            Error::Invalid => l.pick(
                "That choice is unavailable. Recheck the list.",
                "این انتخاب در دسترس نیست. فهرست را بررسی کنید.",
                "هذا الخيار غير متاح. راجع القائمة.",
            ),
            Error::Unsupported => l.pick(
                "This option is unavailable. Check the model or local settings.",
                "این گزینه در دسترس نیست. مدل یا تنظیمات برنامه را بررسی کنید.",
                "هذا الخيار غير متاح. تحقّق من النموذج أو إعدادات التطبيق.",
            ),
            _ => l.pick(
                "Could not complete this action. Check Orbit on this PC.",
                "درخواست انجام نشد. وضعیت Orbit را در رایانه بررسی کنید.",
                "تعذّر تنفيذ الطلب. تحقّق من Orbit على الكمبيوتر.",
            ),
        })
    }
    fn execute(&mut self, cmd: Command, locked: bool) -> Result<Panel> {
        let l = self.locale;
        match cmd {
            Menu | Status => return Ok(self.dashboard("")),
            Back => return self.current_screen(),
            Help => return Ok(self.help()),
            Stale => {
                return Ok(self.dashboard(l.pick(
                    "This button expired. Use the latest menu.",
                    "این دکمه منقضی شده است. از منوی تازه استفاده کنید.",
                    "انتهت صلاحية الزر. استخدم أحدث قائمة.",
                )));
            }
            Confirm(command) => return self.confirmation(*command),
            Refresh => {
                if self.demo {
                    return self.current_screen();
                }
                self.notify_refresh = true;
                self.discover();
                return Ok(panel(
                    l.pick(
                        "Refreshing chats and models…",
                        "در حال به‌روزرسانی گفتگوها و مدل‌ها…",
                        "جارٍ تحديث المحادثات والنماذج…",
                    )
                    .into(),
                    vec![],
                ));
            }
            Page(kind, page) => return self.list(kind, page),
            Models => return self.list(MODELS, 0),
            Efforts => return self.list(LEVELS, 0),
            Active => return self.list(ACTIVE, 0),
            Chats => return self.list(CHATS, 0),
            Pause | Auto(false) | Stop => {
                self.remote_cancel = true;
                if cmd == Stop {
                    self.stop()
                }
                if !self.plan.paused {
                    self.apply(Op::Pause)?
                }
            }
            _ if self.settings_busy() && matches!(cmd, Chat(_) | Run(..) | Resume) => {
                return Err(Error::Busy);
            }
            _ if locked
                || (self.busy() && !matches!(cmd, Model(_) | Effort(_) | Persistent(_))) =>
            {
                return Err(Error::Busy);
            }
            Auto(true) => {
                if self.plan.mode == Mode::Off {
                    return Err(Error::Unsupported);
                }
                if self.plan.paused {
                    self.apply(Op::Pause)?
                }
            }
            Chat(n) => {
                if n == 0 || n > self.plan.jobs.len() {
                    return Err(Error::Invalid);
                }
                let mut p = self.plan.clone();
                p.selected = n - 1;
                self.save(p)?;
                self.live = live::Live::default();
            }
            Model(id) if id.is_empty() => self.apply(Op::Choose(List::Models, 0))?,
            Model(id) => {
                let index = self
                    .catalog
                    .models
                    .iter()
                    .position(|m| m.id == id)
                    .map(|i| i + 1)
                    .or_else(|| id.parse::<usize>().ok().filter(|&i| i > 0))
                    .ok_or(Error::Invalid)?;
                self.apply(Op::Choose(List::Models, index))?;
                return self.list(LEVELS, 0);
            }
            Effort(level) => {
                let i = self
                    .model()
                    .and_then(|m| {
                        m.efforts
                            .iter()
                            .position(|e| e.eq_ignore_ascii_case(&level))
                            .or_else(|| {
                                level
                                    .parse::<usize>()
                                    .ok()?
                                    .checked_sub(1)
                                    .filter(|i| *i < m.efforts.len())
                            })
                    })
                    .ok_or(Error::Unsupported)?;
                self.apply(Op::Choose(List::Efforts, i))?;
            }
            Persistent(on) => {
                if self.plan.current().ok_or(Error::Missing)?.persistent != on {
                    self.apply(Op::Persistent)?
                }
            }
            Run(n, m, level) => {
                let mut p = self.plan.clone();
                p.selected = n.checked_sub(1).ok_or(Error::Invalid)?;
                let job = p.jobs.get_mut(p.selected).ok_or(Error::Invalid)?;
                if self.chat(job).is_some_and(|c| self.activity(c).active()) {
                    return Err(Error::Active);
                }
                let model = self
                    .catalog
                    .models
                    .get(m.checked_sub(1).ok_or(Error::Invalid)?)
                    .ok_or(Error::Invalid)?;
                let effort = model
                    .efforts
                    .iter()
                    .find(|e| e.eq_ignore_ascii_case(&level))
                    .ok_or(Error::Unsupported)?;
                job.model.clone_from(&model.id);
                job.effort.clone_from(effort);
                self.save(p)?;
                self.resume(false)?;
            }
            Resume => self.resume(false)?,
        }
        Ok(self.dashboard(l.pick("Request accepted.", "درخواست پذیرفته شد.", "تم قبول الطلب.")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn linked() -> Control {
        let mut c = Control::new(true);
        c.apply(Op::Choose(List::Threads, 0)).unwrap();
        c.apply(Op::Choose(List::Threads, 1)).unwrap();
        c.input(Field::Prompt, "PRIVATE_DEMO".into()).unwrap();
        c
    }
    fn click(panel: &Panel, target: &Command) -> Command {
        panel
            .keys
            .iter()
            .flatten()
            .find(|(_, cmd)| cmd == target)
            .unwrap()
            .1
            .clone()
    }
    #[test]
    fn back_repaints_the_previous_screen_without_repeating_writes() {
        let mut c = linked();
        for lang in Locale::ALL {
            c.language(lang);
            c.remote(Menu, false).unwrap();
            let chats = c.remote(Active, false).unwrap();
            let selected = c.remote(click(&chats, &Chat(2)), false).unwrap();
            let models = c.remote(click(&selected, &Models), false).unwrap();
            let levels = c
                .remote(click(&models, &Model("sample".into())), false)
                .unwrap();
            let chosen = c
                .remote(click(&levels, &Effort("persistent".into())), false)
                .unwrap();
            assert!(
                chosen
                    .keys
                    .iter()
                    .flatten()
                    .any(|(label, action)| label.starts_with('✓')
                        && action == &Effort("persistent".into()))
            );
            let models = c.remote(click(&chosen, &Back), false).unwrap();
            assert_eq!(c.navigation.screen, Screen::List(MODELS, 0));
            let selected = c.remote(click(&models, &Back), false).unwrap();
            assert_eq!(c.navigation.screen, Screen::Selected);
            let active = c.remote(click(&selected, &Back), false).unwrap();
            assert_eq!(c.navigation.screen, Screen::List(ACTIVE, 0));
            c.remote(click(&active, &Back), false).unwrap();
            assert_eq!(c.navigation.screen, Screen::Home);
            assert_eq!(c.plan.current().unwrap().effort, "persistent");
            let q = c
                .remote(Confirm(Box::new(Persistent(true))), false)
                .unwrap();
            c.remote(click(&q, &Back), false).unwrap();
            assert!(!c.plan.current().unwrap().persistent);
            assert_eq!(c.phase, Phase::Ready);
        }
    }
    #[test]
    fn language_tracks_the_app_and_the_next_turn_is_independent() {
        let mut c = linked();
        for (locale, active_label, effort, stale) in [
            (Locale::En, "Active chats", "Persistent", "expired"),
            (Locale::Fa, "گفتگوهای فعال", "پیوسته", "منقضی"),
            (Locale::Ar, "المحادثات النشطة", "مستمر", "انتهت"),
        ] {
            c.language(locale);
            let main = c.remote(Menu, false).unwrap();
            assert_eq!(main.keys[0][0].0, active_label);
            let list = c.remote(click(&main, &Active), false).unwrap();
            assert_eq!(list.keys[0][0].1, Chat(2));
            assert!(
                !list
                    .keys
                    .iter()
                    .flatten()
                    .any(|(_, cmd)| matches!(cmd, Chat(1 | 3)))
            );
            let selected = c.remote(click(&list, &Chat(2)), false).unwrap();
            let levels = c.remote(click(&selected, &Efforts), false).unwrap();
            assert_eq!(
                levels
                    .keys
                    .iter()
                    .flatten()
                    .filter(|(_, cmd)| matches!(cmd, Effort(_)))
                    .count(),
                7
            );
            assert!(levels.keys.iter().flatten().any(|(name,cmd)|name.contains(effort)&&cmd==&Effort("persistent".into())));
            let done = c
                .remote(click(&levels, &Effort("persistent".into())), false)
                .unwrap();
            let job = c.plan.current().unwrap();
            assert_eq!(c.effective(job), ("sample", "persistent"));
            assert!(!job.persistent);
            assert_eq!(c.observed(c.chat(job).unwrap()), ("sample", "high"));
            assert!(c.remote(Stale, false).unwrap().text.contains(stale));
            for p in [
                main,
                list,
                selected,
                levels,
                done,
                c.help(),
                c.error_panel(Error::Busy),
            ] {
                let public = format!(
                    "{} {:?}",
                    p.text,
                    p.keys.iter().flatten().map(|x| &x.0).collect::<Vec<_>>()
                );
                for secret in [
                    "PRIVATE_DEMO",
                    "UI review",
                    "secondary",
                    "Sample workspace",
                    "third",
                ] {
                    assert!(!public.contains(secret));
                }
            }
        }
    }
    #[test]
    fn confirm_and_cancel_never_start_a_turn_on_their_own() {
        let mut c = linked();
        c.remote(Chat(1), false).unwrap();
        let panel = c.remote(Menu, false).unwrap();
        let q = c
            .remote(click(&panel, &Confirm(Box::new(Resume))), false)
            .unwrap();
        c.remote(click(&q, &Menu), false).unwrap();
        assert_eq!(c.phase, Phase::Ready);
        c.remote(click(&q, &Resume), false).unwrap();
        assert_eq!(c.phase, Phase::Completed);
        c.remote(Chat(2), false).unwrap();
        assert!(matches!(c.remote(Resume, false), Err(Error::Active)));
        assert!(matches!(
            c.remote(Run(2, 1, "high".into()), false),
            Err(Error::Active)
        ));
        assert!(c.plan.current().unwrap().effort.is_empty());
    }
    #[test]
    fn future_levels_come_from_the_catalog_and_keep_exact_spelling() {
        let mut c = linked();
        assert!(c.remote(Effort("unlimited".into()), false).is_err());
        c.remote(Effort("7".into()), false).unwrap();
        c.remote(Persistent(true), false).unwrap();
        c.catalog.models[0]
            .efforts
            .extend(["unlimited".into(), "future-A".into()]);
        let choices = c.remote(Efforts, false).unwrap();
        let last = c.remote(click(&choices, &Page(LEVELS, 1)), false).unwrap();
        c.remote(click(&last, &Effort("future-A".into())), false)
            .unwrap();
        assert_eq!(c.plan.current().unwrap().effort, "future-A");
        c.remote(click(&choices, &Effort("unlimited".into())), false)
            .unwrap();
        assert_eq!(c.plan.current().unwrap().effort, "unlimited");
        assert!(c.plan.current().unwrap().persistent);
        c.remote(Model(String::new()), false).unwrap();
        assert_eq!(c.effective(c.plan.current().unwrap()), ("sample", "high"));
        c.catalog.models.clear();
        assert!(c.remote(Effort("7".into()), false).is_err());
    }
    #[test]
    fn owned_turn_snapshot_does_not_follow_next_effort_or_stale_catalog() {
        let mut c = linked();
        c.running = Some(Project {
            thread: "secondary".into(),
            model: "sample".into(),
            effort: "ultra".into(),
            ..Default::default()
        });
        c.phase = Phase::Running;
        c.remote(Effort("max".into()), false).unwrap();
        let job = c.plan.current().unwrap();
        assert_eq!(c.observed(c.chat(job).unwrap()).1, "ultra");
        assert_eq!(c.effective(job).1, "max");
        c.demo = false;
        c.last_sync = 0;
        assert_eq!(c.activity(&c.catalog.chats[1]), Activity::Running);
        c.running = None;
        assert_eq!(c.activity(&c.catalog.chats[1]), Activity::Unknown);
    }
}
