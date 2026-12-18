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
    /// Launches made from the hub, by game id: always the last-played time,
    /// and minutes for custom games, whose sessions the hub can time.
    #[serde(default)]
    pub play_log: BTreeMap<String, PlayRecord>,
    /// Emulators you set up, whose folders each rescan looks through.
    #[serde(default)]
    pub emulators: Vec<Emulator>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PlayRecord {
    #[serde(default)]
    pub minutes: u64,
    #[serde(default)]
    pub last_played: i64,
}

/// Changes to one game. `None` keeps what the scan found.
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Override {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    /// An https URL or a file in the app's covers folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// Your completion status. Not an "edit": Reset leaves it alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

impl Override {
    pub fn has_edits(&self) -> bool {
        self.title.is_some() || self.platform.is_some() || self.cover.is_some() || self.notes.is_some()
    }

    pub fn is_empty(&self) -> bool {
        !self.hidden && self.status.is_none() && !self.has_edits()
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
        game.hidden = self.hidden;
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
}

impl Default for Settings {
    fn default() -> Self {
        Settings { use_galaxy: true, steam_api_key: String::new(), steam_profile: String::new() }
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
            if let Some(r) = self.play_log.get(&g.id) {
                g.playtime_minutes += r.minutes;
                g.last_played = g.last_played.max(Some(r.last_played));
            }
        }
    }

    /// Whether any custom game or override still uses this cover.
    pub fn cover_in_use(&self, cover: &str) -> bool {
        self.custom.iter().any(|g| g.covers.iter().any(|c| c == cover))
            || self.overrides.values().any(|o| o.cover.as_deref() == Some(cover))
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
