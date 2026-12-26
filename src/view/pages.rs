use super::*;

impl Ui<'_> {
    pub(super) fn add(&mut self) {
        self.provider_tabs(64);
        self.label(
            Rect(22, 132, 424, 34),
            self.t(
                "Choose how to add an account",
                "روش افزودن حساب",
                "اختر طريقة إضافة الحساب",
            ),
            Strong,
            19,
            self.p.ink,
        );
        for (i, (icon, action, title, sub)) in [
            (
                Icon::Globe,
                Action::Login,
                self.t(
                    "Browser sign-in",
                    "ورود با مرورگر",
                    "تسجيل الدخول عبر المتصفح",
                ),
                self.t(
                    "Use an isolated login for this profile.",
                    "ورود جداگانه بدون تغییر حساب فعال",
                    "استخدم جلسة منفصلة لهذا الحساب.",
                ),
            ),
            (
                Icon::Drive,
                Action::Current,
                self.t(
                    "Save current sign-in",
                    "ذخیرهٔ حساب فعلی",
                    "حفظ الحساب الحالي",
                ),
                self.t(
                    "Use the login on this computer.",
                    "از ورود موجود در همین دستگاه استفاده کنید.",
                    "استخدم الحساب المسجّل على هذا الجهاز.",
                ),
            ),
            (
                Icon::Import,
                Action::Import,
                self.t(
                    "Import from Account Switcher",
                    "وارد کردن از Account Switcher",
                    "استيراد من Account Switcher",
                ),
                self.t(
                    "Both providers. Existing profiles are kept.",
                    "هر دو سرویس، با حفظ حساب‌های قبلی",
                    "للخدمتين، مع الاحتفاظ بالحسابات السابقة.",
                ),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 180 + i as i32 * 100;
            let r = Rect(20, y, 428, 88);
            let hover = self.hit(r, action);
            self.c
                .rect(r, 16, if hover { self.p.raised } else { self.p.surface });
            self.c
                .rect(self.r(Rect(34, y + 22, 44, 44)), 14, self.p.accent_bg);
            self.icon(Rect(34, y + 22, 44, 44), icon, self.p.mint);
            self.label(Rect(90, y + 14, 306, 28), title, Strong, 16, self.p.ink);
            self.label(Rect(90, y + 42, 322, 28), sub, Body, 13, self.p.sub);
            self.icon(Rect(404, y + 24, 32, 40), Icon::Next, self.p.dim);
        }
        self.center(
            Rect(16, 504, 436, 28),
            self.t(
                "Saved profiles are encrypted for this Windows user.",
                "نسخهٔ ذخیره‌شده برای کاربر ویندوز رمزگذاری می‌شود.",
                "تُشفّر الحسابات المحفوظة لمستخدم ويندوز الحالي.",
            ),
            Body,
            14,
            self.p.sub,
        );
        self.center(
            Rect(16, 536, 436, 28),
            self.t(
                "Only add accounts you are authorized to use.",
                "فقط حساب‌هایی را اضافه کنید که مجاز به استفاده از آن‌ها هستید.",
                "أضف فقط الحسابات المصرّح لك باستخدامها.",
            ),
            Body,
            13,
            self.p.dim,
        );
    }
    pub(super) fn settings(&mut self) {
        let s = self.s;
        let p = s.prefs;
        self.label(
            Rect(22, 60, 400, 30),
            self.t("Appearance", "ظاهر برنامه", "المظهر"),
            Strong,
            15,
            self.p.sub,
        );
        for (n, title) in ["Midnight", "Pearl", "Rose", "Ocean"]
            .into_iter()
            .enumerate()
        {
            let rect = Rect(20 + 109 * n as i32, 96, 101, 78);
            let sample = Palette::choose(n as u8);
            let hover = self.hit(rect, Action::Theme(n as u8));
            let r = self.r(rect);
            self.c.rect(r, 14, sample.surface);
            self.c.outline(
                r,
                14,
                if n as u8 == p.theme { 2. } else { 1. },
                if n as u8 == p.theme {
                    self.p.mint
                } else if hover {
                    self.p.ink
                } else {
                    self.p.line
                },
            );
            logo(self.c, r.cx(), r.1 + 25, sample);
            self.center(Rect(rect.0, 139, 101, 28), title, Strong, 14, sample.ink);
        }
        let threshold = if p.low == 0 {
            self.t("Off", "خاموش", "متوقف").into()
        } else {
            format!("{}%", p.low)
        };
        self.c.rect(Rect(20, 188, 428, 51), 14, self.p.surface);
        self.label(
            Rect(36, 188, 100, 51),
            self.t("Language", "زبان", "اللغة"),
            Strong,
            15,
            self.p.ink,
        );
        for (i, locale) in Locale::ALL.into_iter().enumerate() {
            let rect = Rect(148 + i as i32 * 98, 194, 94, 39);
            let selected = locale == p.locale;
            let hot = self.hit(rect, Action::Language(locale));
            if hot || selected {
                self.c.rect(
                    self.r(rect),
                    10,
                    if selected {
                        self.p.accent_bg
                    } else {
                        self.p.raised
                    },
                );
            }
            self.center(
                rect,
                locale.pick("English", "فارسی", "العربية"),
                Strong,
                15,
                if selected { self.p.mint } else { self.p.sub },
            );
        }
        for (i, (a, title, value, on)) in [
            (
                Action::Mask,
                self.t(
                    "Hide names and emails",
                    "پنهان کردن نام و ایمیل",
                    "إخفاء الأسماء والبريد الإلكتروني",
                ),
                "",
                p.mask,
            ),
            (
                Action::Poll,
                self.t(
                    "Refresh every 5 minutes",
                    "تازه‌سازی هر ۵ دقیقه",
                    "تحديث كل ٥ دقائق",
                ),
                "",
                p.poll,
            ),
            (
                Action::Threshold,
                self.t(
                    "Low quota reminder",
                    "هشدار کاهش سهمیه",
                    "تنبيه انخفاض الحصة",
                ),
                &threshold,
                false,
            ),
            (
                Action::Tray,
                self.t("Tray percentage", "درصد کنار ساعت", "النسبة بجوار الساعة"),
                if p.short {
                    self.t("5 hours", "۵ ساعته", "٥ ساعات")
                } else {
                    self.t("7 days", "هفتگی", "٧ أيام")
                },
                false,
            ),
            (
                Action::Floating,
                self.t("Floating button", "دکمهٔ شناور", "الزر العائم"),
                "",
                s.floating,
            ),
            (
                Action::Startup,
                self.t(
                    "Start at Windows sign-in",
                    "اجرا هنگام ورود به ویندوز",
                    "التشغيل عند تسجيل الدخول إلى ويندوز",
                ),
                "",
                s.start,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 245 + i as i32 * 57;
            let rect = Rect(20, y, 428, 51);
            let hot = self.hit(rect, a);
            self.c
                .rect(rect, 14, if hot { self.p.raised } else { self.p.surface });
            self.label(Rect(36, y, 274, 51), title, Strong, 15, self.p.ink);
            if value.is_empty() {
                let track = self.r(Rect(382, y + 14, 46, 24));
                self.c
                    .rect(track, 12, if on { self.p.mint } else { self.p.track });
                self.c.dot(
                    track.cx() + if on != self.rtl() { 11 } else { -11 },
                    track.cy(),
                    9,
                    if on { self.p.on_mint } else { self.p.dim },
                );
            } else {
                self.center(Rect(302, y + 4, 104, 44), value, Strong, 15, self.p.mint);
                self.icon(Rect(400, y + 6, 36, 40), Icon::Next, self.p.dim);
            }
        }
        self.center(
            Rect(16, 594, 436, 24),
            &format!("Orbit  {}    ·    M0RTEZ4HR", env!("CARGO_PKG_VERSION")),
            Strong,
            15,
            self.p.ink,
        );
        self.center(
            Rect(16, 618, 436, 23),
            "Codex Profile Hub   /   MIT",
            Body,
            13,
            self.p.dim,
        );
    }
    pub(super) fn detail(&mut self, card: &Card) {
        self.hero(card, 68, false);
        let y = 272;
        if card.usage.groups.len() > 1 {
            self.button(
                Rect(20, y, 428, 40),
                self.t(
                    "Next quota group",
                    "گروه سهمیهٔ بعدی",
                    "مجموعة الحصص التالية",
                ),
                Action::NextGroup,
                false,
            );
        } else {
            self.label(
                Rect(22, y, 404, 40),
                self.t(
                    "Local reset times",
                    "زمان دقیق به وقت محلی",
                    "مواعيد التجديد بالتوقيت المحلي",
                ),
                Strong,
                16,
                self.p.ink,
            );
        }
        let [a, b] = card.windows(self.s.group);
        let time = |v: Option<i64>| v.map(local).unwrap_or_else(|| "—".into());
        let workspace = if !card.usage.workspace.is_empty() {
            card.usage.workspace.clone()
        } else {
            card.identity.workspace.clone()
        };
        let fields = [
            (
                self.t("5-hour reset", "بازنشانی ۵ ساعته", "تجديد حصة ٥ ساعات"),
                time(a.and_then(|x| x.reset)),
            ),
            (
                self.t("Weekly reset", "بازنشانی هفتگی", "التجديد الأسبوعي"),
                time(b.and_then(|x| x.reset)),
            ),
            (
                self.t("Last refresh", "آخرین بررسی", "آخر تحديث"),
                time((card.usage.checked > 0).then_some(card.usage.checked)),
            ),
            (
                self.t("Last switch", "آخرین تعویض", "آخر تبديل"),
                time(card.last_used),
            ),
            (
                self.t(
                    "Plan until (login)",
                    "پایان طرح هنگام ورود",
                    "انتهاء الخطة عند الدخول",
                ),
                time(card.identity.until),
            ),
            (
                self.t("Reset credits", "اعتبار بازنشانی", "رصيد التجديد"),
                card.usage
                    .credits
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "—".into()),
            ),
            (
                self.t("Credit expires", "انقضای اعتبار", "انتهاء الرصيد"),
                time(card.usage.expires),
            ),
            (
                self.t("Workspace", "فضای کاری", "مساحة العمل"),
                if self.s.prefs.mask {
                    "••••".into()
                } else {
                    workspace
                },
            ),
            (
                self.t("Plan checked", "زمان بررسی طرح", "آخر فحص للخطة"),
                time(card.identity.checked),
            ),
            (
                self.t("Sign-in address", "نشانی ورود", "عنوان تسجيل الدخول"),
                self.address(card),
            ),
        ];
        let list = Rect(20, 318, 428, self.h - FOOT - 438);
        self.c.rect(list, 16, self.p.surface);
        self.start_list(list, fields.len() as i32 * 34 + 10);
        for (i, (key, value)) in fields.iter().enumerate() {
            let y = 323 + i as i32 * 34 - self.s.scroll.min(self.max);
            self.label(Rect(32, y, 164, 34), key, Body, 14, self.p.sub);
            self.c.text(
                self.r(Rect(194, y, 242, 34)),
                value,
                if i <= 6 { Num } else { Body },
                14,
                self.p.ink,
                if self.rtl() { START } else { END },
            );
        }
        self.end_list(list);
        let by = self.h - FOOT - 108;
        self.button(
            Rect(20, by, 256, 42),
            self.t("Edit label", "ویرایش نام نمایشی", "تعديل الاسم"),
            Action::Edit(card.id),
            false,
        );
        self.icon(Rect(28, by, 40, 42), Icon::Edit, self.p.sub);
        self.small(Rect(324, by, 48, 42), Icon::Up, Action::Up(card.id));
        self.small(Rect(394, by, 48, 42), Icon::Down, Action::Down(card.id));
        if !card.active {
            self.button(
                Rect(20, by + 52, 142, 44),
                self.t("Remove", "حذف حساب", "إزالة"),
                Action::Remove(card.id),
                false,
            );
            self.button(
                Rect(174, by + 52, 274, 44),
                self.t(
                    "Switch to account",
                    "تعویض به این حساب",
                    "التبديل إلى هذا الحساب",
                ),
                Action::Switch(card.id),
                true,
            );
        } else {
            self.button(
                Rect(20, by + 52, 428, 44),
                self.t(
                    "Back to accounts",
                    "بازگشت به فهرست حساب‌ها",
                    "العودة إلى الحسابات",
                ),
                Action::Back,
                false,
            );
        }
    }
    pub(super) fn confirm(&mut self, card: &Card, remove: bool) {
        self.hero(card, 80, false);
        let title = if remove {
            self.t(
                "Remove this saved profile?",
                "این حساب از فهرست حذف شود؟",
                "هل تريد إزالة الحساب المحفوظ؟",
            )
        } else {
            self.t(
                "Use this account?",
                "این حساب فعال شود؟",
                "هل تريد استخدام هذا الحساب؟",
            )
        };
        self.center(Rect(12, 310, 444, 40), title, Strong, 21, self.p.ink);
        let (one, two) = if remove {
            (
                self.t(
                    "Only the local copy in Orbit will be removed.",
                    "فقط نسخهٔ ذخیره‌شده در اوربیت حذف می‌شود.",
                    "ستُحذف النسخة المحلية من Orbit فقط.",
                ),
                self.t(
                    "You can sign in again later.",
                    "بعداً می‌توانید دوباره وارد شوید.",
                    "يمكنك تسجيل الدخول مجددًا لاحقًا.",
                ),
            )
        } else if card.provider == Provider::Codex {
            (
                self.t(
                    "Save your work. Orbit will restart Codex Desktop.",
                    "کارها را ذخیره کنید. اوربیت کدکس را دوباره اجرا می‌کند.",
                    "احفظ عملك. سيُعاد تشغيل تطبيق Codex.",
                ),
                self.t(
                    "If still open after 4 seconds, Codex will be forced to quit.",
                    "اگر کدکس پس از ۴ ثانیه باز بماند، به‌اجبار بسته می‌شود.",
                    "إذا بقي مفتوحًا بعد ٤ ثوانٍ فسيُغلق إجباريًا.",
                ),
            )
        } else {
            (
                self.t(
                    "This changes the active Antigravity CLI login.",
                    "حساب فعال خط فرمان Antigravity تغییر می‌کند.",
                    "سيتغير الحساب النشط في سطر أوامر Antigravity.",
                ),
                self.t(
                    "Start a new CLI session after switching.",
                    "پس از تعویض، خط فرمان را دوباره باز کنید.",
                    "ابدأ جلسة جديدة في سطر الأوامر بعد التبديل.",
                ),
            )
        };
        self.center(Rect(12, 365, 444, 28), one, Body, 15, self.p.sub);
        self.center(Rect(10, 395, 448, 28), two, Body, 14, self.p.sub);
        self.button(
            Rect(20, 470, 166, 48),
            self.t("Cancel", "لغو", "إلغاء"),
            Action::Back,
            false,
        );
        self.button(
            Rect(198, 470, 250, 48),
            if remove {
                self.t("Remove profile", "حذف از فهرست", "إزالة الحساب")
            } else if card.provider == Provider::Codex {
                self.t(
                    "Switch & restart",
                    "تعویض و اجرای دوباره",
                    "تبديل وإعادة تشغيل",
                )
            } else {
                self.t("Confirm switch", "تأیید تعویض", "تأكيد التبديل")
            },
            Action::Confirm,
            true,
        );
    }
    pub(super) fn note(&mut self, card: &Card) {
        self.hero(card, 80, false);
        self.label(
            Rect(22, 306, 424, 32),
            self.t("Account label", "نام نمایشی حساب", "اسم الحساب"),
            Strong,
            17,
            self.p.ink,
        );
        self.c.rect(Rect(20, 352, 428, 52), 12, self.p.surface);
        self.c.outline(Rect(20, 352, 428, 52), 12, 1.4, self.p.mint);
        self.label(
            Rect(22, 410, 424, 34),
            self.t(
                "Leave blank to use the account name.",
                "برای نمایش نام اصلی، این کادر را خالی بگذارید.",
                "اترك الحقل فارغًا لاستخدام اسم الحساب الأصلي.",
            ),
            Body,
            14,
            self.p.sub,
        );
        self.button(
            Rect(20, 470, 166, 48),
            self.t("Cancel", "لغو", "إلغاء"),
            Action::Back,
            false,
        );
        self.button(
            Rect(198, 470, 250, 48),
            self.t("Save label", "ذخیرهٔ نام", "حفظ الاسم"),
            Action::SaveNote,
            true,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refresh_scope_and_expired_indicator() {
        use crate::engine::Scope;
        let _rt = Runtime::start().unwrap();
        let mut s = State::new(true);
        let c = Canvas::new(WIDTH, HEIGHT, 1.).unwrap();
        for locale in Locale::ALL {
            s.prefs.locale = locale;
            let x = |n| if locale.rtl() { WIDTH - n } else { n };
            s.go(Page::Home);
            s.render(&c, HEIGHT);
            assert_eq!(s.at(x(340), 32), Some(Action::Refresh));
            s.go(Page::Detail(1));
            s.render(&c, HEIGHT);
            assert_eq!(s.at(x(384), 32), Some(Action::Refresh));
            s.busy = true;
            s.status = Notice::Refreshing;
            s.render(&c, HEIGHT);
            assert!(s.refreshing());
            assert_eq!(s.at(x(384), 32), None);
            s.busy = false;
        }
        assert_eq!(s.indicator(now()), Some((1, 78)));
        let reset = s.cards[0].windows(0)[0].unwrap().reset.unwrap();
        assert_eq!(s.indicator(reset), None);
        assert_eq!(
            s.cards
                .iter()
                .filter(|c| Scope::Provider(Provider::Codex).includes(c))
                .count(),
            4
        );
        assert_eq!(
            s.cards.iter().filter(|c| Scope::One(2).includes(c)).count(),
            1
        );
        assert_eq!(s.cards.iter().filter(|c| Scope::All.includes(c)).count(), 6);
        s.cards.clear();
        s.go(Page::Home);
        s.render(&c, HEIGHT);
        assert!(!s.hits.iter().any(|h| h.action == Action::Refresh));
    }
    #[test]
    fn both_directions_all_themes() {
        let _rt = Runtime::start().unwrap();
        for theme in 0..4 {
            for locale in Locale::ALL {
                let mut s = State::new(true);
                s.prefs.theme = theme;
                s.prefs.locale = locale;
                let c = Canvas::new(WIDTH, HEIGHT, 1.).unwrap();
                s.render(&c, HEIGHT);
                let x = |x| if locale.rtl() { WIDTH - x } else { x };
                assert_eq!(s.at(x(110), 430), Some(Action::Switch(2)));
                assert_eq!(s.at(x(130), 152), Some(Action::Detail(1)));
                assert_eq!(s.at(x(381), 32), Some(Action::Settings));
                s.go(Page::Settings);
                s.render(&c, HEIGHT);
                for (i, target) in Locale::ALL.into_iter().enumerate() {
                    assert_eq!(
                        s.at(x(195 + i as i32 * 98), 211),
                        Some(Action::Language(target))
                    );
                }
                for n in 0..4 {
                    assert_eq!(s.at(x(60 + n * 109), 131), Some(Action::Theme(n as u8)));
                }
                s.go(Page::Switch(2));
                s.render(&c, HEIGHT);
                assert_eq!(s.at(x(256), 500), Some(Action::Confirm));
                s.busy = true;
                s.render(&c, HEIGHT);
                assert_eq!(s.at(x(256), 500), None);
                assert_eq!(s.at(x(405), 684), Some(Action::Cancel));
            }
        }
    }
    #[test]
    #[ignore = "render preview files with fictional data"]
    fn render_previews() {
        let _rt = Runtime::start().unwrap();
        let root = std::path::PathBuf::from(std::env::var_os("ORBIT_PREVIEWS").unwrap());
        std::fs::create_dir_all(&root).unwrap();
        let mut s = State::new(true);
        for (name, locale, light, page) in [
            ("orbit-ar", Locale::Ar, false, Page::Home),
            ("settings-ar", Locale::Ar, false, Page::Settings),
            ("switch-ar", Locale::Ar, false, Page::Switch(2)),
            ("detail-ar", Locale::Ar, false, Page::Detail(1)),
            ("add-ar", Locale::Ar, false, Page::Add),
            ("remove-ar", Locale::Ar, false, Page::Remove(2)),
            ("note-ar", Locale::Ar, false, Page::Note(1)),
            ("orbit-fa", Locale::Fa, false, Page::Home),
            ("orbit-en", Locale::En, false, Page::Home),
            ("light", Locale::En, true, Page::Home),
            ("detail", Locale::Fa, false, Page::Detail(1)),
            ("detail-en", Locale::En, false, Page::Detail(1)),
            ("switch", Locale::En, false, Page::Switch(2)),
            ("add", Locale::Fa, false, Page::Add),
            ("add-en", Locale::En, false, Page::Add),
            ("settings", Locale::Fa, false, Page::Settings),
            ("settings-en", Locale::En, false, Page::Settings),
            ("rose", Locale::En, false, Page::Home),
            ("ocean", Locale::En, false, Page::Home),
            ("empty", Locale::En, false, Page::Home),
            ("empty-ar", Locale::Ar, false, Page::Home),
        ] {
            if name == "empty" {
                s = State::new(false)
            }
            s.prefs.locale = locale;
            s.prefs.theme = u8::from(light);
            s.go(page);
            if name == "rose" {
                s.prefs.theme = 2
            }
            if name == "ocean" {
                s.prefs.theme = 3
            }
            let c = Canvas::new(WIDTH, HEIGHT, 1.).unwrap();
            s.render(&c, HEIGHT);
            c.save(&root.join(format!("{name}.png"))).unwrap();
        }
    }
}
