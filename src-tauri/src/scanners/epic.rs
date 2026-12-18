//! Epic Games Launcher: one JSON `.item` manifest per installed app, plus a
//! base64-encoded catalog cache that holds the cover art URLs.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use base64::Engine;
use serde::Deserialize;

use crate::model::{Game, Launch, Source};

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Manifest {
    display_name: String,
    app_name: String,
    #[serde(default)]
    install_location: String,
    #[serde(default)]
    catalog_namespace: String,
    #[serde(default)]
    catalog_item_id: String,
    #[serde(default)]
    main_game_app_name: String,
    #[serde(default)]
    app_categories: Vec<String>,
    #[serde(default, rename = "bIsIncompleteInstall")]
    incomplete: bool,
}

fn data_dir() -> PathBuf {
    let program_data = std::env::var("PROGRAMDATA").unwrap_or_else(|_| r"C:\ProgramData".into());
    PathBuf::from(program_data).join(r"Epic\EpicGamesLauncher\Data")
}

pub fn scan() -> Result<Vec<Game>, String> {
    let dir = data_dir().join("Manifests");
    let Ok(entries) = fs::read_dir(&dir) else {
        return Ok(Vec::new()); // Epic is not installed
    };
    let art = cover_art();

    let mut games = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("item") {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else { continue };
        let Ok(m) = serde_json::from_str::<Manifest>(&text) else { continue };

        let is_dlc = !m.main_game_app_name.is_empty() && m.main_game_app_name != m.app_name;
        let is_game = m.app_categories.is_empty() || m.app_categories.iter().any(|c| c == "games");
        if is_dlc || !is_game || m.incomplete {
            continue;
        }

        let uri = format!(
            "com.epicgames.launcher://apps/{}%3A{}%3A{}?action=launch&silent=true",
            m.catalog_namespace, m.catalog_item_id, m.app_name
        );
        games.push(Game {
            id: format!("epic:{}", m.app_name),
            source: Source::Epic,
            title: m.display_name,
            platform: "PC".into(),
            install_dir: (!m.install_location.is_empty()).then_some(m.install_location),
            launch: Launch::Uri { uri },
            covers: art.get(&m.catalog_item_id).cloned().into_iter().collect(),
            notes: String::new(),
            installed: true,
            also_on: Vec::new(),
            hidden: false,
            customized: false,
            favorite: false,
            ..Default::default()
        });
    }
    Ok(games)
}

#[derive(Deserialize)]
struct CatalogItem {
    id: String,
    #[serde(default, rename = "keyImages")]
    key_images: Vec<KeyImage>,
}

#[derive(Deserialize)]
struct KeyImage {
    #[serde(rename = "type")]
    kind: String,
    url: String,
}

/// Maps catalog item id to its best portrait image. Best effort: if the cache
/// is missing or its format changes, games simply show without art.
fn cover_art() -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Ok(raw) = fs::read(data_dir().join(r"Catalog\catcache.bin")) else { return out };
    let Ok(json) = base64::engine::general_purpose::STANDARD.decode(raw.trim_ascii()) else { return out };
    let Ok(items) = serde_json::from_slice::<Vec<CatalogItem>>(&json) else { return out };
    const PREFERRED: &[&str] = &["DieselGameBoxTall", "DieselGameBox", "Thumbnail"];
    for item in items {
        let best = PREFERRED
            .iter()
            .find_map(|want| item.key_images.iter().find(|k| k.kind == *want));
        if let Some(img) = best {
            out.insert(item.id, img.url.clone());
        }
    }
    out
}
