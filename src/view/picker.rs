//! Chat and reasoning pickers. Sorting and filtering never change catalog IDs.
use super::*;
use crate::{
    automation::effort_label,
    sessions::{Activity, Chat},
};

impl Ui<'_> {
    pub(super) fn choices(&mut self, list: List) {
        let c = &self.s.control;
        let sync = if c.scanning() {
            self.t("Updating…", "در حال به‌روزرسانی…", "جارٍ التحديث…")
                .to_owned()
        } else if c.scan_error.is_some() {
            self.t("Update failed", "به‌روزرسانی ناموفق", "تعذر التحديث")
                .to_owned()
        } else if c.last_sync > 0 {
            format!(
                "{}  {}",
                self.t("Updated", "به‌روزرسانی", "آخر تحديث"),
                local(c.last_sync).get(12..).unwrap_or("—")
            )
        } else {
            self.t("Refresh to load", "تازه‌سازی کنید", "اضغط للتحديث")
                .to_owned()
        };
        if c.scanning() {
            self.icon(Rect(362, 10, 44, 44), Icon::Refresh, self.p.mint);
        } else {
            self.small(
                Rect(362, 10, 44, 44),
                Icon::Refresh,
                Action::Operate(Op::Reload),
            );
        }
        if list == List::Threads {
            self.chats(&sync);
        } else {
            self.parameters(list, &sync);
        }
    }

    fn chats(&mut self, sync: &str) {
        let c = &self.s.control;
        let mut rows: Vec<_> = c
            .catalog
            .chats
            .iter()
            .enumerate()
            .map(|(i, chat)| (i, chat, c.activity(chat)))
            .collect();
        let running = rows.iter().filter(|(_, _, a)| a.active()).count();
        self.c.rect(Rect(20, 65, 428, 44), 13, self.p.surface);
        for (active, x, title, n) in [
            (
                false,
                24,
                self.t("All chats", "همهٔ گفتگوها", "كل المحادثات"),
                rows.len(),
            ),
            (
                true,
                234,
                self.t("Active chats", "گفتگوهای فعال", "المحادثات النشطة"),
                running,
            ),
        ] {
            let rect = Rect(x, 69, 210, 36);
            let chosen = active == self.s.active_filter;
            let hover = self.hit(rect, Action::ActiveFilter(active));
            if chosen || hover {
                self.c.rect(
                    self.r(rect),
                    10,
                    if chosen { self.p.raised } else { self.p.track },
                );
            }
            self.center(
                rect,
                &format!("{title}   {n}"),
                Strong,
                15,
                if chosen { self.p.mint } else { self.p.sub },
            );
        }
        self.label(
            Rect(24, 111, 238, 30),
            self.t(
                "Select to link to your bot",
                "برای اتصال به ربات انتخاب کنید",
                "اختر لربط المحادثة بالبوت",
            ),
            Body,
            13,
            self.p.sub,
        );
        self.c.text(
            self.r(Rect(253, 111, 191, 30)),
            sync,
            Body,
            13,
            self.p.sub,
            if self.rtl() { START } else { END },
        );
        if self.s.active_filter {
            rows.retain(|(_, _, a)| a.active());
        }
        if rows.is_empty() {
            let label = if c.scanning() {
                self.t(
                    "Loading chats…",
                    "در حال دریافت گفتگوها…",
                    "جارٍ تحميل المحادثات…",
                )
            } else if self.s.active_filter {
                self.t(
                    "No active chats reported",
                    "گفتگوی فعالی گزارش نشده است",
                    "لم يُبلَّغ عن أي محادثة نشطة",
                )
            } else {
                self.t(
                    "No chats available",
                    "گفتگویی در دسترس نیست",
                    "لا توجد محادثات متاحة",
                )
            };
            self.center(Rect(22, 240, 424, 46), label, Strong, 18, self.p.ink);
            if self.s.active_filter {
                self.button(
                    Rect(105, 310, 258, 44),
                    self.t("Show all chats", "نمایش همهٔ گفتگوها", "عرض كل المحادثات"),
                    Action::ActiveFilter(false),
                    false,
                );
            } else if !c.scanning() {
                self.button(
                    Rect(105, 310, 258, 44),
                    self.t("Refresh chats", "دریافت گفتگوها", "تحديث المحادثات"),
                    Action::Operate(Op::Reload),
                    false,
                );
            }
            return;
        }
        rows.sort_by_key(|(_, chat, activity)| {
            (!activity.active(), std::cmp::Reverse(chat.updated))
        });
        let clip = Rect(0, 144, WIDTH, 501);
        self.start_list(clip, rows.len() as i32 * 101 - 8);
        for (row, (idx, chat, activity)) in rows.into_iter().enumerate() {
            let y = clip.1 + row as i32 * 101 - self.s.scroll.min(self.max);
            if y + 93 > clip.1 && y < clip.1 + clip.3 {
                self.chat_row(y, idx, chat, activity);
            }
        }
        self.end_list(clip);
    }
    pub(super) fn activity_tint(&self, activity: Activity) -> Ink {
        match activity {
            Activity::Running => self.p.mint,
            Activity::Waiting | Activity::LikelyRunning | Activity::Interrupted => self.p.warm,
            Activity::Failed => self.p.red,
            Activity::Completed => self.p.violet,
            Activity::Idle | Activity::Unknown => self.p.sub,
        }
    }
    fn chat_row(&mut self, y: i32, idx: usize, chat: &Chat, activity: Activity) {
        let c = &self.s.control;
        let rect = Rect(20, y, 428, 93);
        let hover = self.hit(rect, Action::Operate(Op::Choose(List::Threads, idx)));
        let slot = c.plan.jobs.iter().position(|j| j.thread == chat.id);
        let selected = slot == Some(c.plan.selected);
        self.c
            .rect(rect, 14, if hover { self.p.raised } else { self.p.surface });
        if selected {
            self.c.outline(rect.inset(1), 13, 1.5, self.p.mint)
        }
        let tint = self.activity_tint(activity);
        let chip = Rect(322, y + 9, 113, 26);
        self.c
            .rect(self.r(chip), 13, (tint & 0x00ffffff) | 0x1a000000);
        let dot = self.r(Rect(332, y + 19, 6, 6));
        self.c.dot(dot.cx(), dot.cy(), 3, tint);
        self.center(
            Rect(339, y + 8, 91, 27),
            activity.label(self.s.prefs.locale),
            Strong,
            13,
            tint,
        );
        let title = if self.s.prefs.mask {
            format!("{} {}", self.t("Chat", "گفتگو", "المحادثة"), idx + 1)
        } else {
            chat.name.clone()
        };
        let shift = if let Some(slot) = slot {
            self.center(
                Rect(30, y + 6, 46, 31),
                &format!("#{}", slot + 1),
                Num,
                14,
                self.p.mint,
            );
            43
        } else {
            0
        };
        self.label(
            Rect(34 + shift, y + 6, 282 - shift, 31),
            &title,
            Strong,
            16,
            self.p.ink,
        );
        let (model, effort) = c.observed(chat);
        let model_label = if activity.active() {
            self.t("Model", "مدل", "النموذج")
        } else {
            self.t("Saved model", "مدل ذخیره‌شده", "النموذج المحفوظ")
        };
        let level_label = if activity.active() {
            self.t("Reasoning", "سطح استدلال", "مستوى الاستدلال")
        } else {
            self.t("Saved effort", "سطح ذخیره‌شده", "المستوى المحفوظ")
        };
        self.label(Rect(34, y + 39, 221, 21), model_label, Body, 13, self.p.sub);
        self.label(
            Rect(267, y + 39, 166, 21),
            level_label,
            Body,
            13,
            self.p.sub,
        );
        let divider = self.r(Rect(252, y + 45, 1, 35));
        self.c.line(
            divider.0,
            divider.1,
            divider.0,
            divider.1 + 35,
            1.,
            self.p.line,
        );
        self.label(
            Rect(34, y + 59, 212, 26),
            if model.is_empty() { "—" } else { model },
            Strong,
            15,
            self.p.ink,
        );
        self.label(
            Rect(267, y + 59, 166, 26),
            level_text(effort, self.s.prefs.locale),
            Strong,
            15,
            self.p.violet,
        );
    }

    fn parameters(&mut self, list: List, sync: &str) {
        let c = &self.s.control;
        let job = c.plan.current();
        let chat = job.and_then(|j| c.catalog.chats.iter().find(|chat| chat.id == j.thread));
        let current = chat.map(|v| c.observed(v)).unwrap_or_default();
        let next = job.map(|j| c.effective(j)).unwrap_or_default();
        let value = |(m, e): (&str, &str)| {
            if list == List::Efforts {
                level_text(e, self.s.prefs.locale).to_owned()
            } else if m.is_empty() {
                "—".to_owned()
            } else {
                m.to_owned()
            }
        };
        let current_label = if chat.is_some_and(|v| c.activity(v).active()) {
            self.t("Current", "فعلی", "الحالي")
        } else {
            self.t("Saved", "ذخیره‌شده", "المحفوظ")
        };
        self.c.rect(Rect(20, 60, 428, 50), 12, self.p.surface);
        for (x, title, text, tint) in [
            (34, current_label, value(current), self.p.ink),
            (
                247,
                self.t("Orbit selection", "انتخاب اوربیت", "اختيار أوربت"),
                value(next),
                self.p.mint,
            ),
        ] {
            self.label(Rect(x, 61, 193, 21), title, Body, 12, self.p.sub);
            self.label(
                Rect(x, 79, 193, 27),
                &text,
                Strong,
                if text.chars().count() > 21 { 13 } else { 15 },
                tint,
            );
        }
        self.c.line(234, 69, 234, 101, 1., self.p.line);
        let default = self.t("Default", "پیش‌فرض", "الافتراضي");
        let mut options = vec![];
        if list == List::Models {
            options.push((
                self.t("Chat default", "پیش‌فرض گفتگو", "إعدادات المحادثة")
                    .to_owned(),
                self.t(
                    "Use the chat’s settings",
                    "استفاده از تنظیمات همین گفتگو",
                    "استخدام إعدادات المحادثة",
                )
                .to_owned(),
                job.is_some_and(|p| p.model.is_empty()),
            ));
            for model in &c.catalog.models {
                let desc = if model.is_default {
                    format!("{default} · {}", model.id)
                } else {
                    model.id.clone()
                };
                options.push((
                    model.name.clone(),
                    desc,
                    job.is_some_and(|p| p.model == model.id),
                ));
            }
        } else if let Some(model) = c.model() {
            for level in &model.efforts {
                let detail = if *level == model.default_effort {
                    format!("{default} · {}", model.name)
                } else {
                    model.name.clone()
                };
                let title = level_text(level, self.s.prefs.locale);
                let detail = if title.eq_ignore_ascii_case(level) {
                    detail
                } else {
                    format!("{}   ·   {detail}", level.to_ascii_uppercase())
                };
                options.push((title.to_owned(), detail, next.1 == level));
            }
        }
        self.center(
            Rect(20, 622, 428, 30),
            sync,
            Body,
            13,
            if c.scan_error.is_some() {
                self.p.warm
            } else {
                self.p.sub
            },
        );
        if options.is_empty() {
            self.center(
                Rect(20, 239, 428, 44),
                self.t(
                    "No levels reported for this model",
                    "سطحی برای این مدل گزارش نشده",
                    "لا توجد مستويات متاحة لهذا النموذج",
                ),
                Strong,
                17,
                self.p.ink,
            );
            self.button(
                Rect(105, 309, 258, 44),
                self.t("Choose a model", "انتخاب مدل", "اختيار النموذج"),
                Action::Choose(List::Models),
                false,
            );
            return;
        }
        let clip = Rect(0, 116, WIDTH, 503);
        self.start_list(clip, options.len() as i32 * 73 - 8);
        for (idx, (title, detail, on)) in options.into_iter().enumerate() {
            let y = clip.1 + idx as i32 * 73 - self.s.scroll.min(self.max);
            if y + 65 <= clip.1 || y >= clip.1 + clip.3 {
                continue;
            }
            let r = Rect(20, y, 428, 65);
            let hot = self.hit(r, Action::Operate(Op::Choose(list, idx)));
            self.c.rect(
                r,
                14,
                if on {
                    self.p.accent_bg
                } else if hot {
                    self.p.raised
                } else {
                    self.p.surface
                },
            );
            let tint = if on { self.p.mint } else { self.p.ink };
            let title_width = if list == List::Models && idx > 0 {
                let n = c.catalog.models[idx - 1].efforts.len();
                let count = if n == 0 { "—".into() } else { n.to_string() };
                let levels = self.t("Levels", "سطح‌ها", "المستويات");
                let badge = Rect(295, y + 9, 99, 24);
                self.c.rect(
                    self.r(badge),
                    11,
                    if on { self.p.surface } else { self.p.raised },
                );
                self.center(
                    badge,
                    &format!("{levels}  {count}"),
                    Strong,
                    13,
                    if on { self.p.mint } else { self.p.sub },
                );
                253
            } else {
                349
            };
            self.label(
                Rect(36, y + 5, title_width, 28),
                &title,
                Strong,
                if title.chars().count() > 23 { 14 } else { 16 },
                tint,
            );
            self.label(Rect(36, y + 31, 364, 27), &detail, Body, 13, self.p.sub);
            let ring = self.r(Rect(402, y + 23, 18, 18));
            self.c.arc(
                ring.cx(),
                ring.cy(),
                8,
                0.,
                360.,
                1.6,
                if on { tint } else { self.p.dim },
            );
            if on {
                self.c.dot(ring.cx(), ring.cy(), 4, tint)
            }
        }
        self.end_list(clip);
    }
}

fn level_text(s: &str, l: Locale) -> &str {
    if s.is_empty() {
        "—"
    } else {
        effort_label(s, l)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn active_picker_preserves_indices_and_scrolls_future_levels() {
        let _rt = Runtime::start().unwrap();
        let mut s = State::new(true);
        let canvas = Canvas::new(WIDTH, HEIGHT, 1.).unwrap();
        let steps = [
            "none",
            "minimal",
            "low",
            "medium",
            "high",
            "xhigh",
            "test-a",
            "test-b",
            "test-c",
            "test-future",
        ];
        s.control.catalog.models = vec![crate::sessions::Model {
            id: "sample".into(),
            name: "Example model".into(),
            efforts: steps.iter().map(|s| s.to_string()).collect(),
            default_effort: "medium".into(),
            is_default: true,
        }];
        s.control.catalog.chats = [
            ("Launch notes", Activity::Completed, "high"),
            ("Build preview", Activity::Running, "xhigh"),
            ("Design review", Activity::Waiting, "medium"),
            ("Settings page", Activity::Idle, "low"),
            ("Preview changes", Activity::LikelyRunning, "persistent"),
            ("Mobile layout", Activity::Interrupted, "high"),
            ("Test project", Activity::Unknown, ""),
        ]
        .into_iter()
        .enumerate()
        .map(|(n, (title, activity, level))| Chat {
            id: format!("test-{n}"),
            name: title.into(),
            model: "sample".into(),
            effort: level.into(),
            activity,
            updated: now() - n as i64 * 200,
        })
        .collect();
        s.control.apply(Op::Choose(List::Threads, 0)).unwrap();
        s.control.apply(Op::Choose(List::Models, 1)).unwrap();
        for locale in Locale::ALL {
            s.prefs.locale = locale;
            let x = |v| if locale.rtl() { WIDTH - v } else { v };
            s.go(Page::Choices(List::Threads));
            s.active_filter = false;
            s.render(&canvas, HEIGHT);
            assert_eq!(s.at(x(330), 87), Some(Action::ActiveFilter(true)));
            assert_eq!(
                s.at(x(130), 185),
                Some(Action::Operate(Op::Choose(List::Threads, 1)))
            );
            if let Some(dir) = std::env::var_os("ORBIT_PREVIEWS") {
                canvas
                    .save(&std::path::PathBuf::from(dir).join(format!("activity-{locale:?}.png")))
                    .unwrap();
            }
            s.active_filter = true;
            s.render(&canvas, HEIGHT);
            assert_eq!(
                s.at(x(130), 286),
                Some(Action::Operate(Op::Choose(List::Threads, 2)))
            );
            assert_eq!(
                s.at(x(130), 387),
                Some(Action::Operate(Op::Choose(List::Threads, 4)))
            );
            assert_eq!(s.at(x(130), 488), None);
            s.go(Page::Choices(List::Models));
            s.render(&canvas, HEIGHT);
            assert_eq!(
                s.at(x(130), 148),
                Some(Action::Operate(Op::Choose(List::Models, 0)))
            );
            assert_eq!(
                s.at(x(130), 221),
                Some(Action::Operate(Op::Choose(List::Models, 1)))
            );
            s.go(Page::Choices(List::Efforts));
            s.render(&canvas, HEIGHT);
            assert!(s.scroll_max > 0);
            assert_eq!(
                s.at(x(130), 148),
                Some(Action::Operate(Op::Choose(List::Efforts, 0)))
            );
            s.scroll = s.scroll_max;
            s.render(&canvas, HEIGHT);
            assert_eq!(s.at(x(130), 100), None);
            assert_eq!(
                s.at(x(130), 586),
                Some(Action::Operate(Op::Choose(List::Efforts, steps.len() - 1)))
            );
        }
    }
}
