//! Each edit is first saved with its chat. Only a receipt from the target
//! server may promote an edit to an applied setting.
use super::*;
use crate::sessions::{Adjustment, Receipt};
use std::time::{Duration, Instant};

struct Write {
    cancel: Arc<AtomicBool>,
    result: Receiver<Receipt>,
    external: bool,
}
impl Drop for Write {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release)
    }
}
#[derive(Default)]
pub(super) struct Live {
    pub(super) requests: Option<mpsc::Sender<Adjustment>>,
    serial: u64,
    pub(super) pending: Option<u64>,
    applied: bool,
    saved: bool,
    persisted: bool,
    external: Option<(String, Adjustment)>,
    pub(super) reply_to: Option<i64>,
    scheduled: Option<(String, Adjustment, bool, Instant)>,
    worker: Option<Write>,
}
impl Live {
    pub(super) fn owner(tx: mpsc::Sender<Adjustment>) -> Self {
        Self {
            requests: Some(tx),
            ..Default::default()
        }
    }
}
impl Control {
    pub fn settings_busy(&self) -> bool {
        self.live.worker.is_some() || self.live.scheduled.is_some()
    }
    pub fn live_applied(&self) -> bool {
        self.live.persisted
            || self.live.external.is_some()
            || self.live.applied && self.phase == Phase::Running
    }
    pub fn live_label(&self, l: Locale) -> &'static str {
        if self.live.pending.is_some() {
            l.pick(
                "Applying in Codex…",
                "در حال اعمال در کدکس…",
                "جارٍ التطبيق في كودكس…",
            )
        } else if self.live.persisted {
            l.pick("Saved in Codex", "در کدکس ذخیره شد", "حُفظ في كودكس")
        } else if self.live_applied() {
            l.pick(
                "Applied to remaining steps",
                "برای مراحل بعدی اعمال شد",
                "طُبّق على الخطوات المتبقية",
            )
        } else if self.live.saved {
            l.pick(
                "Saved for next Orbit turn",
                "برای نوبت بعدی اوربیت ذخیره شد",
                "حُفظ لدور أوربت التالي",
            )
        } else if self.running.is_some() && self.phase == Phase::Running {
            l.pick("Live control", "کنترل زنده", "تحكّم مباشر")
        } else {
            l.pick(
                "Live when supported",
                "اعمال آنی در صورت پشتیبانی",
                "تطبيق مباشر عند توفّر الدعم",
            )
        }
    }
    pub(super) fn observed_override(&self, c: &sessions::Chat) -> Option<(&str, &str)> {
        self.live
            .external
            .as_ref()
            .filter(|(id, _)| id == &c.id && self.activity(c).active())
            .map(|(_, a)| (a.model.as_str(), a.effort.as_str()))
    }
    pub(super) fn check_setting(&mut self) {
        if let Some(j) = self.plan.current() {
            if !self.chat(j).is_some_and(|c| self.activity(c).active()) {
                self.live.external = None
            }
            if !self
                .chat(j)
                .is_some_and(|c| c.model == j.model && c.effort == j.effort)
            {
                self.live.persisted = false
            }
        }
    }
    fn queue_adjustment(&mut self) {
        self.live.applied = false;
        self.live.persisted = false;
        self.live.external = None;
        self.live.saved = true;
        self.live.reply_to = None;
        self.live.pending = None;
        self.live.scheduled = None;
        let Some(job) = self.plan.current() else {
            return;
        };
        let (model, effort) = self.effective(job);
        if model.is_empty()
            || effort.is_empty()
            || !self
                .model()
                .is_some_and(|m| m.efforts.iter().any(|e| e == effort))
        {
            return;
        }
        let serial = self.live.serial.wrapping_add(1);
        let change = Adjustment {
            serial,
            model: model.into(),
            effort: effort.into(),
        };
        self.live.serial = serial;
        if let Some(tx) = &self.live.requests {
            if matches!(self.phase, Phase::Starting | Phase::Running)
                && self
                    .running
                    .as_ref()
                    .is_some_and(|r| r.thread == job.thread)
                && tx.send(change).is_ok()
            {
                self.live.pending = Some(serial)
            }
            return;
        }
        // Never attach to a thread inferred to be active via a new writer.
        if self.demo || self.running.is_some() || self.stale() {
            return;
        }
        let Some(c) = self.chat(job) else { return };
        let activity = self.activity(c);
        let external = activity.active();
        if external && !sessions::endpoint_available() {
            return;
        }
        let thread = job.thread.clone();
        self.live.pending = Some(serial);
        self.live.scheduled = Some((thread, change, external, Instant::now()));
    }
    pub(super) fn choose_settings(&mut self, op: Op) {
        match op {
            Op::Choose(List::Models, 0) => {
                // Clearing a saved override must not disconnect an ongoing turn.
                // Keep sequence numbers unique so an older receipt cannot confirm
                // a subsequent selection.
                self.live = Live {
                    requests: self.live.requests.take(),
                    serial: self.live.serial,
                    ..Live::default()
                };
            }
            Op::Choose(List::Efforts | List::Models, _) => self.queue_adjustment(),
            Op::Choose(List::Threads, _) | Op::Clear => self.live = Live::default(),
            _ => {}
        }
    }
    pub(super) fn poll_settings(&mut self) {
        if let Some(worker) = &self.live.worker {
            let external = worker.external;
            let receipt = match worker.result.try_recv() {
                Ok(r) => Some(r),
                Err(mpsc::TryRecvError::Disconnected) => None,
                Err(mpsc::TryRecvError::Empty) => return,
            };
            self.live.worker = None;
            if self.live.scheduled.is_none() {
                self.live.pending = None;
                if let Some(r) = receipt
                    && r.applied
                    && r.change.serial == self.live.serial
                    && let Some(j) = self.plan.current()
                {
                    if external {
                        self.live.external = Some((j.thread.clone(), r.change));
                    } else {
                        if let Some(c) = self.catalog.chats.iter_mut().find(|c| c.id == j.thread) {
                            c.model = r.change.model;
                            c.effort = r.change.effort;
                        }
                        self.live.persisted = true;
                        self.scan = None;
                        self.attempt = 0;
                    }
                }
                self.complete_live_reply();
            }
        }
        if self
            .live
            .scheduled
            .as_ref()
            .is_some_and(|(_, _, _, at)| at.elapsed() >= Duration::from_millis(160))
            && let Some((id, change, external, _)) = self.live.scheduled.take()
        {
            let (tx, result) = mpsc::channel();
            let cancel = Arc::new(AtomicBool::new(false));
            self.live.worker = Some(Write {
                cancel: cancel.clone(),
                result,
                external,
            });
            thread::spawn(move || {
                let apply = if external {
                    sessions::configure_external
                } else {
                    sessions::configure_idle
                };
                let applied = apply(&id, &change, &cancel).is_ok();
                let _ = tx.send(Receipt { change, applied });
            });
        }
    }
    pub(super) fn accept_receipt(&mut self, receipt: Receipt) {
        if self.phase != Phase::Running {
            return;
        }
        if receipt.applied
            && let Some(job) = &mut self.running
        {
            job.model = receipt.change.model;
            job.effort = receipt.change.effort;
        }
        if self.live.pending != Some(receipt.change.serial) {
            return;
        }
        self.live.applied = receipt.applied;
        self.live.pending = None;
        self.complete_live_reply();
    }
    pub(super) fn complete_live_reply(&mut self) {
        if let Some(id) = self.live.reply_to.take() {
            self.reply_current(id)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn last_choice_wins_and_only_acknowledged_values_are_reported() {
        let mut c = Control::new(true);
        c.apply(Op::Choose(List::Threads, 1)).unwrap();
        let (tx, rx) = mpsc::channel();
        c.live = Live::owner(tx);
        c.running = Some(c.plan.current().unwrap().clone());
        c.phase = Phase::Running;
        c.apply(Op::Choose(List::Efforts, 5)).unwrap();
        c.apply(Op::Choose(List::Efforts, 6)).unwrap();
        let first = rx.try_recv().unwrap();
        let second = rx.try_recv().unwrap();
        assert_eq!(first.effort, "ultra");
        assert_eq!(second.effort, "persistent");
        assert!(!c.live_applied());
        c.accept_receipt(Receipt {
            change: first,
            applied: true,
        });
        assert_eq!(c.observed(&c.catalog.chats[1]).1, "ultra");
        assert!(!c.live_applied());
        c.accept_receipt(Receipt {
            change: second,
            applied: true,
        });
        assert!(c.live_applied());
        assert_eq!(c.observed(&c.catalog.chats[1]).1, "persistent");
        c.apply(Op::Choose(List::Efforts, 2)).unwrap();
        c.accept_receipt(Receipt {
            change: rx.try_recv().unwrap(),
            applied: false,
        });
        assert!(!c.live_applied());
        assert_eq!(c.observed(&c.catalog.chats[1]).1, "persistent");
        assert_eq!(c.effective(c.plan.current().unwrap()).1, "high");
        assert!(c.live_label(Locale::En).contains("next Orbit turn"));
    }
    #[test]
    fn chat_defaults_preserve_the_running_channel_and_receipt_order() {
        let mut c = Control::new(true);
        c.apply(Op::Choose(List::Threads, 1)).unwrap();
        let (tx, rx) = mpsc::channel();
        c.live = Live::owner(tx);
        c.running = Some(c.plan.current().unwrap().clone());
        c.phase = Phase::Running;
        c.apply(Op::Choose(List::Efforts, 0)).unwrap();
        let earlier = rx.try_recv().unwrap();
        c.remote(Command::Model(String::new()), false).unwrap();
        assert!(c.live.pending.is_none());
        assert!(c.plan.current().unwrap().model.is_empty());
        c.remote(Command::Effort("persistent".into()), false)
            .unwrap();
        let current = rx.try_recv().unwrap();
        assert!(current.serial > earlier.serial);
        c.accept_receipt(Receipt {
            change: earlier,
            applied: true,
        });
        assert!(!c.live_applied());
        assert_eq!(c.live.pending, Some(current.serial));
        c.accept_receipt(Receipt {
            change: current,
            applied: true,
        });
        assert!(c.live_applied());
        assert_eq!(c.observed(&c.catalog.chats[1]).1, "persistent");
    }
    #[test]
    fn idle_ack_is_checked_and_scoped_to_one_chat() {
        let mut c = Control::new(true);
        c.apply(Op::Choose(List::Threads, 0)).unwrap();
        c.apply(Op::Choose(List::Efforts, 4)).unwrap();
        assert!(!c.settings_busy());
        let (tx, result) = mpsc::channel();
        c.live.worker = Some(Write {
            cancel: Arc::default(),
            result,
            external: false,
        });
        assert!(c.apply(Op::Start).is_err());
        assert!(c.apply(Op::Choose(List::Threads, 1)).is_err());
        tx.send(Receipt {
            change: Adjustment {
                serial: c.live.serial,
                model: "sample".into(),
                effort: "max".into(),
            },
            applied: true,
        })
        .unwrap();
        c.poll_settings();
        assert!(c.live_applied());
        assert_eq!(c.live_label(Locale::En), "Saved in Codex");
        assert_eq!(c.catalog.chats[0].effort, "max");
        assert_eq!(c.catalog.chats[1].effort, "high");
        c.apply(Op::Choose(List::Threads, 1)).unwrap();
        assert!(!c.live_applied());
    }
}
