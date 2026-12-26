//! Single-writer encrypted vault. The active identity comes from the provider, never a saved index.
use crate::{
    credential::{self, MAX, parse, txt},
    model::*,
    platform as os,
};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

const CAP: usize = 16 * 1024 * 1024;
#[derive(Clone)]
pub struct Locations {
    pub root: PathBuf,
    pub codex: PathBuf,
    pub agy: PathBuf,
    pub keyring: bool,
    pub old: PathBuf,
}
fn variable(key: &str) -> Option<PathBuf> {
    env::var_os(key)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}
impl Locations {
    pub fn system() -> Result<Self> {
        let user = variable("USERPROFILE").ok_or(Error::Storage)?;
        let local = variable("LOCALAPPDATA").ok_or(Error::Storage)?;
        let agy = variable("ANTIGRAVITY_HOME");
        Ok(Self {
            root: local.join("Codex Orbit"),
            codex: variable("CODEX_HOME").unwrap_or_else(|| user.join(".codex")),
            keyring: agy.is_none(),
            agy: agy.unwrap_or_else(|| user.join(".gemini/antigravity-cli")),
            old: variable("CODEX_SWITCHER_DATA_HOME")
                .unwrap_or_else(|| local.join("Codex Account Switcher")),
        })
    }
    pub fn isolated(dir: &Path) -> Self {
        Self {
            root: dir.join("private"),
            codex: dir.join("codex"),
            agy: dir.join("agy"),
            keyring: false,
            old: dir.join("legacy"),
        }
    }
    fn vault(&self) -> PathBuf {
        self.root.join("profiles.vault")
    }
    fn path(&self, p: Provider) -> PathBuf {
        (if p == Provider::Codex {
            &self.codex
        } else {
            &self.agy
        })
        .join(p.filename())
    }
    fn capture(&self, p: Provider) -> Result<Live> {
        let file = os::read(&self.path(p), MAX)?;
        let key = if p == Provider::Antigravity && self.keyring {
            os::keyring_read()?
        } else {
            None
        };
        Ok(Live { file, key })
    }
    fn install(&self, p: Provider, previous: &Live, target: &Live) -> Result<()> {
        if &self.capture(p)? != previous {
            return Err(Error::Conflict);
        }
        if previous.file != target.file {
            let path = self.path(p);
            if let Some(bytes) = &target.file {
                os::atomic(&path, bytes)?
            } else {
                os::check(&path)?;
                fs::remove_file(path)?
            }
        }
        if previous.key != target.key
            && let Err(e) = os::keyring_write(target.key.as_deref())
        {
            let partial = Live {
                file: target.file.clone(),
                key: previous.key.clone(),
            };
            if self.install(p, &partial, previous).is_err() {
                return Err(Error::Recovery);
            }
            return Err(e);
        }
        Ok(())
    }
}

#[derive(PartialEq)]
struct Live {
    file: Option<Vec<u8>>,
    key: Option<Vec<u8>>,
}
impl Live {
    fn bytes(&self) -> Result<Option<Vec<u8>>> {
        if let Some(raw) = self.key.clone() {
            return credential::decode_keyring(raw).map(Some);
        }
        Ok(self.file.clone())
    }
    fn identity(&self, p: Provider) -> Result<Option<Identity>> {
        let id = self.bytes()?.map(|b| parse(p, &b)).transpose()?;
        if self.key.is_some()
            && let Some(file) = &self.file
        {
            let fallback = parse(p, file)?;
            if !id.as_ref().is_some_and(|i| i.same(&fallback)) {
                return Err(Error::Conflict);
            }
        }
        Ok(id)
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    id: u64,
    provider: Provider,
    identity: Identity,
    raw: String,
    note: String,
    usage: Usage,
    last_used: Option<i64>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Data {
    version: u32,
    sequence: u64,
    prefs: Prefs,
    entries: Vec<Entry>,
}
impl Default for Data {
    fn default() -> Self {
        Self {
            version: 1,
            sequence: 0,
            prefs: Prefs::default(),
            entries: vec![],
        }
    }
}
impl Data {
    fn idx(&self, id: u64) -> Result<usize> {
        self.entries
            .iter()
            .position(|e| e.id == id)
            .ok_or(Error::Missing)
    }
    fn find(&self, p: Provider, identity: &Identity) -> Option<usize> {
        self.entries
            .iter()
            .position(|r| r.provider == p && r.identity.same(identity))
    }
    fn register(
        &mut self,
        p: Provider,
        bytes: Vec<u8>,
        note: String,
        replace: bool,
    ) -> Result<u64> {
        let identity = parse(p, &bytes)?;
        let raw = String::from_utf8(bytes).map_err(|_| Error::Invalid)?;
        let current = self.find(p, &identity);
        if current.is_some() && !replace {
            return Err(Error::Conflict);
        }
        // Two workspace snapshots sharing a rotating refresh token would invalidate each other.
        if p == Provider::Codex
            && let Some(key) = credential::refresh(&raw)
            && self.entries.iter().enumerate().any(|(i, e)| {
                e.provider == p
                    && current != Some(i)
                    && credential::refresh(&e.raw).as_deref() == Some(key.as_str())
            })
        {
            return Err(Error::Conflict);
        }
        if let Some(i) = current {
            let e = &mut self.entries[i];
            e.raw = raw;
            e.identity = identity;
            return Ok(e.id);
        }
        if self.entries.len() >= 128 {
            return Err(Error::Storage);
        }
        self.sequence = self.sequence.checked_add(1).ok_or(Error::Storage)?;
        self.entries.push(Entry {
            id: self.sequence,
            provider: p,
            raw,
            identity,
            note,
            usage: Usage::default(),
            last_used: None,
        });
        Ok(self.sequence)
    }
}

pub struct Vault {
    pub paths: Locations,
    data: Data,
}
impl Vault {
    pub fn open(paths: Locations) -> Result<Self> {
        os::private_dir(&paths.root)?;
        let data = if let Some(cipher) = os::read(&paths.vault(), CAP)? {
            let clear = os::protect(&cipher, false)?;
            let db: Data = serde_json::from_slice(&clear).map_err(|_| Error::Invalid)?;
            if db.version != 1 || db.entries.len() > 128 {
                return Err(Error::Unsupported);
            }
            for e in &db.entries {
                if !e.identity.same(&parse(e.provider, e.raw.as_bytes())?) {
                    return Err(Error::Mismatch);
                }
            }
            db
        } else {
            Data::default()
        };
        Ok(Self { paths, data })
    }

    fn commit(&mut self, next: Data) -> Result<()> {
        let bytes = serde_json::to_vec(&next).map_err(|_| Error::Storage)?;
        let cipher = os::protect(&bytes, true)?;
        if cipher.len() > CAP {
            return Err(Error::Storage);
        }
        os::atomic(&self.paths.vault(), &cipher)?;
        self.data = next;
        Ok(())
    }

    pub fn cards(&self) -> Vec<Card> {
        let active = |p| {
            if self.data.entries.iter().any(|r| r.provider == p) {
                self.paths
                    .capture(p)
                    .and_then(|s| s.identity(p))
                    .ok()
                    .flatten()
            } else {
                None
            }
        };
        let codex = active(Provider::Codex);
        let agy = active(Provider::Antigravity);
        self.data
            .entries
            .iter()
            .map(|e| {
                let live = if e.provider == Provider::Codex {
                    &codex
                } else {
                    &agy
                };
                Card {
                    id: e.id,
                    identity: e.identity.clone(),
                    provider: e.provider,
                    note: e.note.clone(),
                    usage: e.usage.clone(),
                    last_used: e.last_used,
                    issue: None,
                    active: live.as_ref().is_some_and(|i| i.same(&e.identity)),
                }
            })
            .collect()
    }
    pub fn prefs(&self) -> Prefs {
        self.data.prefs
    }
    pub fn set_prefs(&mut self, prefs: Prefs) -> Result<()> {
        let mut next = self.data.clone();
        next.prefs = prefs;
        self.commit(next)
    }
    pub fn register(&mut self, p: Provider, bytes: Vec<u8>) -> Result<u64> {
        let mut next = self.data.clone();
        let id = next.register(p, bytes, String::new(), true)?;
        self.commit(next)?;
        Ok(id)
    }
    pub fn current(&mut self, p: Provider) -> Result<u64> {
        let live = self.paths.capture(p)?;
        live.identity(p)?;
        self.register(p, live.bytes()?.ok_or(Error::Missing)?)
    }
    pub fn import_previous(&mut self) -> Result<(usize, usize)> {
        let root = &self.paths.old;
        let bytes =
            os::read(&root.join("accounts.json"), 2 * 1024 * 1024)?.ok_or(Error::EmptyImport)?;
        let registry: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|_| Error::Invalid)?;
        let list = registry["accounts"].as_array().ok_or(Error::EmptyImport)?;
        let mut next = self.data.clone();
        let mut added = 0;
        for row in list.iter().take(128) {
            let uuid = txt(&row["id"]);
            if uuid.len() != 36
                || !uuid.bytes().enumerate().all(|(i, b)| {
                    if matches!(i, 8 | 13 | 18 | 23) {
                        b == b'-'
                    } else {
                        b.is_ascii_hexdigit()
                    }
                })
            {
                continue;
            }
            let p = match txt(&row["provider"]) {
                "codex" | "" => Provider::Codex,
                "antigravity" => Provider::Antigravity,
                _ => continue,
            };
            let path = root.join("accounts").join(uuid).join(p.filename());
            let Ok(Some(bytes)) = os::read(&path, MAX) else {
                continue;
            };
            let Ok(identity) = parse(p, &bytes) else {
                continue;
            };
            let email = txt(&row["email"]);
            let work = txt(&row["accountID"]);
            if (!email.is_empty() && !email.eq_ignore_ascii_case(&identity.email))
                || (!work.is_empty() && !work.eq_ignore_ascii_case(&identity.workspace))
            {
                continue;
            }
            if next
                .register(p, bytes, clean(txt(&row["note"]), 48), false)
                .is_ok()
            {
                added += 1
            }
        }
        if added == 0 {
            return Err(Error::EmptyImport);
        }
        self.commit(next)?;
        Ok((added, list.len() - added))
    }
    pub fn note(&mut self, id: u64, value: &str) -> Result<()> {
        let mut next = self.data.clone();
        let i = next.idx(id)?;
        next.entries[i].note = clean(value, 48);
        self.commit(next)
    }
    pub fn reorder(&mut self, id: u64, down: bool) -> Result<()> {
        let mut next = self.data.clone();
        let i = next.idx(id)?;
        let p = next.entries[i].provider;
        let candidates = next
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.provider == p);
        let other = if down {
            candidates.map(|(j, _)| j).find(|j| *j > i)
        } else {
            candidates.map(|(j, _)| j).rfind(|j| *j < i)
        };
        if let Some(j) = other {
            next.entries.swap(i, j);
            self.commit(next)?;
        }
        Ok(())
    }
    pub fn remove(&mut self, id: u64) -> Result<()> {
        let mut next = self.data.clone();
        let i = next.idx(id)?;
        let e = &next.entries[i];
        if self
            .paths
            .capture(e.provider)?
            .identity(e.provider)?
            .is_some_and(|a| a.same(&e.identity))
        {
            return Err(Error::Active);
        }
        next.entries.remove(i);
        self.commit(next)
    }
    pub fn provider(&self, id: u64) -> Result<Provider> {
        Ok(self.data.entries[self.data.idx(id)?].provider)
    }

    /// Save any live rotation first. Abort if an unmanaged session would be overwritten.
    pub fn preflight(&mut self, id: u64) -> Result<Option<u64>> {
        let p = self.provider(id)?;
        let snapshot = self.paths.capture(p)?;
        if let Some(live) = snapshot.identity(p)? {
            let current = self.data.find(p, &live).ok_or(Error::Unmanaged)?;
            let original = self.data.entries[current].id;
            if original == id {
                return Err(Error::Active);
            }
            let bytes = snapshot.bytes()?.ok_or(Error::Missing)?;
            if bytes != self.data.entries[current].raw.as_bytes() {
                self.register(p, bytes)?;
            }
            return Ok(Some(original));
        }
        Ok(None)
    }
    pub fn active_id(&self, p: Provider) -> Result<Option<u64>> {
        self.paths
            .capture(p)?
            .identity(p)?
            .map(|live| {
                self.data
                    .find(p, &live)
                    .map(|i| self.data.entries[i].id)
                    .ok_or(Error::Unmanaged)
            })
            .transpose()
    }
    pub fn switch(&mut self, id: u64) -> Result<()> {
        let previous = self.preflight(id)?;
        self.switch_checked(id, previous)
    }
    pub fn switch_checked(&mut self, id: u64, previous: Option<u64>) -> Result<()> {
        let p = self.provider(id)?;
        let before = self.paths.capture(p)?;
        if let Some(live) = before.identity(p)? {
            let current = self.data.find(p, &live).ok_or(Error::Unmanaged)?;
            if self.data.entries[current].id == id {
                return Err(Error::Active);
            }
            if Some(self.data.entries[current].id) != previous {
                return Err(Error::Conflict);
            }
            let bytes = before.bytes()?.ok_or(Error::Missing)?;
            if bytes != self.data.entries[current].raw.as_bytes() {
                self.register(p, bytes)?;
            }
        } else if previous.is_some() {
            return Err(Error::Conflict);
        }
        let mut next = self.data.clone();
        let i = next.idx(id)?;
        let target = &mut next.entries[i];
        let bytes = target.raw.as_bytes().to_vec();
        if !target.identity.same(&parse(p, &bytes)?) {
            return Err(Error::Mismatch);
        }
        let keyring = p == Provider::Antigravity && self.paths.keyring;
        let after = Live {
            file: (!keyring || before.file.is_some()).then(|| bytes.clone()),
            key: keyring.then_some(bytes),
        };
        self.paths.install(p, &before, &after)?;
        let result = (|| {
            let actual = self.paths.capture(p)?;
            if actual != after
                || !actual
                    .identity(p)?
                    .is_some_and(|a| a.same(&next.entries[i].identity))
            {
                return Err(Error::Mismatch);
            }
            next.entries[i].last_used = Some(now());
            self.commit(next)
        })();
        if let Err(e) = result {
            self.paths
                .install(p, &after, &before)
                .map_err(|_| Error::Recovery)?;
            if self.paths.capture(p).map_err(|_| Error::Recovery)? != before {
                return Err(Error::Recovery);
            }
            return Err(e);
        }
        Ok(())
    }

    /// Poll a single profile, carrying through CLI renewals even when the usage read fails.
    pub fn poll(&mut self, id: u64, cancel: &std::sync::atomic::AtomicBool) -> Result<()> {
        let mut next = self.data.clone();
        let i = next.idx(id)?;
        let e = &next.entries[i];
        let p = e.provider;
        let live = self.paths.capture(p)?;
        let active = live.identity(p)?.is_some_and(|a| a.same(&e.identity));
        let raw = if active {
            live.bytes()?.ok_or(Error::Missing)?
        } else {
            // An external workspace change can share the same rotation chain
            // even when the other workspace has never been registered.
            if p == Provider::Codex
                && let Some(bytes) = live.bytes()?
                && let Ok(text) = std::str::from_utf8(&bytes)
                && let Some(current) = credential::refresh(text)
                && credential::refresh(&e.raw).as_deref() == Some(current.as_str())
            {
                return Err(Error::Conflict);
            }
            e.raw.as_bytes().to_vec()
        };
        let dir = os::Scratch::new(&self.paths.root)?;
        let file = crate::cli::file(&dir.0, p);
        os::atomic(&file, &raw)?;
        let result = crate::cli::usage(&dir.0, p, &e.identity, cancel);
        let updated = os::read(&file, MAX)?.ok_or(Error::Invalid)?;
        if !parse(p, &updated)?.same(&e.identity) {
            return Err(Error::Mismatch);
        }
        let changed = updated != raw;
        let sync = changed || raw != e.raw.as_bytes();
        if sync {
            next.register(p, updated.clone(), String::new(), true)?;
        }
        if let Ok(usage) = &result {
            next.entries[i].usage = usage.clone();
        }
        if result.is_ok() || sync {
            self.commit(next)?;
        }
        if active && changed {
            let keyring = p == Provider::Antigravity && self.paths.keyring;
            let after = Live {
                file: (!keyring || live.file.is_some()).then(|| updated.clone()),
                key: keyring.then_some(updated),
            };
            self.paths.install(p, &live, &after)?;
        }
        result.map(|_| ())
    }
}

pub fn self_test() -> Result<()> {
    use serde_json::json;
    let temp = os::Scratch::new(&std::env::temp_dir())?;
    let paths = Locations::isolated(&temp.0);
    let mut db = Vault::open(paths.clone())?;
    let p = Provider::Antigravity;
    let sample = |who: &str| {
        json!({"id_token_email":format!("{who}@example.test"),"token":{"access_token":"fixture"}})
            .to_string()
            .into_bytes()
    };
    os::atomic(&paths.path(p), &sample("one"))?;
    let a = db.current(p)?;
    let b = db.register(p, sample("two"))?;
    db.switch(b)?;
    db.switch(a)?;
    let mut db = Vault::open(paths.clone())?;
    if db.remove(a) != Err(Error::Active)
        || db.cards().iter().find(|r| r.active).map(|r| r.id) != Some(a)
    {
        return Err(Error::Mismatch);
    }
    db.remove(b)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use credential::fixture;
    const P: Provider = Provider::Codex;
    #[test]
    fn file_only_keyring_fallback() {
        self_test().unwrap()
    }
    #[test]
    fn preflight_saves_live_rotation_before_closing_desktop() {
        let dir = os::Scratch::new(&env::temp_dir()).unwrap();
        let paths = Locations::isolated(&dir.0);
        let mut db = Vault::open(paths.clone()).unwrap();
        db.register(P, fixture("a")).unwrap();
        let target = db.register(P, fixture("b")).unwrap();
        let rotated = String::from_utf8(fixture("a"))
            .unwrap()
            .replace("test-a", "new-fixture");
        os::atomic(&paths.path(P), rotated.as_bytes()).unwrap();
        db.preflight(target).unwrap();
        assert!(Vault::open(paths).unwrap().data.entries[0].raw == rotated);
    }
    #[test]
    fn legacy_language_migrates_without_changing_settings() {
        for (fa, locale) in [(false, Locale::En), (true, Locale::Fa)] {
            let old = serde_json::json!({"fa":fa,"theme":3,"mask":true,"short":false});
            let prefs: Prefs = serde_json::from_value(old).unwrap();
            assert_eq!(
                prefs,
                Prefs {
                    locale,
                    theme: 3,
                    mask: true,
                    short: false,
                    ..Default::default()
                }
            );
            let saved = serde_json::to_value(prefs).unwrap();
            assert!(saved.get("fa").is_none());
            assert_eq!(serde_json::from_value::<Prefs>(saved).unwrap(), prefs);
        }
    }
    #[test]
    fn default_language_and_theme_persist() {
        let dir = os::Scratch::new(&env::temp_dir()).unwrap();
        let paths = Locations::isolated(&dir.0);
        let mut db = Vault::open(paths.clone()).unwrap();
        assert_eq!(db.prefs().locale, Locale::En);
        for theme in 0..4 {
            let prefs = Prefs {
                locale: Locale::ALL[theme as usize % 3],
                theme,
                mask: true,
                ..Default::default()
            };
            db.set_prefs(prefs).unwrap();
            db = Vault::open(paths.clone()).unwrap();
            assert_eq!(db.prefs(), prefs);
        }
    }
    #[test]
    fn unrelated_shared_and_modified_logins() {
        let dir = os::Scratch::new(&env::temp_dir()).unwrap();
        let paths = Locations::isolated(&dir.0);
        let mut db = Vault::open(paths.clone()).unwrap();
        let a = db.register(P, fixture("a")).unwrap();
        let shared = String::from_utf8(fixture("b"))
            .unwrap()
            .replace("test-b", "test-a");
        assert_eq!(db.register(P, shared.into_bytes()), Err(Error::Conflict));
        os::atomic(&paths.path(P), &fixture("b")).unwrap();
        assert_eq!(db.preflight(a), Err(Error::Unmanaged));
        let before = paths.capture(P).unwrap();
        os::atomic(&paths.path(P), &fixture("c")).unwrap();
        assert_eq!(paths.install(P, &before, &before), Err(Error::Conflict));
        assert_eq!(std::fs::read(paths.path(P)).unwrap(), fixture("c"));
    }
    #[test]
    #[ignore = "uses offline CLI fixture from checks/mock.rs"]
    fn offline_transport() {
        let exe = env::var_os("CODEX_CLI_PATH").unwrap();
        assert_eq!(Path::new(&exe).file_name().unwrap(), "orbit-fixture.exe");
        let dir = os::Scratch::new(&env::temp_dir()).unwrap();
        let paths = Locations::isolated(&dir.0);
        let mut db = Vault::open(paths.clone()).unwrap();
        let id = db.register(P, fixture("solo")).unwrap();
        db.switch(id).unwrap();
        db.poll(id, &std::sync::atomic::AtomicBool::new(false))
            .unwrap();
        let restored = Vault::open(paths.clone()).unwrap();
        let card = restored.cards().remove(0);
        assert!(card.active);
        assert_eq!(card.windows(0)[0].unwrap().left, 78);
        assert_eq!(card.windows(0)[1].unwrap().left, 51);
        assert_eq!(card.usage.credits, Some(3));
        assert_eq!(card.plan(), "plus");
        assert!(
            fs::read_to_string(paths.path(P))
                .unwrap()
                .contains("rotated-fixture")
        );
        assert!(restored.data.entries[0].raw.contains("rotated-fixture"));
        assert_eq!(fs::read_dir(&paths.root).unwrap().count(), 1);
        let mut restored = restored;
        restored
            .poll(id, &std::sync::atomic::AtomicBool::new(false))
            .unwrap();
        let current = Vault::open(paths).unwrap().cards().remove(0);
        assert_eq!(current.windows(0)[0].unwrap().left, 61);
        assert!(current.windows(0)[1].is_none());
    }
    #[test]
    fn verify_snapshot_rotation_and_rollback() {
        let dir = os::Scratch::new(&env::temp_dir()).unwrap();
        let paths = Locations::isolated(&dir.0);
        let live = paths.path(P);
        let mut db = Vault::open(paths.clone()).unwrap();
        let a = db.register(P, fixture("a")).unwrap();
        let b = db.register(P, fixture("b")).unwrap();
        os::atomic(&live, &fixture("other")).unwrap();
        assert_eq!(db.switch(b), Err(Error::Unmanaged));
        assert_eq!(fs::read(&live).unwrap(), fixture("other"));
        let rotated = String::from_utf8(fixture("a"))
            .unwrap()
            .replace("test-a", "later");
        os::atomic(&live, rotated.as_bytes()).unwrap();
        db.switch(b).unwrap();
        assert_eq!(fs::read(&live).unwrap(), fixture("b"));
        db.switch(a).unwrap();
        assert_eq!(fs::read(&live).unwrap(), rotated.as_bytes());
        assert_eq!(db.remove(a), Err(Error::Active));
        let bytes = fs::read(paths.vault()).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("example.test"));
        fs::remove_file(paths.vault()).unwrap();
        fs::create_dir(paths.vault()).unwrap(); // Force commit failure after activation.
        assert_eq!(db.switch(b), Err(Error::Storage));
        assert_eq!(fs::read(&live).unwrap(), rotated.as_bytes());
    }
    #[test]
    fn import_dedup_and_notes() {
        let dir = os::Scratch::new(&env::temp_dir()).unwrap();
        let paths = Locations::isolated(&dir.0);
        let mut db = Vault::open(paths.clone()).unwrap();
        let uuid = "11111111-2222-3333-4444-555555555555";
        let legacy = serde_json::json!({"accounts":[{"id":uuid,"note":"Desk"},{"id":".."}]});
        os::atomic(
            &paths.old.join("accounts.json"),
            legacy.to_string().as_bytes(),
        )
        .unwrap();
        os::atomic(
            &paths.old.join("accounts").join(uuid).join("auth.json"),
            &fixture("a"),
        )
        .unwrap();
        assert_eq!(db.import_previous(), Ok((1, 1)));
        assert_eq!(db.import_previous(), Err(Error::EmptyImport));
        assert_eq!(db.cards()[0].note, "Desk");
        db.note(1, " Personal ").unwrap();
        db.register(P, fixture("b")).unwrap();
        db.reorder(1, true).unwrap();
        assert_eq!(Vault::open(paths).unwrap().cards()[1].note, "Personal");
    }
}
