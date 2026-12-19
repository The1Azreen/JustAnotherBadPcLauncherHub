//! The user's own data: custom entries and favourites, kept in `library.json`
//! in the app data folder. Scanned games are not stored; they are rescanned.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::Game;
use crate::scanners::emulators::Emulator;

#[derive(Serialize, Deserialize, Default)]
pub struct Library {
    #[serde(default)]
    pub custom: Vec<Game>,
    #[serde(default)]
    pub favorites: BTreeSet<String>,
    #[serde(default)]
    pub settings: Settings,
    /// Your changes to scanned games (and hiding of any game), by game id.
    /// Kept apart from the scan so they survive every rescan.
    #[serde(default)]
    pub overrides: BTreeMap<String, Override>,
    /// Launches made from the hub, by game id: the last-played time and the
    /// sessions the hub timed.
    #[serde(default)]
    pub play_log: BTreeMap<String, PlayRecord>,
    /// Emulators you set up, whose folders each rescan looks through.
    #[serde(default)]
    pub emulators: Vec<Emulator>,
    /// Your own shelves of games, in the order you made them.
    #[serde(default)]
    pub collections: Vec<Collection>,
}

/// A named list of games you put together, by game id.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Collection {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub games: Vec<String>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PlayRecord {
    /// Minutes timed before sessions were kept one by one (custom and
    /// emulated games only), always counted.
    #[serde(default)]
    pub minutes: u64,
    #[serde(default)]
    pub last_played: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sessions: Vec<Session>,
}

/// One timed session of a game started from the hub.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Session {
    /// When Play was pressed, in Unix seconds.
    pub start: i64,
    /// When the game closed.
    pub end: i64,
    pub minutes: u64,
}

impl PlayRecord {
    /// The minutes to add to what the launcher reports. A launcher that keeps
    /// playtime itself (Steam, GOG Galaxy) has counted a session once its own
    /// last-played time reaches the session's start; until its next scan
    /// shows that, the hub adds the session so the total is right meanwhile.
    pub fn extra_minutes(&self, launcher_minutes: u64, launcher_last_played: Option<i64>) -> u64 {
        let unseen = |s: &&Session| match (launcher_minutes, launcher_last_played) {
            (0, _) | (_, None) => true,
            // A minute of slack: the launcher stamps its start a moment
            // after the hub's Play.
            (_, Some(seen)) => seen < s.start - 60,
        };
        self.minutes + self.sessions.iter().filter(unseen).map(|s| s.minutes).sum::<u64>()
    }

    /// All the minutes the hub has timed.
    pub fn timed_minutes(&self) -> u64 {
        self.minutes + self.sessions.iter().map(|s| s.minutes).sum::<u64>()
    }
}

/// Changes to one game. `None` keeps what the scan found.
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Override {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Don't time this game when it's started outside the hub (a tool that
    /// runs all day, say). Like hidden, not an "edit".
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub untracked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    /// An https URL or a file in the app's covers folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    /// A wide banner: an https URL or a file in the app's covers folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banner: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// Your completion status. Not an "edit": Reset leaves it alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

impl Override {
    pub fn has_edits(&self) -> bool {
        self.title.is_some()
            || self.platform.is_some()
            || self.cover.is_some()
            || self.banner.is_some()
            || self.notes.is_some()
    }

    pub fn is_empty(&self) -> bool {
        !self.hidden && !self.untracked && self.status.is_none() && !self.has_edits()
    }

    pub fn apply(&self, game: &mut Game) {
        if let Some(t) = &self.title {
            game.title = t.clone();
        }
        if let Some(p) = &self.platform {
            game.platform = p.clone();
        }
        if let Some(n) = &self.notes {
            game.notes = n.clone();
        }
        if let Some(c) = &self.cover {
            game.covers.insert(0, c.clone());
        }
        if let Some(b) = &self.banner {
            game.banners.insert(0, b.clone());
        }
        game.hidden = self.hidden;
        game.untracked = self.untracked;
        game.status = self.status.clone().unwrap_or_default();
        game.customized = self.has_edits();
    }
}

/// Where to find games you own but have not installed.
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// Include every game on the accounts linked in GOG Galaxy.
    #[serde(default = "yes")]
    pub use_galaxy: bool,
    /// Steam Web API key, from https://steamcommunity.com/dev/apikey.
    #[serde(default)]
    pub steam_api_key: String,
    /// SteamID64, profile link or custom URL name.
    #[serde(default)]
    pub steam_profile: String,
    /// SteamGridDB API key, for browsing covers and banners.
    #[serde(default)]
    pub steamgriddb_key: String,
    /// Time installed games whenever they run, not only when started here.
    #[serde(default = "yes")]
    pub track_outside: bool,
    /// Closing the window keeps the hub running in the tray.
    #[serde(default = "yes")]
    pub close_to_tray: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { use_galaxy: true, steam_api_key: String::new(), steam_profile: String::new(), steamgriddb_key: String::new(), track_outside: true, close_to_tray: true }
    }
}

fn yes() -> bool {
    true
}

impl Library {
    /// Applies favourites and overrides to games about to go to the page.
    pub fn decorate(&self, games: &mut [Game]) {
        for g in games {
            g.favorite = self.favorites.contains(&g.id);
            if let Some(o) = self.overrides.get(&g.id) {
                o.apply(g);
            }
            g.collections = self.collections.iter().filter(|c| c.games.contains(&g.id)).map(|c| c.id.clone()).collect();
            if let Some(r) = self.play_log.get(&g.id) {
                g.playtime_minutes += r.extra_minutes(g.playtime_minutes, g.last_played);
                g.timed_minutes = r.timed_minutes();
                g.last_played = g.last_played.max(Some(r.last_played));
            }
        }
    }

    /// Adds a collection; the name must be new (ignoring case).
    pub fn create_collection(&mut self, id: String, name: &str, games: Vec<String>) -> Result<(), String> {
        let name = self.collection_name(name, None)?;
        let mut c = Collection { id, name, games: Vec::new() };
        add_unique(&mut c.games, games);
        self.collections.push(c);
        Ok(())
    }

    pub fn rename_collection(&mut self, id: &str, name: &str) -> Result<(), String> {
        let name = self.collection_name(name, Some(id))?;
        self.collection(id)?.name = name;
        Ok(())
    }

    pub fn delete_collection(&mut self, id: &str) {
        self.collections.retain(|c| c.id != id);
    }

    /// Puts games in a collection, or takes them out.
    pub fn set_in_collection(&mut self, id: &str, games: Vec<String>, add: bool) -> Result<(), String> {
        let c = self.collection(id)?;
        if add {
            add_unique(&mut c.games, games);
        } else {
            c.games.retain(|g| !games.contains(g));
        }
        Ok(())
    }

    fn collection(&mut self, id: &str) -> Result<&mut Collection, String> {
        self.collections.iter_mut().find(|c| c.id == id).ok_or_else(|| "That collection no longer exists.".to_string())
    }

    fn collection_name(&self, name: &str, renaming: Option<&str>) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Give the collection a name.".into());
        }
        if name.chars().count() > 60 {
            return Err("Keep the name to 60 characters or fewer.".into());
        }
        let taken = self.collections.iter().any(|c| Some(c.id.as_str()) != renaming && c.name.to_lowercase() == name.to_lowercase());
        if taken {
            return Err(format!("You already have a collection called \"{name}\"."));
        }
        Ok(name.to_string())
    }

    /// Whether any custom game or override still uses this image, as a
    /// cover or a banner.
    pub fn cover_in_use(&self, cover: &str) -> bool {
        self.custom.iter().any(|g| g.covers.iter().chain(&g.banners).any(|c| c == cover))
            || self.overrides.values().any(|o| o.cover.as_deref() == Some(cover) || o.banner.as_deref() == Some(cover))
    }

    /// Loads the library. A file that cannot be parsed is moved aside to
    /// `library.json.bak` rather than overwritten, so no entries are lost.
    pub fn load(path: &Path) -> Library {
        let Ok(text) = fs::read_to_string(path) else {
            return Library::default();
        };
        match serde_json::from_str(&text) {
            Ok(lib) => lib,
            Err(err) => {
                eprintln!("library.json is unreadable ({err}); moving it to library.json.bak");
                let _ = fs::rename(path, path.with_extension("json.bak"));
                Library::default()
            }
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        write_atomic(path, &text)
    }
}

/// Appends the games not already in the list, keeping their order.
fn add_unique(list: &mut Vec<String>, games: Vec<String>) {
    for g in games {
        if !list.contains(&g) {
            list.push(g);
        }
    }
}

/// Writes to a temporary file and renames it over the old one, so a crash
/// mid-write never leaves a half-written file.
pub fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp: PathBuf = path.with_extension("tmp");
    fs::write(&tmp, text).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// The last scan's games, so the next launch can show them before rescanning.
/// It is only a cache: if it is missing or unreadable, the app just scans.
pub fn load_scan_cache(path: &Path) -> Option<Vec<Game>> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Launch, Source};

    #[test]
    fn collections_hold_each_game_once_and_names_stay_unique() {
        let mut lib = Library::default();
        lib.create_collection("c1".into(), "  Co-op  ", vec!["a".into(), "b".into(), "a".into()]).unwrap();
        assert_eq!(lib.collections[0].name, "Co-op");
        assert_eq!(lib.collections[0].games, ["a", "b"]);
        assert!(lib.create_collection("c2".into(), "co-OP", vec![]).is_err());
        assert!(lib.create_collection("c2".into(), "   ", vec![]).is_err());
        lib.create_collection("c2".into(), "Short", vec![]).unwrap();
        assert!(lib.rename_collection("c2", "Co-op").is_err());
        lib.rename_collection("c1", "CO-OP").unwrap(); // its own name, recased
        lib.set_in_collection("c1", vec!["c".into(), "b".into()], true).unwrap();
        assert_eq!(lib.collections[0].games, ["a", "b", "c"]);
        lib.set_in_collection("c1", vec!["a".into()], false).unwrap();

        let mut games = vec![game()];
        games[0].id = "b".into();
        lib.decorate(&mut games);
        assert_eq!(games[0].collections, ["c1"]);

        lib.delete_collection("c1");
        assert!(lib.set_in_collection("c1", vec![], true).is_err());
        lib.decorate(&mut games);
        assert!(games[0].collections.is_empty());
    }

    #[test]
    fn a_session_counts_until_the_launcher_has_seen_it() {
        let r = PlayRecord {
            minutes: 0,
            last_played: 0,
            sessions: vec![
                Session { start: 1_000_000, end: 1_003_600, minutes: 60 },
                Session { start: 2_000_000, end: 2_001_800, minutes: 30 },
            ],
        };
        // A launcher without playtime of its own: every session counts.
        assert_eq!(r.extra_minutes(0, Some(2_000_100)), 90);
        // The launcher's last play is before both: neither is in its total yet.
        assert_eq!(r.extra_minutes(500, Some(900_000)), 90);
        // It has seen the first (stamped a few seconds after Play), not the second.
        assert_eq!(r.extra_minutes(560, Some(1_000_005)), 30);
        // It has seen both.
        assert_eq!(r.extra_minutes(590, Some(2_000_010)), 0);
        assert_eq!(r.timed_minutes(), 90);
    }

    fn game() -> Game {
        Game {
            id: "steam:1".into(),
            source: Source::Steam,
            title: "Original".into(),
            platform: "PC".into(),
            install_dir: None,
            launch: Launch::None,
            covers: vec!["https://example.com/a.jpg".into()],
            notes: String::new(),
            installed: true,
            also_on: Vec::new(),
            hidden: false,
            customized: false,
            favorite: false,
            ..Default::default()
        }
    }

    #[test]
    fn override_changes_only_what_it_sets() {
        let o = Override { platform: Some("Switch".into()), cover: Some("https://x/b.jpg".into()), ..Default::default() };
        let mut g = game();
        o.apply(&mut g);
        assert_eq!(g.title, "Original");
        assert_eq!(g.platform, "Switch");
        assert_eq!(g.covers, ["https://x/b.jpg", "https://example.com/a.jpg"]);
        assert!(g.customized && !g.hidden);
    }

    #[test]
    fn hidden_alone_is_not_an_edit() {
        let o = Override { hidden: true, ..Default::default() };
        let mut g = game();
        o.apply(&mut g);
        assert!(g.hidden && !g.customized);
        assert!(!o.is_empty() && Override::default().is_empty());
    }

    #[test]
    fn library_without_overrides_still_loads() {
        let lib: Library = serde_json::from_str(r#"{"custom":[],"favorites":["steam:1"]}"#).unwrap();
        assert!(lib.overrides.is_empty() && lib.settings.use_galaxy);
    }
}
