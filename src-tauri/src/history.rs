//! When you played, for the Stats page's playtime over time. Launchers keep
//! only a lifetime total per game, so the hub writes its own history: each
//! scan notes every game's total, and whatever a total grew by since the last
//! scan is time played in between. Games whose launcher keeps no playtime
//! (custom, emulated, most EA, Ubisoft and Xbox games) get the sessions the
//! hub timed instead. Kept in `playtime-history.json`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::model::Game;

#[derive(Serialize, Deserialize, Default)]
pub struct History {
    /// When the hub started keeping history (Unix seconds); 0 until the first scan.
    #[serde(default)]
    pub since: i64,
    /// When the last scan was noted.
    #[serde(default)]
    pub checked: i64,
    /// Each game's launcher total at the last scan, in minutes.
    #[serde(default)]
    pub baseline: BTreeMap<String, u64>,
    #[serde(default)]
    pub entries: Vec<Entry>,
}

/// Minutes of one game, played at about `t` (Unix seconds).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Entry {
    pub t: i64,
    pub id: String,
    pub m: u64,
}

/// Slack for a total that grew more than the time between scans allows:
/// beyond this it's a launcher catching up (an account linked, a sync of old
/// sessions), not play, and it's left out.
const SLACK_MINUTES: u64 = 60;

impl History {
    pub fn load(path: &Path) -> History {
        fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text = serde_json::to_string(self).map_err(|e| e.to_string())?;
        crate::library::write_atomic(path, &text)
    }

    /// Notes a scan's totals; `games` are as the launchers report them,
    /// before the hub adds its own sessions. The first scan only sets the
    /// baseline: lifetime totals aren't play that happened today.
    pub fn record_scan(&mut self, games: &[Game], now: i64) {
        if self.since == 0 {
            self.since = now;
        }
        let elapsed = u64::try_from((now - self.checked).max(0)).unwrap_or(0) / 60;
        for g in games {
            let total = g.playtime_minutes;
            if let Some(&before) = self.baseline.get(&g.id) {
                let grew = total.saturating_sub(before);
                if grew > 0 && grew <= elapsed + SLACK_MINUTES {
                    // The launcher's own last play dates it, when that falls
                    // between the scans; otherwise it's dated to this scan.
                    let t = g.last_played.filter(|&lp| lp > self.checked && lp <= now).unwrap_or(now);
                    self.entries.push(Entry { t, id: g.id.clone(), m: grew });
                }
            }
            // A total that fell (a reset, another account) starts over from here.
            self.baseline.insert(g.id.clone(), total);
        }
        self.checked = now;
    }

    /// Adds a session the hub timed, for a game whose launcher keeps no
    /// playtime of its own.
    pub fn record_session(&mut self, id: &str, start: i64, minutes: u64) {
        if minutes > 0 {
            self.entries.push(Entry { t: start, id: id.to_string(), m: minutes });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(id: &str, minutes: u64, last_played: Option<i64>) -> Game {
        Game { id: id.into(), playtime_minutes: minutes, last_played, ..Default::default() }
    }

    #[test]
    fn growth_between_scans_is_play() {
        let mut h = History::default();
        let day = 86_400;
        // First scan: totals only.
        h.record_scan(&[game("a", 600, Some(5)), game("b", 0, None)], 10 * day);
        assert!(h.entries.is_empty());
        assert_eq!(h.since, 10 * day);

        // A day later: "a" grew 90 minutes, last played mid-way; "b" was played
        // for the first time; "c" is new to the library (linked account).
        let played = 10 * day + 3_600;
        h.record_scan(&[game("a", 690, Some(played)), game("b", 30, None), game("c", 5_000, Some(played))], 11 * day);
        assert_eq!(h.entries, [
            Entry { t: played, id: "a".into(), m: 90 },
            Entry { t: 11 * day, id: "b".into(), m: 30 },
        ]);

        // An hour later "a" jumps by 40 hours: a sync, not play.
        h.record_scan(&[game("a", 690 + 2_400, None)], 11 * day + 3_600);
        assert_eq!(h.entries.len(), 2);
        assert_eq!(h.baseline["a"], 3_090);

        h.record_session("x", 11 * day, 45);
        h.record_session("x", 11 * day, 0);
        assert_eq!(h.entries.last().unwrap(), &Entry { t: 11 * day, id: "x".into(), m: 45 });
        assert_eq!(h.entries.len(), 3);
    }
}
