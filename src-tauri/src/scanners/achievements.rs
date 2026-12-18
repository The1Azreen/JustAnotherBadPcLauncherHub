//! Achievements, from what is already on this PC:
//!
//! - **Steam** keeps each game's achievement list (`UserGameStatsSchema_<app>.bin`)
//!   and your unlocks (`UserGameStats_<account>_<app>.bin`) in
//!   `appcache\stats`, in binary KeyValues. No key or login needed.
//! - **GOG Galaxy** stores achievements and unlocks for the stores it links
//!   (GOG, Xbox, EA, PlayStation...) in its database, with rarity.
//!
//! Each scan fills in a game's progress (unlocked of total); the full list is
//! read when a game's details are opened.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};

use super::vdf::{self, Vdf};
use crate::model::{Game, Progress, Source};

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Achievement {
    pub name: String,
    pub description: String,
    /// Icon URLs: in colour, and the grey one shown while locked.
    pub icon: Option<String>,
    pub icon_locked: Option<String>,
    pub unlocked: bool,
    /// Unix seconds.
    pub unlock_time: Option<i64>,
    /// Share of players who have it, 0 to 100.
    pub rarity: Option<f32>,
    /// Secret until unlocked; the page hides its description.
    pub hidden: bool,
    /// The game's own name for it, to look up its rarity.
    #[serde(skip)]
    pub api_name: String,
}

/// Fills in each game's achievement progress.
pub fn fill_progress(games: &mut [Game], use_galaxy: bool) {
    let steam = steam_stats_dir();
    let galaxy = if use_galaxy { galaxy_progress().unwrap_or_default() } else { HashMap::new() };
    for g in games.iter_mut() {
        g.achievements = match g.source {
            Source::Steam => steam.as_deref().and_then(|dir| steam_list(dir, g.id.strip_prefix("steam:")?)).map(|l| progress(&l)),
            _ => galaxy_key(g).and_then(|k| galaxy.get(&k).copied()),
        }
        .filter(|p| p.total > 0);
    }
}

/// The full list for one game, unlocked first (newest first), then the rest
/// from the most common down.
pub fn list(game: &Game, use_galaxy: bool) -> Vec<Achievement> {
    let mut list = match game.source {
        Source::Steam => steam_stats_dir()
            .and_then(|dir| steam_list(&dir, game.id.strip_prefix("steam:")?))
            .unwrap_or_default(),
        _ if use_galaxy => galaxy_key(game).and_then(|k| galaxy_list(&k).ok()).unwrap_or_default(),
        _ => Vec::new(),
    };
    sort(&mut list);
    list
}

pub fn sort(list: &mut [Achievement]) {
    list.sort_by(|a, b| {
        b.unlocked
            .cmp(&a.unlocked)
            .then(b.unlock_time.cmp(&a.unlock_time))
            .then(b.rarity.unwrap_or(-1.0).total_cmp(&a.rarity.unwrap_or(-1.0)))
    });
}

fn progress(list: &[Achievement]) -> Progress {
    Progress { unlocked: list.iter().filter(|a| a.unlocked).count() as u32, total: list.len() as u32 }
}

// ---------- Steam ----------

fn steam_stats_dir() -> Option<PathBuf> {
    Some(super::steam::root()?.join("appcache").join("stats")).filter(|d| d.is_dir())
}

/// A Steam game's achievements from Steam's own files; `None` when Steam
/// has no list for it (it has none, or was never started on this PC).
fn steam_list(dir: &Path, appid: &str) -> Option<Vec<Achievement>> {
    let schema = vdf::parse_binary(&fs::read(dir.join(format!("UserGameStatsSchema_{appid}.bin"))).ok()?)?;
    let user = newest_user_stats(dir, appid).and_then(|p| vdf::parse_binary(&fs::read(p).ok()?));
    Some(steam_from(appid, &schema, user.as_ref()))
}

/// The stats file of whichever Steam account on this PC played it last.
fn newest_user_stats(dir: &Path, appid: &str) -> Option<PathBuf> {
    let suffix = format!("_{appid}.bin");
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            n.starts_with("UserGameStats_") && !n.starts_with("UserGameStatsSchema_") && n.ends_with(&suffix)
        })
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map(|e| e.path())
}

fn steam_from(appid: &str, schema: &Vdf, user: Option<&Vdf>) -> Vec<Achievement> {
    let root = schema.children().first().map(|(_, v)| v);
    let stats = root.and_then(|r| r.get("stats"));
    let cache = user.and_then(|u| u.get("cache"));
    let icon = |hash: Option<&str>| {
        hash.filter(|h| !h.is_empty())
            .map(|h| format!("https://cdn.cloudflare.steamstatic.com/steamcommunity/public/images/apps/{appid}/{h}"))
    };
    let text = |node: Option<&Vdf>| -> String {
        // English, else the first language listed.
        node.and_then(|n| n.str("english").or_else(|| n.children().iter().find_map(|(_, v)| if let Vdf::Str(s) = v { Some(s.as_str()) } else { None })))
            .unwrap_or_default()
            .to_string()
    };

    let mut out = Vec::new();
    for (stat_id, stat) in stats.map(Vdf::children).unwrap_or_default() {
        let Some(bits) = stat.get("bits") else { continue }; // a plain stat, not achievements
        let saved = cache.and_then(|c| c.get(stat_id));
        let mask = saved.and_then(|s| s.str("data")).and_then(|d| d.parse::<i64>().ok()).unwrap_or(0) as u32;
        let times = saved.and_then(|s| s.get("AchievementTimes"));
        for (bit, a) in bits.children() {
            let Ok(n) = bit.parse::<u32>() else { continue };
            let display = a.get("display");
            let unlocked = n < 32 && mask & (1 << n) != 0;
            out.push(Achievement {
                name: text(display.and_then(|d| d.get("name"))),
                description: text(display.and_then(|d| d.get("desc"))),
                icon: icon(display.and_then(|d| d.str("icon"))),
                icon_locked: icon(display.and_then(|d| d.str("icon_gray"))),
                unlocked,
                unlock_time: if unlocked { times.and_then(|t| t.str(bit)).and_then(|t| t.parse().ok()).filter(|&t: &i64| t > 0) } else { None },
                rarity: None,
                hidden: display.and_then(|d| d.str("hidden")) == Some("1"),
                api_name: a.str("name").unwrap_or_default().to_string(),
            });
        }
    }
    out
}

/// How many players have each of a Steam game's achievements, by its API
/// name. Steam's public endpoint; no key needed.
pub fn steam_rarity(appid: &str) -> Result<HashMap<String, f32>, String> {
    #[derive(Deserialize)]
    struct Resp {
        achievementpercentages: Percentages,
    }
    #[derive(Deserialize)]
    struct Percentages {
        achievements: Vec<Entry>,
    }
    #[derive(Deserialize)]
    struct Entry {
        name: String,
        // A number in some answers, a string in others.
        percent: serde_json::Value,
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(15)))
        .build()
        .into();
    let resp: Resp = agent
        .get("https://api.steampowered.com/ISteamUserStats/GetGlobalAchievementPercentagesForApp/v2/")
        .query("gameid", appid)
        .call()
        .map_err(|e| format!("could not reach Steam ({e})"))?
        .body_mut()
        .read_json()
        .map_err(|e| format!("unexpected answer from Steam ({e})"))?;
    Ok(resp
        .achievementpercentages
        .achievements
        .into_iter()
        .filter_map(|e| {
            let p = match &e.percent {
                serde_json::Value::Number(n) => n.as_f64()?,
                serde_json::Value::String(s) => s.parse().ok()?,
                _ => return None,
            };
            Some((e.name, p as f32))
        })
        .collect())
}

// ---------- GOG Galaxy ----------

/// The Galaxy release key a game's achievements are stored under.
fn galaxy_key(game: &Game) -> Option<String> {
    if let Some(k) = &game.info.galaxy_key {
        return Some(k.clone());
    }
    let (prefix, rest) = game.id.split_once(':')?;
    let galaxy_prefix = match prefix {
        "gog" => "gog",
        "xbox" => "xboxone",
        "ea" => "origin",
        "psn" => "psn",
        "epic" => "epic",
        "ubisoft" => "uplay",
        "amazon" => "amazon",
        _ => return None,
    };
    Some(format!("{galaxy_prefix}_{rest}"))
}

fn open_galaxy() -> rusqlite::Result<Connection> {
    Connection::open_with_flags(super::galaxy::db_path(), OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
}

/// Unlocked of total for every game Galaxy has achievements for. Steam's
/// are left out: Galaxy lists them but not their unlocks.
fn galaxy_progress() -> rusqlite::Result<HashMap<String, Progress>> {
    let conn = open_galaxy()?;
    let mut stmt = conn.prepare(
        "SELECT gameReleaseKey, COUNT(*), SUM(isUnlocked) FROM UserAchievements
         WHERE gameReleaseKey NOT LIKE 'steam\\_%' ESCAPE '\\' GROUP BY gameReleaseKey",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, Progress { total: r.get::<_, i64>(1)? as u32, unlocked: r.get::<_, Option<i64>>(2)?.unwrap_or(0) as u32 }))
    })?;
    Ok(rows.flatten().collect())
}

fn galaxy_list(key: &str) -> rusqlite::Result<Vec<Achievement>> {
    let conn = open_galaxy()?;
    let mut stmt = conn.prepare(
        "SELECT COALESCE(l.name, a.apikey), COALESCE(l.description, ''), a.imageUnlockedUrl, a.imageLockedUrl,
                u.isUnlocked, u.unlockTime, a.rarity, a.isVisible, a.apikey
         FROM Achievements a
         LEFT JOIN UserAchievements u ON u.gameReleaseKey = a.gameReleaseKey AND u.apikey = a.apikey
         LEFT JOIN LocalizedAchievements l ON l.gameReleaseKey = a.gameReleaseKey AND l.apikey = a.apikey
              AND l.languageId = (SELECT id FROM Languages WHERE code = 'en-US')
         WHERE a.gameReleaseKey = ?1",
    )?;
    let rows = stmt.query_map([key], |r| {
        let unlocked = r.get::<_, Option<i64>>(4)?.unwrap_or(0) == 1;
        Ok(Achievement {
            name: r.get(0)?,
            description: r.get(1)?,
            icon: r.get(2)?,
            icon_locked: r.get(3)?,
            unlocked,
            unlock_time: if unlocked { r.get::<_, Option<String>>(5)?.as_deref().and_then(crate::model::parse_utc) } else { None },
            rarity: r.get::<_, Option<f64>>(6)?.map(|p| p as f32),
            hidden: r.get::<_, Option<i64>>(7)?.unwrap_or(1) == 0,
            api_name: r.get(8)?,
        })
    })?;
    Ok(rows.flatten().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(items: Vec<(&str, Vdf)>) -> Vdf {
        Vdf::Obj(items.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }
    fn s(v: &str) -> Vdf {
        Vdf::Str(v.into())
    }

    #[test]
    fn steam_unlocks_come_from_the_bitmask() {
        let ach = |name: &str, title: &str, hidden: &str| {
            obj(vec![
                ("name", s(name)),
                ("display", obj(vec![("name", obj(vec![("english", s(title))])), ("desc", obj(vec![("english", s("Do it"))])), ("hidden", s(hidden)), ("icon", s("abc.jpg"))])),
            ])
        };
        let schema = obj(vec![("99900", obj(vec![("stats", obj(vec![
            ("1", obj(vec![("bits", obj(vec![("0", ach("FIRST", "First Steps", "0")), ("1", ach("SECOND", "Secret", "1")), ("2", ach("THIRD", "Third", "0"))])), ("type", s("4"))])),
            ("9", obj(vec![("name", s("kills")), ("type", s("1"))])),
        ]))]))]);
        // Bits 0 and 2 set (5), with a time for bit 0.
        let user = obj(vec![("cache", obj(vec![("1", obj(vec![("data", s("5")), ("AchievementTimes", obj(vec![("0", s("1300000000"))]))]))]))]);
        let list = steam_from("99900", &schema, Some(&user));
        assert_eq!(list.len(), 3);
        assert_eq!((list[0].unlocked, list[0].unlock_time), (true, Some(1_300_000_000)));
        assert_eq!(list[0].name, "First Steps");
        assert!(!list[1].unlocked && list[1].hidden);
        assert!(list[2].unlocked && list[2].unlock_time.is_none());
        assert_eq!(list[0].icon.as_deref(), Some("https://cdn.cloudflare.steamstatic.com/steamcommunity/public/images/apps/99900/abc.jpg"));
        assert_eq!(progress(&list), Progress { unlocked: 2, total: 3 });
        // Never played: everything locked.
        assert_eq!(progress(&steam_from("99900", &schema, None)).unlocked, 0);
    }

    /// Prints achievement progress on this PC:
    /// `cargo test print_achievements -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn print_achievements() {
        let started = std::time::Instant::now();
        let dir = steam_stats_dir().unwrap();
        let mut steam = 0;
        for appid in ["99900", "730", "70", "311690", "1973530"] {
            if let Some(l) = steam_list(&dir, appid) {
                steam += 1;
                let p = progress(&l);
                println!("steam {appid}: {} of {}; latest {:?}", p.unlocked, p.total, l.iter().filter_map(|a| a.unlock_time.map(|t| (t, a.name.clone()))).max());
            }
        }
        let galaxy = galaxy_progress().unwrap();
        let mut best: Vec<_> = galaxy.iter().filter(|(_, p)| p.unlocked > 0).collect();
        best.sort_by_key(|(_, p)| std::cmp::Reverse(p.unlocked));
        println!("galaxy: {} games, with unlocks: {:?}", galaxy.len(), best);
        let mcc = galaxy_list("xboxone_1144039928").unwrap();
        println!("MCC: {} listed, first {:?}", mcc.len(), mcc.iter().find(|a| a.unlocked));
        println!("{steam} steam lists, {:?}", started.elapsed());
        println!("rarity: {:?}", steam_rarity("99900").map(|m| m.get("REACHED_RESCUE_CAMP").copied()));
    }
}
