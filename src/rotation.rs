//! Decisions apply only to a completed, fresh Codex refresh.
use crate::model::*;
use serde::{Deserialize, Serialize};

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    Off,
    Best,
    Loop,
}

/// Bottleneck across the short and weekly windows. Missing reset data is not
/// proof of exhaustion. Single-window plans are valid.
fn remaining(c: &Card, at: i64) -> Option<u8> {
    if c.issue.is_some() || !(0..=180).contains(&at.saturating_sub(c.usage.checked)) {
        return None;
    }
    let mut left = None;
    for w in c.windows(0).into_iter().flatten() {
        if w.reset? <= at {
            return None;
        }
        left = Some(left.unwrap_or(100u8).min(w.left));
    }
    left
}

pub fn choose(cards: &[Card], mode: Mode, at: i64) -> Option<(u64, u64)> {
    let mut current = cards
        .iter()
        .enumerate()
        .filter(|(_, c)| c.active && c.provider == Provider::Codex);
    let (i, source) = current.next()?;
    if mode == Mode::Off || current.next().is_some() || remaining(source, at)? != 0 {
        return None;
    }
    let mut best = 0;
    let mut choice = None;
    for offset in 1..cards.len() {
        let c = &cards[(i + offset) % cards.len()];
        if c.provider != Provider::Codex || c.active || c.usage.allowed == Some(false) {
            continue;
        }
        if let Some(n) = remaining(c, at)
            && n > best
        {
            best = n;
            choice = Some((source.id, c.id));
            if mode == Mode::Loop {
                break;
            }
        }
    }
    choice
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loop_wraps_and_best_uses_limiting_window() {
        let t = 10000;
        let mut v = crate::engine::demo_cards(t);
        let g = &mut v[0].usage.groups[0];
        g.short.as_mut().unwrap().left = 0;
        v[1].usage.groups[0].week.as_mut().unwrap().left = 1;
        assert_eq!(choose(&v, Mode::Off, t), None);
        assert_eq!(choose(&v, Mode::Best, t), Some((1, 3)));
        assert_eq!(choose(&v, Mode::Loop, t), Some((1, 2)));
        v.rotate_left(1);
        assert_eq!(choose(&v, Mode::Loop, t), Some((1, 2)));
        v[0].issue = Some(Error::Timeout);
        assert_eq!(choose(&v, Mode::Loop, t), Some((1, 3)));
        v[1].usage.allowed = Some(false);
        v[2].usage.groups[0].short.as_mut().unwrap().reset = None;
        assert_eq!(choose(&v, Mode::Loop, t), None);
    }
    #[test]
    fn no_switch_on_unknown_or_stale_quota() {
        let t = 10000;
        let mut v = crate::engine::demo_cards(t);
        assert_eq!(choose(&v, Mode::Best, t), None);
        v[0].usage.groups[0].week.as_mut().unwrap().left = 0;
        assert_eq!(choose(&v, Mode::Best, t), Some((1, 2)));
        v[0].usage.checked = 0;
        assert_eq!(choose(&v, Mode::Best, t), None);
        v[0].usage.checked = t;
        v[0].usage.groups[0].week.as_mut().unwrap().reset = Some(t);
        assert_eq!(choose(&v, Mode::Best, t), None);
    }
}
