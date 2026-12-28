//! Keep account rotation and the turn worker independent of the read-only picker.
use super::*;
use crate::sessions::{Activity, Chat, Model};

pub(super) struct Scan {
    pub(super) cancel: Arc<AtomicBool>,
    reply: Receiver<Result<Catalog>>,
}
impl Drop for Scan {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
impl Activity {
    pub fn label(self, l: Locale) -> &'static str {
        match self {
            Self::Running => l.pick("Running", "در حال اجرا", "قيد التنفيذ"),
            Self::LikelyRunning => l.pick("Likely active", "احتمالاً فعال", "نشطة غالبًا"),
            Self::Waiting => l.pick("Waiting", "در انتظار", "بانتظارك"),
            Self::Idle => l.pick("Idle", "آماده", "خامل"),
            Self::Completed => l.pick("Completed", "پایان یافته", "مكتمل"),
            Self::Interrupted => l.pick("Stopped", "متوقف", "متوقف"),
            Self::Failed => l.pick("Failed", "ناموفق", "فشل"),
            Self::Unknown => l.pick("Unknown", "نامشخص", "غير معروف"),
        }
    }
}
impl Control {
    pub fn scanning(&self) -> bool {
        self.scan.is_some()
    }
    pub fn stale(&self) -> bool {
        !self.demo && (self.scan_error.is_some() || now().saturating_sub(self.last_sync) > 65)
    }
    pub fn sync_if_due(&mut self, visible: bool) {
        let t = now();
        if self.demo || self.scanning() || !(visible || self.bot_enabled()) {
            return;
        }
        let delay = if self.scan_error.is_some() {
            30
        } else if visible {
            12
        } else {
            45
        };
        if t >= self.attempt + delay {
            self.discover();
        }
    }
    pub(super) fn discover(&mut self) {
        if self.demo || self.scanning() {
            return;
        }
        let (tx, reply) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.attempt = now();
        self.scan = Some(Scan {
            cancel: cancel.clone(),
            reply,
        });
        thread::spawn(move || {
            let _ = tx.send(sessions::discover(&cancel));
        });
    }
    pub fn invalidate(&mut self) {
        if self.demo {
            return;
        }
        self.invalidate_menu();
        self.scan = None;
        self.live = live::Live::default();
        self.attempt = 0;
        self.last_sync = 0;
        self.catalog = Catalog::default();
        self.revision = self.revision.wrapping_add(1);
    }
    pub(super) fn collect_scan(&mut self) {
        let Some(scan) = &self.scan else { return };
        let result = match scan.reply.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err(Error::NoCli),
        };
        self.scan = None;
        self.attempt = now();
        self.revision = self.revision.wrapping_add(1);
        match result {
            Ok(mut catalog) => {
                if let Some(job) = &self.running
                    && !catalog.chats.iter().any(|c| c.id == job.thread)
                    && let Some(c) = self.chat(job)
                {
                    catalog.chats.insert(0, c.clone())
                }
                if let Some(j) = self.plan.current() {
                    let next = catalog.chats.iter().find(|c| c.id == j.thread);
                    if self.chat(j).map(|c| (&c.model, &c.effort))
                        != next.map(|c| (&c.model, &c.effort))
                        && !self.notify_refresh
                        && self.live.reply_to.is_none()
                    {
                        self.invalidate_menu();
                    }
                }
                self.catalog = catalog;
                self.last_sync = now();
                self.scan_error = None;
                self.check_setting();
                if self.notify_refresh {
                    self.tell_dashboard(self.locale.pick(
                        "Chats and models updated.",
                        "گفتگوها و مدل‌ها به‌روز شدند.",
                        "تم تحديث المحادثات والنماذج.",
                    ));
                }
            }
            Err(e) => {
                self.scan_error = Some(e);
                if self.notify_refresh {
                    self.tell_dashboard(self.locale.pick(
                        "Refresh failed. Check Codex on this PC.",
                        "به‌روزرسانی ناموفق بود. کدکس را در رایانه بررسی کنید.",
                        "تعذّر التحديث. تحقّق من كودكس على الكمبيوتر.",
                    ));
                }
            }
        }
        self.notify_refresh = false;
    }
    pub fn chat(&self, job: &Project) -> Option<&Chat> {
        self.catalog.chats.iter().find(|c| c.id == job.thread)
    }
    pub fn activity(&self, c: &Chat) -> Activity {
        if self.running.as_ref().is_some_and(|j| j.thread == c.id) && self.phase == Phase::Running {
            return Activity::Running;
        }
        if self.stale() {
            return Activity::Unknown;
        }
        c.activity
    }
    pub fn observed<'a>(&'a self, c: &'a Chat) -> (&'a str, &'a str) {
        if let Some(j) = &self.running
            && j.thread == c.id
            && self.phase == Phase::Running
        {
            return (
                if j.model.is_empty() {
                    &c.model
                } else {
                    &j.model
                },
                if j.effort.is_empty() {
                    &c.effort
                } else {
                    &j.effort
                },
            );
        }
        self.observed_override(c).unwrap_or((&c.model, &c.effort))
    }
    fn resolve_model(&self, j: &Project) -> Option<&Model> {
        let configured = self.chat(j).map_or("", |c| c.model.as_str());
        let id = if j.model.is_empty() {
            configured
        } else {
            &j.model
        };
        if id.is_empty() {
            self.catalog.models.iter().find(|m| m.is_default)
        } else {
            self.catalog.models.iter().find(|m| m.id == id)
        }
    }
    pub fn model(&self) -> Option<&Model> {
        self.resolve_model(self.plan.current()?)
    }
    pub fn effective<'a>(&'a self, j: &'a Project) -> (&'a str, &'a str) {
        let m = self.resolve_model(j);
        let chat = self.chat(j);
        let model = m.map(|m| m.id.as_str()).unwrap_or_else(|| {
            if j.model.is_empty() {
                chat.map_or("", |c| c.model.as_str())
            } else {
                &j.model
            }
        });
        let mut effort = j.effort.as_str();
        if effort.is_empty() && j.model.is_empty() {
            effort = chat.map_or("", |c| c.effort.as_str())
        }
        if effort.is_empty() {
            effort = m.map_or("", |m| m.default_effort.as_str())
        }
        (model, effort)
    }
}
