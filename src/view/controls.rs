use super::*;
use crate::{automation::effort_label, rotation::Mode};

fn display(s: &str) -> &str {
    if s.is_empty() { "—" } else { s }
}
impl Ui<'_> {
    pub(super) fn field_name(&self, f: Field) -> &'static str {
        match f {
            Field::Owner => self.t(
                "Telegram user ID",
                "شناسهٔ عددی تلگرام",
                "معرّف مستخدم تيليجرام",
            ),
            Field::Token => self.t("Bot token", "توکن ربات", "رمز وصول البوت"),
            Field::Prompt => self.t("Continuation message", "متن ادامهٔ کار", "رسالة المتابعة"),
        }
    }
    pub(super) fn list_name(&self, l: List) -> &'static str {
        match l {
            List::Threads => self.t("Choose a chat", "انتخاب گفتگو", "اختيار محادثة"),
            List::Models => self.t("Model", "مدل", "النموذج"),
            List::Efforts => self.t("Reasoning effort", "سطح استدلال", "مستوى الاستدلال"),
        }
    }
    fn option(&mut self, y: i32, title: &str, detail: &str, action: Action, selected: bool) {
        let r = Rect(20, y, 428, 65);
        let hot = self.hit(r, action);
        self.c.rect(
            r,
            14,
            if selected {
                self.p.accent_bg
            } else if hot {
                self.p.raised
            } else {
                self.p.surface
            },
        );
        let fg = if selected { self.p.mint } else { self.p.ink };
        self.label(Rect(37, y + 5, 349, 28), title, Strong, 16, fg);
        let toggle = matches!(action, Action::Operate(Op::Bot | Op::Persistent));
        self.label(
            Rect(37, y + 31, if toggle { 337 } else { 356 }, 27),
            detail,
            Body,
            13,
            self.p.sub,
        );
        if toggle {
            let track = self.r(Rect(382, y + 20, 46, 24));
            self.c
                .rect(track, 12, if selected { self.p.mint } else { self.p.track });
            self.c.dot(
                track.cx() + if selected != self.rtl() { 11 } else { -11 },
                track.cy(),
                9,
                if selected { self.p.on_mint } else { self.p.dim },
            );
        } else if selected {
            let a = self.r(Rect(404, y + 25, 14, 14));
            self.c.dot(a.cx(), a.cy(), 7, self.p.mint);
            self.c.dot(a.cx(), a.cy(), 3, self.p.on_mint);
        } else {
            self.icon(Rect(397, y + 12, 36, 40), Icon::Next, self.p.dim)
        }
    }
    fn hint(&self, y: i32, text: &str) {
        self.label(Rect(25, y, 421, 27), text, Body, 14, self.p.sub)
    }
    pub(super) fn controls(&mut self, tab: Tab) {
        self.c.rect(Rect(20, 65, 428, 46), 13, self.p.surface);
        for (i, (t, name)) in [
            (Tab::Rotation, self.t("Switching", "جابه‌جایی", "التبديل")),
            (Tab::Project, self.t("Chats", "گفتگوها", "المحادثات")),
            (Tab::Telegram, self.t("Telegram", "تلگرام", "تيليجرام")),
        ]
        .into_iter()
        .enumerate()
        {
            let r = Rect(24 + i as i32 * 140, 69, 140, 38);
            let hot = self.hit(r, Action::Controls(t));
            if hot || tab == t {
                self.c.rect(
                    self.r(r),
                    10,
                    if tab == t {
                        self.p.raised
                    } else {
                        self.p.track
                    },
                )
            }
            self.center(
                r,
                name,
                Strong,
                15,
                if tab == t { self.p.mint } else { self.p.sub },
            );
        }
        match tab {
            Tab::Rotation => {
                self.hint(
                    122,
                    self.t(
                        "When a Codex quota reaches zero",
                        "وقتی یکی از سهمیه‌های کدکس تمام می‌شود",
                        "عند نفاد إحدى حصص Codex",
                    ),
                );
                for (i, (m, title, detail)) in [
                    (
                        Mode::Off,
                        self.t("Manual", "دستی", "يدوي"),
                        self.t(
                            "Switch accounts only after I confirm.",
                            "فقط با تأیید من حساب را عوض کن.",
                            "التبديل بعد موافقتي فقط.",
                        ),
                    ),
                    (
                        Mode::Best,
                        self.t(
                            "Most quota left",
                            "بیشترین سهمیهٔ باقی‌مانده",
                            "أكبر حصة متبقية",
                        ),
                        self.t(
                            "Compare the lowest remaining limit on each account.",
                            "کمترین درصد باقی‌ماندهٔ هر حساب را مقایسه کن.",
                            "اختر أعلى نسبة من بين أدنى نسب الحصص المتبقية.",
                        ),
                    ),
                    (
                        Mode::Loop,
                        self.t("Round robin", "حلقه‌ای", "بالتناوب"),
                        self.t(
                            "Follow the list and wrap back to the start.",
                            "به‌ترتیب فهرست پیش برو و از ابتدا تکرار کن.",
                            "اتبع ترتيب القائمة ثم عُد إلى البداية.",
                        ),
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    self.option(
                        158 + i as i32 * 74,
                        title,
                        detail,
                        Action::Operate(Op::Mode(m)),
                        self.s.control.plan.mode == m,
                    );
                }
                self.hint(
                    390,
                    self.t(
                        "Automatic modes check Codex every two minutes.",
                        "بررسی خودکار سهمیهٔ کدکس هر دو دقیقه انجام می‌شود.",
                        "تُفحص الحصص كل دقيقتين في الوضع التلقائي.",
                    ),
                );
                self.hint(
                    419,
                    self.t(
                        "Switching may close and reopen Codex Desktop.",
                        "جابه‌جایی ممکن است کدکس را ببندد و دوباره باز کند.",
                        "قد يُغلق تطبيق Codex ويُعاد فتحه عند التبديل.",
                    ),
                );
                self.hint(
                    448,
                    self.t(
                        "Use accounts you’re allowed to switch between.",
                        "فقط بین حساب‌هایی جابه‌جا شوید که مجوز استفاده از آن‌ها را دارید.",
                        "فعّل هذا الخيار للحسابات المصرح لك باستخدامها فقط.",
                    ),
                );
                let p = &self.s.control.plan;
                if p.mode != Mode::Off {
                    self.button(
                        Rect(20, 508, 428, 46),
                        if p.paused {
                            self.t("Resume rotation", "ادامهٔ جابه‌جایی", "استئناف التبديل")
                        } else {
                            self.t("Pause rotation", "توقف موقت جابه‌جایی", "تعليق التبديل")
                        },
                        Action::Operate(Op::Pause),
                        false,
                    )
                }
                self.button(
                    Rect(20, 574, 428, 49),
                    self.t(
                        "Manage chats and reasoning",
                        "مدیریت گفتگوها و سطح استدلال",
                        "إدارة المحادثات ومستوى الاستدلال",
                    ),
                    Action::Controls(Tab::Project),
                    true,
                );
            }
            Tab::Project => self.project(),
            Tab::Telegram => self.telegram(),
        }
    }
    fn project(&mut self) {
        let c = &self.s.control;
        let locale = self.s.prefs.locale;
        let active = c
            .catalog
            .chats
            .iter()
            .filter(|v| c.activity(v).active())
            .count();
        let label = if c.scanning() {
            self.t("Updating…", "در حال به‌روزرسانی…", "جارٍ التحديث…")
                .to_owned()
        } else if c.scan_error.is_some() {
            self.t("Update failed", "به‌روزرسانی ناموفق", "تعذر التحديث")
                .to_owned()
        } else {
            format!(
                "{}   {active} {} {}",
                self.t("Active chats", "گفتگوهای فعال", "المحادثات النشطة"),
                self.t("of", "از", "من"),
                c.catalog.chats.len()
            )
        };
        let failed = c.scan_error.is_some();
        let head = Rect(20, 120, 262, 36);
        let hot = self.hit(head, Action::ActiveFilter(true));
        self.c.rect(
            self.r(head),
            11,
            if hot { self.p.raised } else { self.p.accent_bg },
        );
        let color = if failed { self.p.warm } else { self.p.mint };
        self.label(Rect(32, 119, 221, 39), &label, Strong, 15, color);
        self.icon(Rect(249, 119, 27, 39), Icon::Next, color);
        self.button(
            Rect(291, 120, 157, 36),
            self.t("Refresh", "تازه‌سازی", "تحديث"),
            Action::Operate(Op::Reload),
            false,
        );
        let c = &self.s.control;
        let Some(j) = c.plan.current() else {
            self.button(
                Rect(20, 172, 428, 50),
                self.t("Choose a chat", "انتخاب گفتگو", "اختيار محادثة"),
                Action::Choose(List::Threads),
                true,
            );
            self.hint(
                230,
                self.t(
                    "Your private bot can control the chats you select.",
                    "با ربات خصوصی می‌توانید گفتگوهای انتخابی را کنترل کنید.",
                    "يمكنك التحكم بالمحادثات المختارة عبر البوت الخاص بك.",
                ),
            );
            let c = &self.s.control;
            let mut recent: Vec<_> = c.catalog.chats.iter().enumerate().collect();
            recent.sort_by_key(|(_, chat)| {
                (!c.activity(chat).active(), std::cmp::Reverse(chat.updated))
            });
            let rows = recent
                .into_iter()
                .take(4)
                .map(|(i, chat)| {
                    let (m, e) = c.observed(chat);
                    let name = if self.s.prefs.mask {
                        format!("{} {}", self.t("Chat", "گفتگو", "المحادثة"), i + 1)
                    } else {
                        chat.name.clone()
                    };
                    let info = format!(
                        "{}   ·   {}   /   {}",
                        c.activity(chat).label(self.s.prefs.locale),
                        display(m),
                        display(effort_label(e, locale))
                    );
                    (i, name, info)
                })
                .collect::<Vec<_>>();
            if rows.is_empty() {
                self.hint(
                    312,
                    self.t(
                        "Recent chats appear here when Codex responds.",
                        "گفتگوهای اخیر بعد از پاسخ کدکس نمایش داده می‌شوند.",
                        "تظهر المحادثات الأخيرة بعد استجابة Codex.",
                    ),
                );
                self.hint(
                    346,
                    self.t(
                        "Select a chat to see available reasoning levels.",
                        "برای دیدن سطح‌های استدلال، یک گفتگو انتخاب کنید.",
                        "اختر محادثة لعرض مستويات الاستدلال.",
                    ),
                );
            }
            for (pos, (i, name, info)) in rows.into_iter().enumerate() {
                self.option(
                    279 + pos as i32 * 82,
                    &name,
                    &info,
                    Action::Operate(Op::Choose(List::Threads, i)),
                    false,
                );
            }
            return;
        };
        let chat = c.chat(j);
        let activity = chat.map(|v| c.activity(v)).unwrap_or_default();
        let reported = chat.map(|v| c.observed(v)).unwrap_or_default();
        let (m, e) = c.effective(j);
        let next_model = if m.is_empty() {
            self.t("Chat default", "پیش‌فرض گفتگو", "إعدادات المحادثة")
        } else {
            m
        }
        .to_owned();
        let next_level = display(effort_label(e, locale)).to_string();
        let selected_effort = e.to_string();
        let effort_labels = c
            .model()
            .map(|model| model.efforts.clone())
            .unwrap_or_default();
        let (prompt, persistent) = (!j.prompt.is_empty(), j.persistent);
        let job_title = format!(
            "#{}   {}",
            c.plan.selected + 1,
            if self.s.prefs.mask {
                "••••"
            } else {
                chat.map_or("Codex", |v| v.name.as_str())
            }
        );
        let reported = format!(
            "{}    {}   ·   {}",
            if activity.active() {
                self.t("Current", "فعلی", "الحالي")
            } else {
                self.t("Saved", "ذخیره‌شده", "المحفوظ")
            },
            display(reported.0),
            display(effort_label(reported.1, locale))
        );
        let current = Rect(20, 168, 428, 82);
        let hot = self.hit(current, Action::Choose(List::Threads));
        self.c.rect(
            current,
            16,
            if hot { self.p.raised } else { self.p.surface },
        );
        self.label(Rect(35, 174, 248, 32), &job_title, Strong, 16, self.p.ink);
        let tag = Rect(293, 178, 119, 24);
        let color = self.activity_tint(activity);
        self.c
            .rect(self.r(tag), 12, (color & 0xffffff) | 0x19000000);
        self.center(tag, activity.label(self.s.prefs.locale), Strong, 13, color);
        self.icon(Rect(413, 173, 28, 34), Icon::Next, self.p.dim);
        self.label(
            Rect(35, 207, 395, 34),
            &reported,
            Body,
            if reported.chars().count() > 46 {
                13
            } else {
                15
            },
            self.p.sub,
        );
        self.label(
            Rect(23, 251, 136, 33),
            self.t("Orbit selection", "انتخاب اوربیت", "اختيار أوربت"),
            Strong,
            14,
            self.p.ink,
        );
        let control = &self.s.control;
        self.c.text(
            self.r(Rect(159, 251, 286, 33)),
            control.live_label(locale),
            Body,
            13,
            if control.live_applied() {
                self.p.mint
            } else {
                self.p.sub
            },
            if self.rtl() { START } else { END },
        );
        for (list, x, width, val) in [
            (List::Models, 20, 232, &next_model),
            (List::Efforts, 260, 188, &next_level),
        ] {
            let rect = Rect(x, 285, width, 60);
            let hot = self.hit(rect, Action::Choose(list));
            self.c.rect(
                self.r(rect),
                13,
                if hot { self.p.raised } else { self.p.surface },
            );
            self.label(
                Rect(x + 12, 288, width - 42, 24),
                self.list_name(list),
                Body,
                13,
                self.p.sub,
            );
            let size = if val.chars().count() > 22 {
                13
            } else if val.chars().count() > 17 {
                14
            } else {
                16
            };
            self.label(
                Rect(x + 12, 311, width - 44, 29),
                val,
                Strong,
                size,
                if list == List::Efforts {
                    self.p.mint
                } else {
                    self.p.ink
                },
            );
            self.icon(Rect(x + width - 31, 295, 27, 40), Icon::Next, self.p.dim);
        }
        let n = effort_labels.len();
        if (1..=8).contains(&n)
            && effort_labels
                .iter()
                .all(|e| effort_label(e, locale).chars().count() <= 12)
        {
            // Leave enough width for full translated labels at every count.
            // Original catalog indices are retained across rows and RTL mirroring.
            let columns = if n <= 4 { n } else { n.div_ceil(2) };
            for (i, id) in effort_labels.iter().enumerate() {
                let row = i / columns;
                let count = if row == 0 { columns } else { n - columns };
                let col = i % columns;
                let start = 434 * col as i32 / count as i32;
                let end = 434 * (col + 1) as i32 / count as i32;
                let (y, h) = if n <= 4 {
                    (359, 46)
                } else {
                    (352 + row as i32 * 35, 30)
                };
                let rect = Rect(20 + start, y, end - start - 6, h);
                let hot = self.hit(rect, Action::Operate(Op::Choose(List::Efforts, i)));
                let selected = id == &selected_effort;
                self.c.rect(
                    self.r(rect),
                    10,
                    if selected {
                        self.p.accent_bg
                    } else if hot {
                        self.p.raised
                    } else {
                        self.p.surface
                    },
                );
                if selected || hot {
                    self.c.outline(
                        self.r(rect.inset(1)),
                        9,
                        1.,
                        if selected { self.p.mint } else { self.p.dim },
                    );
                }
                let text = effort_label(id, locale);
                self.center(
                    rect,
                    text,
                    Strong,
                    if text.chars().count() >= 10 { 13 } else { 14 },
                    if selected { self.p.mint } else { self.p.sub },
                );
            }
        } else {
            let msg = if n > 0 {
                format!(
                    "{}  ({n})",
                    self.t(
                        "All reasoning levels",
                        "همهٔ سطح‌های استدلال",
                        "كل مستويات الاستدلال"
                    )
                )
            } else {
                self.t(
                    "Choose a supported model",
                    "مدل پشتیبانی‌شده را انتخاب کنید",
                    "اختر نموذجًا مدعومًا",
                )
                .into()
            };
            self.button(
                Rect(20, 359, 428, 46),
                &msg,
                Action::Choose(if n > 0 { List::Efforts } else { List::Models }),
                false,
            );
        }
        self.option(
            424,
            self.field_name(Field::Prompt),
            if prompt {
                self.t("Custom message", "پیام دلخواه", "رسالة مخصصة")
            } else {
                self.t(
                    "Resume unfinished work",
                    "ادامهٔ کار ناتمام",
                    "متابعة العمل غير المكتمل",
                )
            },
            Action::Input(Field::Prompt),
            false,
        );
        self.option(
            496,
            self.t("Auto-continue", "ادامهٔ خودکار", "المتابعة التلقائية"),
            if self.s.control.plan.enabled() {
                self.t(
                    "Continue after an automatic account switch",
                    "ادامهٔ کار پس از جابه‌جایی خودکار حساب",
                    "المتابعة بعد تبديل الحساب تلقائيًا",
                )
            } else {
                self.t(
                    "Requires automatic switching",
                    "نیاز به فعال بودن جابه‌جایی خودکار دارد",
                    "يتطلب تفعيل التبديل التلقائي",
                )
            },
            Action::Operate(Op::Persistent),
            persistent,
        );
        let control = &self.s.control;
        if control.busy() {
            self.center(
                Rect(20, 568, 200, 43),
                control.phase.label(locale),
                Strong,
                15,
                self.p.mint,
            );
            self.button(
                Rect(228, 568, 220, 43),
                self.t("Stop Orbit turn", "توقف کار اوربیت", "إيقاف مهمة أوربت"),
                Action::Operate(Op::Stop),
                false,
            );
        } else if activity.active() {
            self.center(
                Rect(20, 568, 428, 43),
                self.t(
                    "Tap the reasoning field for the full list.",
                    "برای فهرست کامل، روی «سطح استدلال» بزنید.",
                    "اضغط على «مستوى الاستدلال» لعرض القائمة كاملة.",
                ),
                Body,
                14,
                self.p.sub,
            );
        } else {
            self.button(
                Rect(20, 568, 428, 43),
                self.t("Continue in Orbit", "ادامه در اوربیت", "متابعة في أوربت"),
                Action::Operate(Op::Start),
                true,
            );
        }
        let unlink = Rect(20, 614, 428, 39);
        let hot = self.hit(unlink, Action::Operate(Op::Clear));
        self.center(
            unlink,
            self.t(
                "Unlink this chat",
                "قطع اتصال این گفتگو",
                "إلغاء ربط المحادثة",
            ),
            Strong,
            14,
            if hot { self.p.red } else { self.p.sub },
        );
    }
    fn telegram(&mut self) {
        let c = &self.s.control;
        let enabled = c.bot_enabled();
        let online = c.connected();
        let has_owner = c.owner > 0;
        let saved = c.bot.as_ref().is_some_and(|b| b.owner() > 0);
        let ready = saved && c.bot.as_ref().is_some_and(|b| b.owner() == c.owner);
        let (status, tint) = if online {
            (self.t("Connected", "متصل", "متصل"), self.p.mint)
        } else if enabled {
            (
                self.t("Connecting…", "در حال اتصال…", "جارٍ الاتصال…"),
                self.p.warm,
            )
        } else {
            (self.t("Off", "خاموش", "معطّل"), self.p.sub)
        };

        // Keep the status and ownership boundary visible during every setup step.
        let icon = self.r(Rect(21, 128, 42, 42));
        let (x, y) = (icon.cx(), icon.cy());
        self.c.dot(x, y, 21, self.p.accent_bg);
        for (a, b, d, e) in [
            (-11, 0, 10, -9),
            (10, -9, 6, 10),
            (6, 10, -3, 3),
            (-3, 3, 5, -5),
            (-3, 3, -11, 0),
        ] {
            self.c.line(x + a, y + b, x + d, y + e, 1.7, self.p.mint);
        }
        self.label(
            Rect(74, 120, 230, 31),
            self.t("Private bot", "ربات خصوصی", "البوت الخاص"),
            Strong,
            17,
            self.p.ink,
        );
        self.label(
            Rect(74, 148, 365, 27),
            self.t(
                "Only your private chat can control Orbit.",
                "کنترل فقط از گفتگوی خصوصی شما امکان‌پذیر است.",
                "يمكنك التحكم من محادثتك الخاصة فقط.",
            ),
            Body,
            13,
            self.p.sub,
        );
        let chip = Rect(307, 121, 139, 27);
        self.c
            .rect(self.r(chip), 13, (tint & 0xffffff) | 0x18000000);
        let dot = self.r(Rect(319, 131, 7, 7));
        self.c.dot(dot.cx(), dot.cy(), 3, tint);
        self.center(Rect(329, 121, 108, 27), status, Strong, 13, tint);

        for (n, field, present, hint, editable) in [
            (
                0,
                Field::Owner,
                has_owner,
                self.t(
                    "Your numeric Telegram user ID",
                    "شناسهٔ عددی حساب تلگرام خود را وارد کنید",
                    "أدخل معرّف حسابك الرقمي في تيليجرام",
                ),
                !enabled,
            ),
            (
                1,
                Field::Token,
                ready,
                self.t(
                    "Use a dedicated bot from BotFather",
                    "یک ربات اختصاصی در BotFather بسازید",
                    "أنشئ بوتًا خاصًا عبر BotFather",
                ),
                has_owner && !enabled,
            ),
        ] {
            let y = 186 + n * 72;
            let row = Rect(20, y, 428, 64);
            let hot = editable && self.hit(row, Action::Input(field));
            self.c
                .rect(row, 14, if hot { self.p.raised } else { self.p.surface });
            let marker = Rect(35, y + 17, 30, 30);
            self.c.rect(
                self.r(marker),
                10,
                if present {
                    self.p.accent_bg
                } else {
                    self.p.raised
                },
            );
            if present {
                let mark = self.r(marker);
                self.c.line(
                    mark.cx() - 6,
                    mark.cy(),
                    mark.cx() - 2,
                    mark.cy() + 4,
                    2.,
                    self.p.mint,
                );
                self.c.line(
                    mark.cx() - 2,
                    mark.cy() + 4,
                    mark.cx() + 6,
                    mark.cy() - 4,
                    2.,
                    self.p.mint,
                );
            } else {
                self.center(
                    marker,
                    &(n + 1).to_string(),
                    Num,
                    15,
                    if editable { self.p.ink } else { self.p.dim },
                );
            }
            self.label(
                Rect(77, y + 5, 315, 28),
                self.field_name(field),
                Strong,
                16,
                if editable || present {
                    self.p.ink
                } else {
                    self.p.sub
                },
            );
            self.label(
                Rect(77, y + 31, 316, 26),
                if present {
                    "••••••••"
                } else {
                    hint
                },
                Body,
                13,
                self.p.sub,
            );
            if editable {
                self.icon(
                    Rect(397, y + 12, 36, 40),
                    if present { Icon::Edit } else { Icon::Next },
                    self.p.dim,
                );
            }
        }
        let title = self.t("Remote control", "کنترل از راه دور", "التحكم عن بُعد");
        if ready {
            self.option(
                331,
                title,
                if enabled {
                    self.t(
                        "Turn off to edit your user ID or token.",
                        "برای ویرایش شناسه یا توکن، کنترل را خاموش کنید.",
                        "عطّل التحكم لتغيير المعرّف أو الرمز.",
                    )
                } else {
                    self.t(
                        "Enable to start receiving commands.",
                        "برای دریافت فرمان‌ها، این گزینه را روشن کنید.",
                        "فعّل التحكم لاستقبال الأوامر.",
                    )
                },
                Action::Operate(Op::Bot),
                enabled,
            );
        } else {
            self.c.rect(Rect(20, 331, 428, 65), 14, self.p.surface);
            self.label(Rect(37, 336, 337, 28), title, Strong, 16, self.p.sub);
            self.label(
                Rect(37, 362, 337, 27),
                self.t(
                    "Complete both steps to enable.",
                    "ابتدا هر دو مرحله را تکمیل کنید.",
                    "أكمل الخطوتين أولًا لتفعيل التحكم.",
                ),
                Body,
                13,
                self.p.sub,
            );
            let track = self.r(Rect(382, 351, 46, 24));
            self.c.rect(track, 12, self.p.track);
            self.c.dot(
                track.cx() + if self.rtl() { 11 } else { -11 },
                track.cy(),
                9,
                self.p.dim,
            );
        }

        self.c.rect(Rect(20, 413, 428, 171), 16, self.p.surface);
        self.label(
            Rect(38, 425, 278, 36),
            self.t("Open the bot menu", "نمایش منوی ربات", "فتح قائمة البوت"),
            Strong,
            16,
            self.p.ink,
        );
        let command = Rect(321, 424, 110, 34);
        self.c.rect(self.r(command), 10, self.p.accent_bg);
        self.center(command, "/start", Num, 17, self.p.mint);
        self.c.line(38, 470, 430, 470, 1., self.p.line);
        for (i, line) in [
            self.t(
                "Send this command in your private bot chat.",
                "این دستور را در گفتگوی خصوصی ربات بفرستید.",
                "أرسل هذا الأمر في محادثتك الخاصة مع البوت.",
            ),
            self.t(
                "Use Back to navigate within the same message.",
                "با «بازگشت» در همان پیام بین منوها جابه‌جا شوید.",
                "استخدم «رجوع» للتنقّل في الرسالة نفسها.",
            ),
            self.t(
                "Buttons use Orbit’s language and expire in 60 seconds.",
                "دکمه‌ها به زبان برنامه‌اند و ۶۰ ثانیه اعتبار دارند.",
                "تظهر الأزرار بلغة التطبيق وتنتهي صلاحيتها بعد ٦٠ ثانية.",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            self.label(
                Rect(37, 479 + 31 * i as i32, 396, 28),
                line,
                Body,
                14,
                self.p.sub,
            );
        }
        if saved || has_owner {
            let r = Rect(20, 598, 428, 45);
            let hot = self.hit(r, Action::Operate(Op::Forget));
            self.center(
                r,
                self.t(
                    "Disconnect and forget bot",
                    "قطع اتصال و حذف مشخصات ربات",
                    "فصل البوت وحذف بياناته",
                ),
                Strong,
                14,
                if hot { self.p.red } else { self.p.sub },
            );
        } else {
            self.center(
                Rect(20, 598, 428, 45),
                self.t(
                    "Keep your bot token private.",
                    "توکن ربات را در اختیار دیگران قرار ندهید.",
                    "حافظ على سرّية رمز البوت.",
                ),
                Body,
                13,
                self.p.sub,
            );
        }
    }

    pub(super) fn control_input(&mut self, f: Field) {
        self.label(
            Rect(24, 269, 422, 42),
            self.field_name(f),
            Strong,
            18,
            self.p.ink,
        );
        self.hint(
            310,
            match f {
                Field::Token => self.t(
                    "Enter the bot token locally. Do not share it.",
                    "توکن را فقط اینجا وارد کنید و به کسی ندهید.",
                    "أدخل رمز البوت هنا فقط. لا تشاركه مع الآخرين.",
                ),
                Field::Owner => self.t(
                    "Enter your personal numeric Telegram user ID.",
                    "شناسهٔ عددی حساب شخصی تلگرام خود را وارد کنید.",
                    "أدخل المعرّف الرقمي لحسابك الشخصي في تيليجرام.",
                ),
                Field::Prompt => self.t(
                    "Leave blank for the default message.",
                    "برای استفاده از پیام پیش‌فرض خالی بگذارید.",
                    "اتركه فارغًا لاستخدام الرسالة الافتراضية.",
                ),
            },
        );
        self.c.outline(Rect(20, 352, 428, 54), 14, 1., self.p.mint);
        self.button(
            Rect(20, 440, 188, 48),
            self.t("Cancel", "لغو", "إلغاء"),
            Action::Back,
            false,
        );
        self.button(
            Rect(218, 440, 230, 48),
            self.t("Save", "ذخیره", "حفظ"),
            Action::SaveNote,
            true,
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_turn_can_resume_and_effort_chips_keep_original_indices() {
        let _rt = Runtime::start().unwrap();
        let mut s = State::new(true);
        let c = Canvas::new(WIDTH, HEIGHT, 1.).unwrap();
        s.control.catalog.models[0].efforts.truncate(4);
        s.control.apply(Op::Choose(List::Threads, 0)).unwrap();
        for l in Locale::ALL {
            s.prefs.locale = l;
            let x = |n| if l.rtl() { WIDTH - n } else { n };
            s.go(Page::Control(Tab::Project));
            s.render(&c, HEIGHT);
            assert_eq!(s.at(x(120), 582), Some(Action::Operate(Op::Start)));
            for i in 0..4 {
                assert_eq!(
                    s.at(x(70 + i * 108), 385),
                    Some(Action::Operate(Op::Choose(List::Efforts, i as usize)))
                );
            }
            if let Some(dir) = std::env::var_os("ORBIT_PREVIEWS") {
                c.save(&std::path::PathBuf::from(dir).join(format!("idle-{l:?}.png")))
                    .unwrap();
            }
        }
    }
    #[test]
    fn telegram_setup_keeps_inputs_ordered_and_credentials_local() {
        let _rt = Runtime::start().unwrap();
        let canvas = Canvas::new(WIDTH, HEIGHT, 1.).unwrap();
        let mut s = State::new(true);
        s.go(Page::Control(Tab::Telegram));
        let dir = crate::platform::Scratch::new(&std::env::temp_dir()).unwrap();
        s.control.bot = Some(crate::telegram::Bot::load(&dir.0).unwrap());
        s.control.input(Field::Owner, "42".into()).unwrap();
        s.render(&canvas, HEIGHT);
        assert_eq!(s.at(160, 282), Some(Action::Input(Field::Token)));
        assert_eq!(s.at(160, 365), None);
        s.control
            .input(Field::Token, format!("42:{}", "x".repeat(32)))
            .unwrap();
        assert!(!s.control.bot_enabled());
        for l in Locale::ALL {
            s.prefs.locale = l;
            s.render(&canvas, HEIGHT);
            let x = if l.rtl() { WIDTH - 130 } else { 130 };
            assert_eq!(s.at(x, 365), Some(Action::Operate(Op::Bot)));
            assert_eq!(s.at(x, 621), Some(Action::Operate(Op::Forget)));
            if let Some(dir) = std::env::var_os("ORBIT_PREVIEWS") {
                canvas
                    .save(&std::path::PathBuf::from(dir).join(format!("telegram-ready-{l:?}.png")))
                    .unwrap();
            }
        }
    }
    #[test]
    fn eight_efforts_and_long_model_keep_selectable_rows() {
        let _rt = Runtime::start().unwrap();
        let canvas = Canvas::new(WIDTH, HEIGHT, 1.).unwrap();
        let mut s = State::new(true);
        let demo = "example-2026-preview-demo";
        let m = &mut s.control.catalog.models[0];
        m.id = demo.to_owned();
        m.name = "Example model · Preview edition".into();
        m.efforts.push("unlimited".into());
        s.control.catalog.chats[1].model = demo.into();
        s.control.apply(Op::Choose(List::Threads, 1)).unwrap();
        s.control.apply(Op::Choose(List::Models, 1)).unwrap();
        s.control.apply(Op::Choose(List::Efforts, 7)).unwrap();
        s.prefs.theme = 1;
        for l in Locale::ALL {
            s.prefs.locale = l;
            let x = |p| if l.rtl() { WIDTH - p } else { p };
            s.go(Page::Control(Tab::Project));
            s.render(&canvas, HEIGHT);
            for i in 0..8 {
                assert_eq!(
                    s.at(x(72 + i % 4 * 108), 368 + i / 4 * 35),
                    Some(Action::Operate(Op::Choose(List::Efforts, i as usize)))
                );
            }
            if let Some(dir) = std::env::var_os("ORBIT_PREVIEWS") {
                canvas
                    .save(&std::path::PathBuf::from(dir).join(format!("extended-levels-{l:?}.png")))
                    .unwrap();
            }
            s.go(Page::Choices(List::Models));
            s.render(&canvas, HEIGHT);
            if let Some(dir) = std::env::var_os("ORBIT_PREVIEWS") {
                canvas
                    .save(&std::path::PathBuf::from(dir).join(format!("extended-models-{l:?}.png")))
                    .unwrap();
            }
        }
        s.control.catalog.models[0]
            .efforts
            .push("future-option".into());
        s.go(Page::Control(Tab::Project));
        s.render(&canvas, HEIGHT);
        assert_eq!(s.at(160, 380), Some(Action::Choose(List::Efforts)));
    }

    #[test]
    fn control_pages_and_actions() {
        let _rt = Runtime::start().unwrap();
        let mut s = State::new(true);
        let c = Canvas::new(WIDTH, HEIGHT, 1.).unwrap();
        s.control.apply(Op::Choose(List::Threads, 1)).unwrap();
        s.control.apply(Op::Choose(List::Models, 1)).unwrap();
        s.control.apply(Op::Choose(List::Efforts, 6)).unwrap();
        let job = s.control.plan.current().unwrap();
        let chat = s.control.chat(job).unwrap();
        assert!(s.control.activity(chat).active());
        assert_eq!(s.control.observed(chat).1, "high");
        assert_eq!(s.control.effective(job).1, "persistent");
        for l in Locale::ALL {
            s.prefs.locale = l;
            let x = |n| if l.rtl() { WIDTH - n } else { n };
            s.go(Page::Home);
            s.render(&c, HEIGHT);
            assert_eq!(s.at(x(259), 32), Some(Action::Controls(Tab::Rotation)));
            for (name, page) in [
                ("rotation", Page::Control(Tab::Rotation)),
                ("project", Page::Control(Tab::Project)),
                ("telegram", Page::Control(Tab::Telegram)),
                ("chats", Page::Choices(List::Threads)),
                ("models", Page::Choices(List::Models)),
                ("levels", Page::Choices(List::Efforts)),
                ("prompt", Page::Input(Field::Prompt)),
            ] {
                s.go(page);
                s.render(&c, HEIGHT);
                if page == Page::Control(Tab::Rotation) {
                    assert_eq!(
                        s.at(x(129), 240),
                        Some(Action::Operate(Op::Mode(Mode::Best)))
                    )
                }
                if page == Page::Control(Tab::Project) {
                    assert_eq!(s.at(x(100), 138), Some(Action::ActiveFilter(true)));
                    assert_eq!(s.at(x(100), 206), Some(Action::Choose(List::Threads)));
                    assert_eq!(s.at(x(100), 324), Some(Action::Choose(List::Models)));
                    assert_eq!(s.at(x(320), 324), Some(Action::Choose(List::Efforts)));
                    assert_eq!(
                        s.at(x(160), 368),
                        Some(Action::Operate(Op::Choose(List::Efforts, 1)))
                    );
                    assert_eq!(
                        s.at(x(378), 402),
                        Some(Action::Operate(Op::Choose(List::Efforts, 6)))
                    );
                    assert_eq!(s.at(x(160), 445), Some(Action::Input(Field::Prompt)));
                    assert_eq!(s.at(x(160), 510), Some(Action::Operate(Op::Persistent)));
                    assert_eq!(s.at(x(120), 582), None);
                    assert_eq!(s.at(x(330), 582), None);
                }
                if page == Page::Control(Tab::Telegram) {
                    assert_eq!(s.at(x(160), 215), Some(Action::Input(Field::Owner)));
                    assert_eq!(s.at(x(160), 288), None);
                    assert_eq!(s.at(x(160), 360), None);
                    assert_eq!(s.at(x(160), 619), None);
                }
                if page == Page::Choices(List::Efforts) {
                    assert_eq!(
                        s.at(x(130), 586),
                        Some(Action::Operate(Op::Choose(List::Efforts, 6)))
                    );
                }
                if let Some(dir) = std::env::var_os("ORBIT_PREVIEWS") {
                    c.save(&std::path::PathBuf::from(dir).join(format!("{name}-{l:?}.png")))
                        .unwrap()
                }
            }
        }
    }
}
