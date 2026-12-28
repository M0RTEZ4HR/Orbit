//! Secret-free UI channel. Only this worker may open the vault or spawn provider CLIs.
use crate::{
    cli, desktop,
    model::*,
    store::{Locations, Vault},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
};

#[derive(Clone)]
pub enum Task {
    Load,
    Refresh(Scope),
    Login(Provider),
    Current(Provider),
    Import,
    Switch(u64),
    Auto(crate::rotation::Mode),
    Remove(u64),
    Note(u64, String),
    Reorder(u64, bool),
    Prefs(Prefs),
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Scope {
    All,
    Provider(Provider),
    One(u64),
}
impl Scope {
    pub fn includes(self, c: &Card) -> bool {
        match self {
            Self::All => true,
            Self::Provider(p) => c.provider == p,
            Self::One(id) => c.id == id,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Notice {
    Ready,
    Saved,
    Switched,
    Removed,
    Refreshed,
    Refreshing,
    Imported(usize, usize),
    Waiting,
    Opening,
    Failed(Error),
    Reopen,
    Progress(usize, usize),
    Browser,
    Working,
    Demo,
}
pub struct Report {
    pub cards: Vec<Card>,
    pub prefs: Prefs,
    pub status: Notice,
    pub done: bool,
    pub selected: Option<u64>,
}
pub struct Worker {
    sender: Sender<Task>,
    pub reports: Receiver<Report>,
    cancelled: Arc<AtomicBool>,
}
impl Worker {
    pub fn start() -> Self {
        let (sender, requests) = mpsc::channel();
        let (updates, reports) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel = cancelled.clone();
        thread::spawn(move || {
            let mut engine = Engine {
                vault: None,
                updates,
                cancel,
                issues: vec![],
                selected: None,
            };
            while let Ok(task) = requests.recv() {
                engine.selected = None;
                let status = engine.perform(task).unwrap_or_else(Notice::Failed);
                engine.post(status, true);
            }
        });
        Self {
            sender,
            reports,
            cancelled,
        }
    }
    pub fn send(&self, task: Task) -> bool {
        self.cancelled.store(false, Ordering::Release);
        self.sender.send(task).is_ok()
    }
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

struct Engine {
    vault: Option<Vault>,
    updates: Sender<Report>,
    cancel: Arc<AtomicBool>,
    issues: Vec<(u64, Error)>,
    selected: Option<u64>,
}
impl Engine {
    fn post(&self, status: Notice, done: bool) {
        let mut cards = self.vault.as_ref().map(Vault::cards).unwrap_or_default();
        for c in &mut cards {
            c.issue = self
                .issues
                .iter()
                .find(|(id, _)| *id == c.id)
                .map(|(_, e)| *e);
        }
        let prefs = self.vault.as_ref().map(Vault::prefs).unwrap_or_default();
        let _ = self.updates.send(Report {
            cards,
            prefs,
            status,
            done,
            selected: self.selected,
        });
    }
    fn perform(&mut self, task: Task) -> Result<Notice> {
        if self.vault.is_none() {
            self.vault = Some(Vault::open(Locations::system()?)?);
        }
        let mut expected_source = None;
        let task = if let Task::Auto(mode) = task {
            // Never rotate from the cached readings loaded at startup.
            let before = self
                .vault
                .as_ref()
                .ok_or(Error::Storage)?
                .active_id(Provider::Codex)?
                .ok_or(Error::Missing)?;
            let result = self.perform(Task::Refresh(Scope::Provider(Provider::Codex)));
            if self.cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            let mut cards = self.vault.as_ref().ok_or(Error::Storage)?.cards();
            for c in &mut cards {
                c.issue = self
                    .issues
                    .iter()
                    .find(|(i, _)| *i == c.id)
                    .map(|(_, e)| *e);
            }
            if result == Err(Error::Cancelled) || (result.is_err() && self.issues.is_empty()) {
                return result;
            }
            let Some((source, id)) = crate::rotation::choose(&cards, mode, now()) else {
                return result;
            };
            if source != before {
                return Err(Error::Conflict);
            }
            expected_source = Some(source);
            Task::Switch(id)
        } else {
            task
        };
        let db = self.vault.as_mut().ok_or(Error::Storage)?;
        match task {
            Task::Auto(_) => return Err(Error::Invalid),
            Task::Load => return Ok(Notice::Ready),
            Task::Prefs(prefs) => {
                db.set_prefs(prefs)?;
                return Ok(Notice::Ready);
            }
            Task::Import => {
                let (good, skip) = db.import_previous()?;
                return Ok(Notice::Imported(good, skip));
            }
            Task::Remove(id) => {
                db.remove(id)?;
                return Ok(Notice::Removed);
            }
            Task::Reorder(id, down) => db.reorder(id, down)?,
            Task::Note(id, text) => db.note(id, &text)?,
            Task::Current(p) => {
                self.selected = Some(db.current(p)?);
            }
            Task::Login(p) => {
                let raw = cli::login(&db.paths.root, p, &self.cancel)?;
                self.selected = Some(db.register(p, raw)?);
            }
            Task::Switch(id) => {
                let provider = db.provider(id)?;
                if self.cancel.load(Ordering::Acquire) {
                    return Err(Error::Cancelled);
                }
                let status = if provider == Provider::Codex {
                    let updates = &self.updates;
                    let cards = db.cards();
                    let prefs = db.prefs();
                    let desktop = desktop::Desktop::for_switch(expected_source);
                    desktop.switch(db, id, &self.cancel, |status| {
                        let _ = updates.send(Report {
                            cards: cards.clone(),
                            prefs,
                            status,
                            done: false,
                            selected: Some(id),
                        });
                    })?
                } else {
                    db.switch(id)?;
                    Notice::Switched
                };
                self.selected = Some(id);
                self.issues.retain(|(i, _)| *i != id);
                return Ok(status);
            }
            Task::Refresh(which) => {
                let mut cards = db.cards();
                cards.retain(|c| which.includes(c));
                if cards.is_empty() {
                    return Err(Error::Missing);
                }
                cards.sort_by_key(|c| !c.active);
                let mut problem = None;
                for (i, c) in cards.iter().enumerate() {
                    if self.cancel.load(Ordering::Acquire) {
                        return Err(Error::Cancelled);
                    }
                    self.post(Notice::Progress(i + 1, cards.len()), false);
                    self.issues.retain(|(id, _)| *id != c.id);
                    if let Err(e) = self
                        .vault
                        .as_mut()
                        .ok_or(Error::Storage)?
                        .poll(c.id, &self.cancel)
                    {
                        if e == Error::Cancelled {
                            return Err(e);
                        }
                        problem = Some(e);
                        self.issues.push((c.id, e));
                    }
                }
                return Ok(problem.map_or(Notice::Refreshed, Notice::Failed));
            }
        }
        if let Some(id) = self.selected {
            self.issues.retain(|(i, _)| *i != id)
        }
        Ok(Notice::Saved)
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires the isolated quota fixture"]
fn offline_transport_automatic_switch() {
    use crate::{credential::fixture, platform::Scratch, rotation::Mode};
    let cli = std::env::var_os("CODEX_CLI_PATH").unwrap();
    assert_eq!(
        std::path::Path::new(&cli).file_name().unwrap(),
        "orbit-fixture.exe"
    );
    let temp = Scratch::new(&std::env::temp_dir()).unwrap();
    let mut vault = Vault::open(Locations::isolated(&temp.0)).unwrap();
    let p = Provider::Codex;
    let empty = vault.register(p, fixture("empty")).unwrap();
    let next = vault.register(p, fixture("next")).unwrap();
    let best = vault.register(p, fixture("best")).unwrap();
    vault.switch(empty).unwrap();
    let (updates, _) = mpsc::channel();
    let mut e = Engine {
        vault: Some(vault),
        updates,
        cancel: Arc::default(),
        issues: vec![],
        selected: None,
    };
    for (mode, want) in [(Mode::Loop, next), (Mode::Best, best)] {
        assert_eq!(e.perform(Task::Auto(mode)), Ok(Notice::Switched));
        assert_eq!(e.vault.as_ref().unwrap().active_id(p), Ok(Some(want)));
        assert_eq!(e.perform(Task::Auto(mode)), Ok(Notice::Refreshed));
        assert_eq!(e.vault.as_ref().unwrap().active_id(p), Ok(Some(want)));
        e.vault.as_mut().unwrap().switch(empty).unwrap();
    }
}

pub fn demo_cards(at: i64) -> Vec<Card> {
    let mut cards: Vec<Card> = [
        ("Personal", "personal", "pro", 78, 54, 13152, 253224),
        ("Studio North", "studio", "team", 92, 81, 7354, 471852),
        ("Sandbox", "sandbox", "plus", 34, 16, 3141, 178900),
        ("Research", "lab", "plus", 8, 65, 588, 352268),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (name, email, plan, a, b, t, u))| Card {
        id: i as u64 + 1,
        provider: Provider::Codex,
        identity: Identity {
            email: format!("{email}@example.com"),
            workspace: format!("workspace-{}", i + 1),
            name: name.into(),
            plan: plan.into(),
            until: Some(at + 1600000),
            checked: Some(at - 300),
            ..Default::default()
        },
        active: i == 0,
        usage: Usage {
            checked: at - 16,
            credits: Some(2),
            groups: vec![Group {
                name: String::new(),
                short: Some(Window {
                    left: a,
                    reset: Some(at + t),
                }),
                week: Some(Window {
                    left: b,
                    reset: Some(at + u),
                }),
            }],
            ..Default::default()
        },
        last_used: Some(at - i as i64 * 100000 - 1100),
        ..Default::default()
    })
    .collect();
    for i in 0..2 {
        let mut example = cards[i + 1].clone();
        example.id = 10 + i as u64;
        example.active = i == 0;
        example.provider = Provider::Antigravity;
        example.identity.plan.clear();
        example.identity.until = None;
        example.usage.credits = None;
        example.usage.groups[0].name = "Gemini".into();
        let mut second = cards[i].usage.groups[0].clone();
        second.name = "Claude".into();
        example.usage.groups.push(second);
        cards.push(example);
    }
    cards
}
