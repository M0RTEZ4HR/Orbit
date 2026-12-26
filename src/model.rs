//! Value types shared by the worker and renderer. A Card never contains a credential.
use serde::{Deserialize, Serialize};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use windows_sys::Win32::{Foundation::SYSTEMTIME, System::Time::SystemTimeToTzSpecificLocalTimeEx};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Storage,
    Invalid,
    Privacy,
    Missing,
    NoCli,
    Login,
    Timeout,
    Quota,
    Mismatch,
    Unmanaged,
    Active,
    Desktop,
    Recovery,
    Busy,
    Cancelled,
    Conflict,
    EmptyImport,
    Unsupported,
    Reverted,
}
impl From<std::io::Error> for Error {
    fn from(_: std::io::Error) -> Self {
        Self::Storage
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    #[default]
    Codex,
    Antigravity,
}
impl Provider {
    pub fn name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Antigravity => "Antigravity",
        }
    }
    pub fn filename(self) -> &'static str {
        match self {
            Self::Codex => "auth.json",
            Self::Antigravity => "antigravity-oauth-token",
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct Identity {
    pub email: String,
    pub workspace: String,
    pub user: String,
    pub name: String,
    pub plan: String,
    pub until: Option<i64>,
    pub checked: Option<i64>,
}
impl Identity {
    pub fn same(&self, other: &Self) -> bool {
        if self.workspace != other.workspace {
            return false;
        }
        if !self.user.is_empty() && !other.user.is_empty() {
            return self.user == other.user;
        }
        !self.email.is_empty() && self.email.eq_ignore_ascii_case(&other.email)
    }
}

#[derive(Clone, Copy, Serialize, Deserialize, Default, Debug, PartialEq)]
pub struct Window {
    pub left: u8,
    pub reset: Option<i64>,
}
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
pub struct Group {
    pub name: String,
    pub short: Option<Window>,
    pub week: Option<Window>,
}
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
pub struct Usage {
    pub groups: Vec<Group>,
    pub credits: Option<u32>,
    pub checked: i64,
    pub allowed: Option<bool>,
    pub plan: String,
    pub workspace: String,
    pub expires: Option<i64>,
}

#[derive(Clone, Default)]
pub struct Card {
    pub id: u64,
    pub provider: Provider,
    pub identity: Identity,
    pub note: String,
    pub active: bool,
    pub last_used: Option<i64>,
    pub usage: Usage,
    pub issue: Option<Error>,
}
impl Card {
    pub fn title(&self) -> &str {
        [
            &self.note,
            &self.identity.name,
            &self.identity.email,
            &self.identity.workspace,
        ]
        .into_iter()
        .find(|s| !s.is_empty())
        .map_or(self.provider.name(), |s| s)
    }
    pub fn plan(&self) -> &str {
        if self.usage.plan.is_empty() {
            &self.identity.plan
        } else {
            &self.usage.plan
        }
    }
    pub fn windows(&self, i: usize) -> [Option<Window>; 2] {
        self.usage
            .groups
            .get(i)
            .map(|g| [g.short, g.week])
            .unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Locale {
    #[default]
    En,
    Fa,
    Ar,
}
impl Locale {
    pub const ALL: [Self; 3] = [Self::En, Self::Fa, Self::Ar];
    pub fn rtl(self) -> bool {
        self != Self::En
    }
    pub fn pick<'a>(self, en: &'a str, fa: &'a str, ar: &'a str) -> &'a str {
        match self {
            Self::En => en,
            Self::Fa => fa,
            Self::Ar => ar,
        }
    }
}

// Versions through 1.2.1 stored the language as a boolean named "fa".
fn read_locale<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> std::result::Result<Locale, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Saved {
        Current(Locale),
        Legacy(bool),
    }
    Ok(match Saved::deserialize(input)? {
        Saved::Current(locale) => locale,
        Saved::Legacy(true) => Locale::Fa,
        Saved::Legacy(false) => Locale::En,
    })
}

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq)]
#[serde(default)]
pub struct Prefs {
    #[serde(alias = "fa", deserialize_with = "read_locale")]
    pub locale: Locale,
    pub theme: u8,
    pub poll: bool,
    pub low: u8,
    pub short: bool,
    pub mask: bool,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            locale: Locale::En,
            theme: 0,
            poll: true,
            low: 10,
            short: true,
            mask: false,
        }
    }
}

pub fn now() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}
pub fn parse_date(s: &str) -> Option<i64> {
    OffsetDateTime::parse(s, &Rfc3339)
        .ok()
        .map(|d| d.unix_timestamp())
}
pub fn local(t: i64) -> String {
    let Ok(d) = OffsetDateTime::from_unix_timestamp(t) else {
        return "—".into();
    };
    let utc = SYSTEMTIME {
        wYear: d.year() as u16,
        wMonth: d.month() as u16,
        wDay: d.day() as u16,
        wHour: d.hour() as u16,
        wMinute: d.minute() as u16,
        wSecond: d.second() as u16,
        ..Default::default()
    };
    let mut s = SYSTEMTIME::default();
    if unsafe { SystemTimeToTzSpecificLocalTimeEx(std::ptr::null(), &utc, &mut s) } == 0 {
        return "—".into();
    }
    format!(
        "{:04}-{:02}-{:02}  {:02}:{:02}:{:02}",
        s.wYear, s.wMonth, s.wDay, s.wHour, s.wMinute, s.wSecond
    )
}
pub fn countdown(t: i64, at: i64, locale: Locale) -> String {
    let x = t.saturating_sub(at).max(0);
    let d = x / 86400;
    let hms = format!("{:02}:{:02}:{:02}", x / 3600 % 24, x / 60 % 60, x % 60);
    if d == 0 {
        hms
    } else {
        format!("{d}{} {hms}", locale.pick("d", " ر", " ي"))
    }
}
pub fn clean(s: &str, max: usize) -> String {
    s.trim()
        .chars()
        .filter(|c| !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        .take(max)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_boundaries() {
        assert_eq!(countdown(86401, 1, Locale::En), "1d 00:00:00");
        assert_eq!(countdown(86401, 1, Locale::Ar), "1 ي 00:00:00");
        assert_eq!(countdown(86401, 1, Locale::Fa), "1 ر 00:00:00");
        assert_eq!(countdown(3600, 1, Locale::Ar), "00:59:59");
        assert_eq!(countdown(1, 2, Locale::En), "00:00:00");
        assert_eq!(parse_date("1970-01-01T04:00:00.123+03:30"), Some(1800));
        assert_eq!(local(1900000000).len(), 20);
    }
}
