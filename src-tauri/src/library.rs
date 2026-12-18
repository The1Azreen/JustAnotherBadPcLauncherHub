//! The user's own data: custom entries and favourites, kept in `library.json`
//! in the app data folder. Scanned games are not stored; they are rescanned.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::Game;

#[derive(Serialize, Deserialize, Default)]
pub struct Library {
    #[serde(default)]
    pub custom: Vec<Game>,
    #[serde(default)]
    pub favorites: BTreeSet<String>,
    #[serde(default)]
    pub settings: Settings,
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

    /// Writes to a temporary file and renames it over the old one, so a crash
    /// mid-write never leaves a half-written library.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let tmp: PathBuf = path.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(&tmp, text).map_err(|e| e.to_string())?;
        fs::rename(&tmp, path).map_err(|e| e.to_string())
    }
}
