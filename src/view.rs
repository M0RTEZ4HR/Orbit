//! Geometry and interactions share the same layout pass, including the mirrored Persian and Arabic views.
use crate::{
    engine::{Notice, demo_cards},
    model::*,
    paint::{Face::*, *},
    strings::status,
};
mod controls;
mod pages;
mod picker;
use crate::automation::{Control, Field, List, Op};
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Rotation,
    Project,
    Telegram,
}
impl Field {
    pub fn tab(self) -> Tab {
        if self == Field::Prompt {
            Tab::Project
        } else {
            Tab::Telegram
        }
    }
}
pub const WIDTH: i32 = 468;
pub const HEIGHT: i32 = 724;
pub const FOOT: i32 = 68;
const ROW: i32 = 96;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Home,
    Add,
    Detail(u64),
    Switch(u64),
    Remove(u64),
    Settings,
    Note(u64),
    Control(Tab),
    Choices(List),
    Input(Field),
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Hide,
    Quit,
    Back,
    Refresh,
    Settings,
    Add,
    Provider(Provider),
    Login,
    Current,
    Import,
    Detail(u64),
    Switch(u64),
    Remove(u64),
    Confirm,
    Cancel,
    Edit(u64),
    SaveNote,
    Up(u64),
    Down(u64),
    Language(Locale),
    Theme(u8),
    Poll,
    Mask,
    Threshold,
    Tray,
    Startup,
    Floating,
    NextGroup,
    TryDemo,
    Controls(Tab),
    Choose(List),
    ActiveFilter(bool),
    Input(Field),
    Operate(Op),
}
#[derive(Clone, Copy, PartialEq)]
pub struct Hit {
    pub action: Action,
    pub rect: Rect,
}
pub struct State {
    pub active_filter: bool,
    pub control: Control,
    pub cards: Vec<Card>,
    pub prefs: Prefs,
    pub page: Page,
    pub provider: Provider,
    pub status: Notice,
    pub busy: bool,
    pub demo: bool,
    pub start: bool,
    pub floating: bool,
    pub spin: u16,
    pub over: Option<Action>,
    pub pressed: Option<Action>,
    pub focus: Option<Action>,
    pub group: usize,
    pub scroll: i32,
    pub scroll_max: i32,
    pub hits: Vec<Hit>,
}
impl State {
    pub fn indicator(&self, at: i64) -> Option<(u64, u8)> {
        let c = self
            .cards
            .iter()
            .find(|c| c.active && c.provider == self.provider)?;
        let [a, b] = c.windows(0);
        let w = if self.prefs.short { a.or(b) } else { b.or(a) }?;
        if w.reset.is_some_and(|t| t <= at) || c.issue.is_some() {
            return None;
        }
        Some((c.id, w.left))
    }
    pub fn refreshing(&self) -> bool {
        self.busy && matches!(self.status, Notice::Progress(..) | Notice::Refreshing)
    }
    pub fn new(demo: bool) -> Self {
        Self {
            active_filter: false,
            control: Control::new(demo),
            cards: if demo { demo_cards(now()) } else { vec![] },
            prefs: Prefs::default(),
            page: Page::Home,
            provider: Provider::Codex,
            status: if demo { Notice::Demo } else { Notice::Ready },
            busy: false,
            demo,
            start: false,
            floating: true,
            spin: 0,
            over: None,
            pressed: None,
            focus: None,
            group: 0,
            scroll: 0,
            scroll_max: 0,
            hits: vec![],
        }
    }
    pub fn go(&mut self, page: Page) {
        self.page = page;
        self.focus = None;
        self.over = None;
        self.pressed = None;
        self.scroll = 0;
        self.group = 0;
        self.hits.clear();
    }
    pub fn at(&self, x: i32, y: i32) -> Option<Action> {
        self.hits
            .iter()
            .rev()
            .find(|h| h.rect.hit(x, y))
            .map(|h| h.action)
    }
    pub fn get(&self, id: u64) -> Option<&Card> {
        self.cards.iter().find(|c| c.id == id)
    }
    pub fn t<'a>(&self, en: &'a str, fa: &'a str, ar: &'a str) -> &'a str {
        self.prefs.locale.pick(en, fa, ar)
    }
    pub fn render(&mut self, c: &Canvas, height: i32) {
        let mut ui = Ui {
            s: self,
            at: now(),
            c,
            p: Palette::choose(self.prefs.theme),
            h: height,
            hits: vec![],
            max: 0,
            clip: None,
        };
        ui.draw();
        let (max, hits) = (ui.max, ui.hits);
        self.scroll_max = max;
        self.hits = hits;
        self.scroll = self.scroll.clamp(0, self.scroll_max);
    }
}

#[derive(Clone, Copy)]
enum Icon {
    Back,
    Plus,
    Close,
    Cog,
    Refresh,
    Next,
    Arrow,
    Up,
    Down,
    Edit,
    More,
    Drive,
    Globe,
    Import,
}

struct Ui<'a> {
    at: i64,
    s: &'a State,
    c: &'a Canvas,
    p: Palette,
    h: i32,
    hits: Vec<Hit>,
    max: i32,
    clip: Option<Rect>,
}
impl Ui<'_> {
    fn t<'a>(&self, en: &'a str, fa: &'a str, ar: &'a str) -> &'a str {
        self.s.t(en, fa, ar)
    }
    fn rtl(&self) -> bool {
        self.s.prefs.locale.rtl()
    }
    fn r(&self, rect: Rect) -> Rect {
        if self.rtl() { rect.mirror(WIDTH) } else { rect }
    }
    fn label(&self, rect: Rect, text: &str, face: Face, px: i32, ink: Ink) {
        self.c.text(
            self.r(rect),
            text,
            face,
            px,
            ink,
            if self.rtl() { END } else { START },
        );
    }
    fn center(&self, rect: Rect, text: &str, face: Face, px: i32, ink: Ink) {
        self.c.text(self.r(rect), text, face, px, ink, MID);
    }
    fn hit(&mut self, rect: Rect, a: Action) -> bool {
        if self.s.busy
            && !matches!(
                a,
                Action::Hide
                    | Action::Cancel
                    | Action::Back
                    | Action::Detail(_)
                    | Action::Controls(_)
                    | Action::Operate(Op::Stop)
                    | Action::NextGroup
                    | Action::Provider(_)
            )
        {
            return false;
        }
        let mut r = self.r(rect);
        if let Some(clip) = self.clip {
            let b = (r.1 + r.3).min(clip.1 + clip.3);
            r.1 = r.1.max(clip.1);
            r.3 = b - r.1;
            if r.3 < 8 {
                return false;
            }
        }
        self.hits.push(Hit { rect: r, action: a });
        self.s.over == Some(a) || self.s.focus == Some(a)
    }
    fn icon(&self, rect: Rect, i: Icon, col: Ink) {
        let rect = self.r(rect);
        let (x, y) = (rect.cx(), rect.cy());
        let d = if self.rtl() { -1 } else { 1 };
        let line = |a, b, e, f| self.c.line(x + a, y + b, x + e, y + f, 1.8, col);
        let circle = |r| self.c.arc(x, y, r, 0., 360., 1.8, col);
        match i {
            Icon::Close => {
                line(-6, -6, 6, 6);
                line(-6, 6, 6, -6)
            }
            Icon::Plus => {
                line(-6, 0, 6, 0);
                line(0, -6, 0, 6)
            }
            Icon::Next | Icon::Back => {
                let m = if matches!(i, Icon::Back) { -d } else { d };
                line(-3 * m, -6, 3 * m, 0);
                line(3 * m, 0, -3 * m, 6)
            }
            Icon::More => {
                for a in [-6, 0, 6] {
                    self.c.dot(x + a, y, 2, col)
                }
            }
            Icon::Arrow => {
                line(-8 * d, 0, 7 * d, 0);
                line(2 * d, -5, 7 * d, 0);
                line(2 * d, 5, 7 * d, 0)
            }
            Icon::Up | Icon::Down => {
                let m = if matches!(i, Icon::Up) { -1 } else { 1 };
                line(-6, -3 * m, 0, 3 * m);
                line(0, 3 * m, 6, -3 * m)
            }
            Icon::Cog => {
                circle(3);
                circle(8);
                for (a, b) in [
                    (0, 9),
                    (6, 6),
                    (9, 0),
                    (6, -6),
                    (0, -9),
                    (-6, -6),
                    (-9, 0),
                    (-6, 6),
                ] {
                    self.c.dot(x + a, y + b, 2, col)
                }
            }
            Icon::Refresh => {
                if self.s.refreshing() {
                    for angle in [0., 180.] {
                        self.c
                            .arc(x, y, 9, self.s.spin as f32 + angle, 115., 2.4, self.p.mint);
                    }
                } else {
                    self.c.arc(x, y, 9, -155., 121., 2., col);
                    self.c.arc(x, y, 9, 25., 121., 2., col);
                    line(8, -10, 8, -5);
                    line(8, -5, 3, -5);
                    line(-8, 10, -8, 5);
                    line(-8, 5, -3, 5)
                }
            }
            Icon::Edit => {
                line(-7, 7, -5, 2);
                line(-5, 2, 4, -7);
                line(4, -7, 7, -4);
                line(7, -4, -2, 5);
                line(-2, 5, -7, 7)
            }
            Icon::Drive => {
                self.c.outline(Rect(x - 9, y - 7, 18, 13), 3, 1.7, col);
                line(-4, 9, 4, 9);
                line(0, 6, 0, 9)
            }
            Icon::Globe => {
                circle(9);
                line(-9, 0, 9, 0);
                self.c.outline(Rect(x - 4, y - 9, 8, 18), 4, 1.4, col)
            }
            Icon::Import => {
                line(0, -9, 0, 3);
                line(-5, -2, 0, 3);
                line(5, -2, 0, 3);
                line(-8, 4, -8, 8);
                line(-8, 8, 8, 8);
                line(8, 8, 8, 4)
            }
        }
    }
    fn small(&mut self, r: Rect, i: Icon, a: Action) {
        let hover = self.hit(r, a);
        if hover {
            self.c.rect(self.r(r.inset(3)), 9, self.p.raised)
        }
        self.icon(r, i, if hover { self.p.ink } else { self.p.sub })
    }
    fn button(&mut self, r: Rect, label: &str, a: Action, primary: bool) {
        let hover = self.hit(r, a);
        let warn = matches!(a, Action::Remove(_))
            || (a == Action::Confirm && matches!(self.s.page, Page::Remove(_)));
        let fill = if primary {
            if warn { self.p.red } else { self.p.mint }
        } else {
            self.p.raised
        };
        let fg = if primary {
            self.p.on_mint
        } else if warn {
            self.p.red
        } else {
            self.p.ink
        };
        let pos = self.r(if self.s.pressed == Some(a) {
            r.inset(1)
        } else {
            r
        });
        self.c.rect(pos, 12, fill);
        if hover {
            self.c
                .outline(pos, 12, 1.4, if primary { self.p.ink } else { self.p.mint })
        }
        self.center(r, label, Strong, 15, fg);
        if self.s.busy && a != Action::Cancel {
            self.c.rect(pos, 12, (self.p.base & 0xffffff) | 0x88000000)
        }
    }
    fn draw(&mut self) {
        self.c.clear(self.p.base);
        self.header();
        let page = self.s.page;
        match page {
            Page::Control(tab) => self.controls(tab),
            Page::Choices(list) => self.choices(list),
            Page::Input(field) => self.control_input(field),
            Page::Home => self.home(),
            Page::Add => self.add(),
            Page::Settings => self.settings(),
            Page::Detail(id) | Page::Note(id) | Page::Switch(id) | Page::Remove(id) => {
                if let Some(card) = self.s.get(id) {
                    if let Page::Detail(_) = page {
                        self.detail(card)
                    } else if let Page::Note(_) = page {
                        self.note(card)
                    } else {
                        self.confirm(card, matches!(page, Page::Remove(_)))
                    }
                }
            }
        }
        self.footer();
        if let Some(f) = self.s.focus
            && let Some(h) = self.hits.iter().find(|h| h.action == f)
        {
            self.c.outline(h.rect.inset(1), 10, 1.6, self.p.mint);
        }
    }
    fn header(&mut self) {
        if self.s.page == Page::Home {
            let mark = self.r(Rect(18, 12, 40, 40));
            logo(self.c, mark.cx(), mark.cy(), self.p);
            self.label(Rect(62, 7, 104, 45), "Orbit", Strong, 25, self.p.ink);
            if self.s.demo {
                self.center(
                    Rect(134, 17, 72, 30),
                    self.t("DEMO", "نمایش", "تجريبي"),
                    Strong,
                    13,
                    self.p.warm,
                );
            }
            if self.s.cards.iter().any(|c| c.provider == self.s.provider) {
                self.small(Rect(318, 10, 44, 44), Icon::Refresh, Action::Refresh);
            }
            let auto = self.s.control.plan.enabled();
            self.button(
                Rect(211, 14, 102, 35),
                self.t("Automation", "خودکار", "الأتمتة"),
                Action::Controls(Tab::Rotation),
                auto,
            );
            self.small(Rect(364, 12, 40, 40), Icon::Cog, Action::Settings);
        } else {
            self.small(Rect(12, 12, 40, 40), Icon::Back, Action::Back);
            let title = match self.s.page {
                Page::Control(_) => self.t("Automation", "کنترل خودکار", "الأتمتة"),
                Page::Input(f) => self.field_name(f),
                Page::Choices(l) => self.list_name(l),
                Page::Settings => self.t("Settings", "تنظیمات", "الإعدادات"),
                Page::Detail(_) => self.t("Account details", "جزئیات حساب", "تفاصيل الحساب"),
                Page::Add => self.t("Add account", "افزودن حساب", "إضافة حساب"),
                Page::Switch(_) => self.t("Switch account", "تعویض حساب", "تبديل الحساب"),
                Page::Remove(_) => self.t("Remove account", "حذف حساب", "إزالة الحساب"),
                Page::Note(_) => self.t("Edit label", "ویرایش نام نمایشی", "تعديل الاسم"),
                _ => "Orbit",
            };
            self.label(Rect(60, 8, 300, 46), title, Strong, 21, self.p.ink);
            if matches!(self.s.page, Page::Detail(_)) {
                self.small(Rect(362, 10, 44, 44), Icon::Refresh, Action::Refresh);
            }
        }
        self.small(Rect(408, 12, 40, 40), Icon::Close, Action::Hide);
    }
    fn footer(&mut self) {
        let y = self.h - FOOT;
        self.c.line(20, y, WIDTH - 20, y, 1., self.p.line);
        let s = self.s;
        let label = if s.status == Notice::Ready && !s.cards.is_empty() {
            let time = s
                .cards
                .iter()
                .filter(|c| {
                    c.provider == s.provider && !matches!(s.page, Page::Detail(id) if id != c.id)
                })
                .map(|c| c.usage.checked)
                .max()
                .unwrap_or_default();
            if time > 0 {
                format!(
                    "{}  {}",
                    self.t("Updated", "به‌روز شده", "آخر تحديث"),
                    local(time).get(12..).unwrap_or("—")
                )
            } else {
                self.t(
                    "Waiting for usage",
                    "در انتظار دریافت سهمیه",
                    "بانتظار بيانات الاستخدام",
                )
                .into()
            }
        } else {
            status(s.status, s.prefs.locale)
        };
        let issue = matches!(s.status,Notice::Failed(e) if e!=Error::Cancelled);
        let color = if issue {
            self.p.warm
        } else if s.busy {
            self.p.violet
        } else {
            self.p.mint
        };
        let x = self.r(Rect(24, y + 30, 8, 8));
        self.c.dot(x.cx(), x.cy(), 4, color);
        let home = s.page == Page::Home;
        let second = s.page == Page::Settings || s.busy;
        let w = if s.busy {
            305
        } else if home {
            245
        } else if second {
            264
        } else {
            400
        };
        self.label(
            Rect(38, y + 10, w, 48),
            &label,
            Body,
            if issue { 13 } else { 14 },
            if issue { color } else { self.p.sub },
        );
        if s.busy && s.status == Notice::Opening {
            self.center(
                Rect(350, y + 14, 98, 40),
                self.t("Verifying", "بررسی", "جارٍ التحقق"),
                Strong,
                13,
                self.p.mint,
            );
        } else if s.busy {
            self.button(
                Rect(350, y + 14, 98, 40),
                self.t("Cancel", "لغو", "إلغاء"),
                Action::Cancel,
                false,
            );
        } else if home {
            let r = Rect(292, y + 12, 156, 44);
            self.button(
                r,
                self.t("Add account", "افزودن حساب", "إضافة حساب"),
                Action::Add,
                true,
            );
            self.icon(Rect(300, y + 14, 28, 40), Icon::Plus, self.p.on_mint);
        } else if s.page == Page::Settings {
            self.button(
                Rect(310, y + 12, 138, 44),
                self.t("Quit Orbit", "خروج از اوربیت", "إغلاق Orbit"),
                Action::Quit,
                false,
            );
        }
    }
    fn provider_tabs(&mut self, y: i32) {
        self.c.rect(Rect(20, y, 428, 44), 13, self.p.surface);
        for (i, p) in [Provider::Codex, Provider::Antigravity]
            .into_iter()
            .enumerate()
        {
            let rect = Rect(23 + i as i32 * 211, y + 3, 211, 38);
            let selected = self.s.provider == p;
            let hover = self.hit(rect, Action::Provider(p));
            if selected || hover {
                self.c.rect(
                    self.r(rect),
                    10,
                    if selected {
                        self.p.raised
                    } else {
                        self.p.track
                    },
                );
            }
            let n = self.s.cards.iter().filter(|c| c.provider == p).count();
            let provider = if p == Provider::Codex {
                "Codex (ChatGPT)"
            } else {
                p.name()
            };
            let label = if n > 0 {
                format!("{provider}   {n}")
            } else {
                provider.into()
            };
            self.center(
                rect,
                &label,
                Strong,
                15,
                if selected { self.p.mint } else { self.p.sub },
            );
        }
    }
    fn home(&mut self) {
        self.provider_tabs(64);
        let mut rows: Vec<_> = self
            .s
            .cards
            .iter()
            .filter(|c| c.provider == self.s.provider)
            .collect();
        let y = 120;
        if rows.is_empty() {
            self.empty(y);
            return;
        }
        let active = rows.iter().position(|c| c.active).map(|i| rows.remove(i));
        let top = if let Some(card) = active {
            self.hero(card, y, true);
            y + 198
        } else {
            let r = Rect(20, y, 428, 48);
            let hot = self.hit(r, Action::Current);
            self.c
                .rect(r, 12, if hot { self.p.raised } else { self.p.surface });
            self.label(
                Rect(34, y, 370, 48),
                self.t(
                    "Save the current sign-in",
                    "حساب فعلی را ذخیره کنید",
                    "احفظ الحساب الحالي",
                ),
                Strong,
                15,
                self.p.mint,
            );
            self.icon(Rect(400, y + 4, 40, 40), Icon::Plus, self.p.mint);
            y + 52
        };
        self.label(
            Rect(22, top, 246, 42),
            if active.is_some() {
                self.t("Other accounts", "حساب‌های دیگر", "حسابات أخرى")
            } else {
                self.t("Saved accounts", "حساب‌های ذخیره‌شده", "الحسابات المحفوظة")
            },
            Strong,
            16,
            self.p.ink,
        );
        self.center(
            Rect(262, top, 84, 42),
            self.t("5 hours", "۵ ساعته", "٥ ساعات"),
            Strong,
            13,
            self.p.mint,
        );
        self.center(
            Rect(350, top, 86, 42),
            self.t("7 days", "هفتگی", "٧ أيام"),
            Strong,
            13,
            self.p.violet,
        );
        if rows.is_empty() {
            self.center(
                Rect(20, top + 48, 428, 48),
                self.t(
                    "Add a second account to switch here.",
                    "برای جابه‌جایی یک حساب دیگر اضافه کنید.",
                    "أضف حسابًا آخر للتبديل بين الحسابات.",
                ),
                Body,
                14,
                self.p.dim,
            );
            return;
        }
        let clip = Rect(0, top + 44, WIDTH, self.h - FOOT - top - 50);
        self.start_list(clip, rows.len() as i32 * ROW - 6);
        for (i, card) in rows.iter().enumerate() {
            let ry = clip.1 + i as i32 * ROW - self.s.scroll.min(self.max);
            if ry + ROW > clip.1 && ry < clip.1 + clip.3 {
                self.row(card, ry)
            }
        }
        self.end_list(clip);
    }
    fn start_list(&mut self, r: Rect, total: i32) {
        self.clip = Some(r);
        self.c.clip(r);
        self.max = (total - r.3).max(0);
    }
    fn end_list(&mut self, r: Rect) {
        self.c.unclip();
        self.clip = None;
        if self.max > 0 {
            let thumb = (r.3 * r.3 / (self.max + r.3)).max(22);
            let y = r.1 + self.s.scroll.min(self.max) * (r.3 - thumb) / self.max;
            self.c
                .rect(self.r(Rect(WIDTH - 10, y, 3, thumb)), 2, self.p.track);
        }
    }
    fn avatar(&self, rect: Rect, card: &Card) {
        let r = self.r(rect);
        let x = r.cx();
        let y = r.cy();
        let first = card
            .title()
            .split([' ', '.', '@', '-', '_'])
            .filter_map(|s| s.chars().next())
            .take(2)
            .collect::<String>()
            .to_uppercase();
        let masked = self.s.prefs.mask;
        let fg = if card.active {
            self.p.mint
        } else {
            self.p.violet
        };
        let bg = if card.active {
            self.p.accent_bg
        } else {
            self.p.raised
        };
        self.c.dot(x, y, r.2 / 2, bg);
        self.center(
            rect,
            if masked { "• •" } else { &first },
            Strong,
            if r.2 >= 44 { 16 } else { 14 },
            fg,
        );
    }
    fn name(&self, card: &Card) -> String {
        if self.s.prefs.mask {
            format!("{} {:02}", self.t("Profile", "حساب", "حساب"), card.id)
        } else if card.title() == card.identity.email && !card.identity.email.is_empty() {
            let local = card.identity.email.split('@').next().unwrap_or_default();
            local
                .split(['.', '_', '-'])
                .filter(|part| !part.is_empty())
                .map(|part| {
                    let mut chars = part.chars();
                    let head = chars.next().unwrap_or_default().to_uppercase();
                    format!("{head}{}", chars.as_str())
                })
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            card.title().into()
        }
    }
    fn address(&self, card: &Card) -> String {
        if self.s.prefs.mask {
            "••••@••••".into()
        } else if card.identity.email.is_empty() {
            card.identity.workspace.clone()
        } else {
            card.identity.email.clone()
        }
    }
    fn color(&self, w: Option<Window>, i: usize) -> Ink {
        if let Some(w) = w {
            if w.reset.is_some_and(|t| t <= self.at) {
                return self.p.dim;
            }
            if w.left == 0 {
                return self.p.red;
            }
            if w.left <= self.s.prefs.low {
                return self.p.warm;
            }
            if i == 0 { self.p.mint } else { self.p.violet }
        } else {
            self.p.dim
        }
    }
    fn ring(&self, rect: Rect, w: Option<Window>, i: usize, big: bool) {
        let w = w.filter(|q| q.reset.is_none_or(|t| t > self.at));
        let r = self.r(rect);
        let (x, y) = (r.cx(), r.cy());
        let (rad, stroke) = if big { (34, 5.5) } else { (21, 3.5) };
        let fg = self.color(w, i);
        self.c.arc(x, y, rad, -90., 360., stroke, self.p.track);
        if let Some(w) = w
            && w.left > 0
        {
            self.c
                .arc(x, y, rad, -90., 3.6 * f32::from(w.left), stroke, fg);
        }
        let text = w
            .map(|x| format!("{}%", x.left))
            .unwrap_or_else(|| "—".into());
        self.center(
            rect,
            &text,
            Strong,
            if big { 19 } else { 12 },
            if w.is_none() { self.p.dim } else { self.p.ink },
        );
    }
    fn clock(&self, w: Option<Window>) -> String {
        match w.and_then(|w| w.reset) {
            None => "—".into(),
            Some(t) if t <= self.at => self.t("Due", "سررسید", "حان الموعد").into(),
            Some(t) => countdown(t, self.at, self.s.prefs.locale),
        }
    }
    fn hero(&mut self, card: &Card, y: i32, clickable: bool) {
        let rect = Rect(20, y, 428, 196);
        let hover = clickable && self.hit(rect, Action::Detail(card.id));
        self.c.rect(rect, 20, self.p.surface);
        self.c
            .outline(rect, 20, 1., if hover { self.p.mint } else { self.p.line });
        self.avatar(Rect(36, y + 14, 46, 46), card);
        self.label(
            Rect(92, y + 9, 213, 27),
            &self.name(card),
            Strong,
            18,
            self.p.ink,
        );
        self.label(
            Rect(92, y + 34, 222, 24),
            &self.address(card),
            Body,
            13,
            self.p.sub,
        );
        let plan = card.plan().to_uppercase();
        self.center(Rect(296, y + 14, 69, 23), &plan, Strong, 12, self.p.violet);
        if card.active {
            self.c
                .rect(self.r(Rect(364, y + 13, 68, 26)), 13, self.p.accent_bg);
            self.center(
                Rect(364, y + 13, 68, 26),
                self.t("Active", "فعال", "نشط"),
                Strong,
                13,
                self.p.mint,
            );
        }
        if clickable {
            self.icon(Rect(390, y + 36, 44, 30), Icon::More, self.p.dim);
        }
        self.c.line(38, y + 72, 430, y + 72, 1., self.p.line);
        let group = if clickable { 0 } else { self.s.group };
        for (i, w) in card.windows(group).into_iter().enumerate() {
            let x = 34 + (i as i32) * 207;
            self.ring(Rect(x, y + 88, 78, 78), w, i, true);
            let label = if i == 0 {
                self.t("5 hours", "۵ ساعته", "٥ ساعات")
            } else {
                self.t("7 days", "هفتگی", "٧ أيام")
            };
            let fg = self.color(w, i);
            self.label(Rect(x + 84, y + 89, 112, 23), label, Strong, 14, fg);
            self.label(
                Rect(x + 84, y + 113, 118, 28),
                &self.clock(w),
                if self.rtl() { Body } else { Num },
                17,
                self.p.ink,
            );
            let date = w.and_then(|a| a.reset).map(local).unwrap_or_default();
            self.label(
                Rect(x + 84, y + 141, 118, 20),
                date.get(5..17).unwrap_or("—"),
                Body,
                13,
                self.p.sub,
            );
        }
        let msg = if let Some(issue) = card.issue {
            status(Notice::Failed(issue), self.s.prefs.locale)
        } else if card.usage.allowed == Some(false) {
            self.t(
                "Usage blocked by provider",
                "استفاده از حساب محدود شده است",
                "قيّد مزوّد الخدمة استخدام هذا الحساب",
            )
            .into()
        } else if card.usage.checked == 0 {
            self.t(
                "Refresh to check usage",
                "برای دریافت سهمیه، تازه‌سازی کنید",
                "حدّث البيانات لعرض الاستخدام",
            )
            .into()
        } else if let Some(group) = card.usage.groups.get(group).filter(|g| !g.name.is_empty()) {
            group.name.clone()
        } else {
            self.t(
                "Remaining quota  ·  Time to reset",
                "سهمیهٔ باقی‌مانده  •  زمان تا بازنشانی",
                "الحصة المتبقية  ·  الوقت حتى التجديد",
            )
            .into()
        };
        self.center(
            Rect(32, y + 166, 404, 23),
            &msg,
            Body,
            13,
            if card.issue.is_some() || card.usage.allowed == Some(false) {
                self.p.warm
            } else {
                self.p.dim
            },
        );
    }
    fn row(&mut self, card: &Card, y: i32) {
        let r = Rect(20, y + 1, 428, 88);
        let hover = self.hit(r, Action::Detail(card.id));
        self.c
            .rect(r, 16, if hover { self.p.raised } else { self.p.surface });
        self.avatar(Rect(32, y + 12, 38, 38), card);
        self.label(
            Rect(78, y + 7, 180, 24),
            &self.name(card),
            Strong,
            16,
            self.p.ink,
        );
        self.label(
            Rect(78, y + 30, 180, 21),
            &self.address(card),
            Body,
            13,
            self.p.sub,
        );
        let btn = Rect(32, y + 48, 138, 40);
        let hot = self.hit(btn, Action::Switch(card.id));
        self.c.rect(
            self.r(Rect(32, y + 53, 130, 30)),
            9,
            if hot { self.p.mint } else { self.p.accent_bg },
        );
        let fg = if hot { self.p.on_mint } else { self.p.mint };
        self.center(
            Rect(34, y + 53, 94, 30),
            self.t("Switch", "تعویض", "تبديل"),
            Strong,
            14,
            fg,
        );
        self.icon(Rect(122, y + 54, 32, 28), Icon::Arrow, fg);
        let label = if card.issue.is_some() && card.usage.checked == 0 {
            self.t("Offline", "آفلاین", "غير متصل").to_string()
        } else if card.issue.is_some() {
            self.t("Stale", "قدیمی", "بيانات قديمة").to_string()
        } else {
            card.plan().to_uppercase()
        };
        self.center(
            Rect(164, y + 51, 94, 32),
            &label,
            Strong,
            12,
            if card.issue.is_some() {
                self.p.warm
            } else {
                self.p.dim
            },
        );
        for (i, w) in card.windows(0).into_iter().enumerate() {
            let x = 260 + i as i32 * 89;
            self.ring(Rect(x, y + 6, 88, 52), w, i, false);
            self.center(
                Rect(x - 2, y + 56, 92, 23),
                &self.clock(w),
                if self.rtl() { Body } else { Num },
                13,
                self.p.sub,
            );
        }
    }
    fn empty(&mut self, y: i32) {
        let top = y + ((self.h - y - FOOT - 326) / 2).max(0);
        let x = WIDTH / 2;
        for (rad, angle, col) in [(51, -65., self.p.mint), (37, 74., self.p.violet)] {
            self.c.arc(x, top + 62, rad, 0., 360., 4., self.p.track);
            self.c.arc(x, top + 62, rad, angle, 268., 4., col);
        }
        self.c.dot(x + 22, top + 16, 6, self.p.mint);
        self.icon(Rect(x - 20, top + 42, 40, 40), Icon::Plus, self.p.ink);
        self.center(
            Rect(16, top + 128, 436, 34),
            self.t("Your first account", "اولین حساب شما", "حسابك الأول"),
            Strong,
            22,
            self.p.ink,
        );
        self.center(
            Rect(20, top + 166, 428, 24),
            self.t(
                "See your quota and the exact time it resets.",
                "سهمیه و زمان دقیق بازنشانی را اینجا ببینید.",
                "تابع حصتك المتبقية وموعد تجديدها بدقة.",
            ),
            Body,
            15,
            self.p.sub,
        );
        self.button(
            Rect(64, top + 212, 340, 46),
            self.t(
                "Save current sign-in",
                "ذخیرهٔ حساب فعلی",
                "حفظ الحساب الحالي",
            ),
            Action::Current,
            false,
        );
        self.button(
            Rect(64, top + 268, 340, 46),
            self.t(
                "Sign in with browser",
                "ورود با مرورگر",
                "تسجيل الدخول عبر المتصفح",
            ),
            Action::Login,
            false,
        );
        if self.h - y - FOOT > 365 && !self.s.demo && self.s.cards.is_empty() {
            let b = Rect(92, top + 320, 284, 44);
            let hover = self.hit(b, Action::TryDemo);
            self.center(
                b,
                self.t(
                    "Explore with sample accounts",
                    "مشاهده با حساب‌های نمونه",
                    "استكشاف التطبيق بحسابات تجريبية",
                ),
                Strong,
                14,
                if hover { self.p.mint } else { self.p.dim },
            );
        }
    }
}
