//! Steam: reads `libraryfolders.vdf` to find every library, then each
//! library's `appmanifest_<appid>.acf` for the installed games.

use std::fs;
use std::path::{Path, PathBuf};

use super::vdf;
use crate::model::{Game, Launch, Source};

/// Steam runtimes, redistributables and Proton builds: installed as apps but not games.
const NOT_GAMES: &[&str] = &["228980", "1070560", "1391110", "1628350", "1493710", "2180100"];
const NOT_GAME_PREFIXES: &[&str] = &["Steamworks Common", "Steam Linux Runtime", "Proton "];

pub fn root() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        let found = super::reg_string(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath")
            .or_else(|| {
                super::reg_string(
                    HKEY_LOCAL_MACHINE,
                    r"SOFTWARE\WOW6432Node\Valve\Steam",
                    "InstallPath",
                )
            });
        // SteamPath is stored with forward slashes; use Windows separators so
        // the paths built from it match the asset-protocol scope.
        let found = found.map(|p| PathBuf::from(p.replace('/', "\\")));
        if let Some(p) = found.filter(|p| p.exists()) {
            return Some(p);
        }
    }
    let default = PathBuf::from(r"C:\Program Files (x86)\Steam");
    default.exists().then_some(default)
}

pub fn scan() -> Result<Vec<Game>, String> {
    let Some(root) = root() else {
        return Ok(Vec::new()); // Steam is not installed
    };

    let mut libraries = vec![root.clone()];
    let folders = root.join("steamapps").join("libraryfolders.vdf");
    if let Ok(text) = fs::read_to_string(&folders) {
        let doc = vdf::parse(&text);
        if let Some(list) = doc.get("libraryfolders") {
            for (_, lib) in list.children() {
                if let Some(p) = lib.str("path") {
                    let p = PathBuf::from(p);
                    if !libraries.iter().any(|l| same_path(l, &p)) {
                        libraries.push(p);
                    }
                }
            }
        }
    }

    let mut games = Vec::new();
    for lib in &libraries {
        let steamapps = lib.join("steamapps");
        let Ok(entries) = fs::read_dir(&steamapps) else {
            continue; // a library on a drive that is not plugged in
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with("appmanifest_") && name.ends_with(".acf") {
                if let Some(game) = read_manifest(&entry.path(), &steamapps, &root) {
                    games.push(game);
                }
            }
        }
    }
    Ok(games)
}

fn read_manifest(path: &Path, steamapps: &Path, root: &Path) -> Option<Game> {
    let text = fs::read_to_string(path).ok()?;
    let doc = vdf::parse(&text);
    let app = doc.get("AppState")?;
    let appid = app.str("appid")?.to_string();
    let title = app.str("name").unwrap_or(&appid).to_string();
    if !is_game(&appid, &title) {
        return None;
    }
    let install_dir = app
        .str("installdir")
        .map(|d| steamapps.join("common").join(d).to_string_lossy().to_string());

    Some(Game {
        id: format!("steam:{appid}"),
        source: Source::Steam,
        title,
        platform: "PC".into(),
        install_dir,
        launch: Launch::Uri { uri: format!("steam://rungameid/{appid}") },
        covers: covers(Some(root), &appid),
        banners: banners(Some(root), &appid),
        notes: String::new(),
        installed: true,
        also_on: Vec::new(),
        hidden: false,
        customized: false,
        favorite: false,
        ..Default::default()
    })
}

/// False for runtimes, redistributables, Proton builds and soundtracks.
pub(super) fn is_game(appid: &str, title: &str) -> bool {
    !(NOT_GAMES.contains(&appid)
        || NOT_GAME_PREFIXES.iter().any(|p| title.starts_with(p))
        || is_soundtrack(title))
}

/// Cover candidates for an app: Steam's local cache first, then its CDN.
pub(super) fn covers(root: Option<&Path>, appid: &str) -> Vec<String> {
    let mut covers: Vec<String> = root
        .map(|r| local_art(r, appid))
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();
    let cdn = format!("https://shared.steamstatic.com/store_item_assets/steam/apps/{appid}");
    covers.push(format!("{cdn}/library_600x900.jpg"));
    covers.push(format!("{cdn}/header.jpg"));
    covers
}

/// Banner candidates for an app: Steam's cached library hero, then its CDN.
pub(super) fn banners(root: Option<&Path>, appid: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Some(root) = root {
        let cache = root.join("appcache").join("librarycache");
        let flat = cache.join(format!("{appid}_library_hero.jpg"));
        if flat.is_file() {
            out.push(flat.to_string_lossy().to_string());
        }
        let mut dirs = vec![cache.join(appid)];
        while let Some(dir) = dirs.pop() {
            let Ok(entries) = fs::read_dir(&dir) else { continue };
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p.file_name().is_some_and(|n| n == "library_hero.jpg") {
                    out.push(p.to_string_lossy().to_string());
                }
            }
        }
    }
    out.push(format!("https://shared.steamstatic.com/store_item_assets/steam/apps/{appid}/library_hero.jpg"));
    out
}

/// The cover art Steam has already downloaded. Older clients keep
/// `librarycache/<appid>/library_600x900.jpg`; newer ones put the files in
/// hashed subfolders and call the portrait one `library_capsule.jpg`.
fn local_art(root: &Path, appid: &str) -> Vec<PathBuf> {
    let dir = root.join("appcache").join("librarycache").join(appid);
    let mut portrait = Vec::new();
    let mut header = Vec::new();
    let mut visit = |p: PathBuf| match p.file_name().and_then(|n| n.to_str()) {
        Some("library_600x900.jpg" | "library_capsule.jpg") => portrait.push(p),
        Some("library_header.jpg" | "header.jpg") => header.push(p),
        _ => {}
    };
    let Ok(entries) = fs::read_dir(&dir) else {
        // Even older clients: flat files named <appid>_library_600x900.jpg.
        let flat = root
            .join("appcache")
            .join("librarycache")
            .join(format!("{appid}_library_600x900.jpg"));
        return if flat.exists() { vec![flat] } else { Vec::new() };
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            if let Ok(sub) = fs::read_dir(&p) {
                sub.flatten().for_each(|e| visit(e.path()));
            }
        } else {
            visit(p);
        }
    }
    portrait.extend(header);
    portrait
}

/// Soundtracks bought on Steam install like apps but cannot be played.
fn is_soundtrack(title: &str) -> bool {
    let t = title.to_lowercase();
    t.contains("soundtrack") || t.ends_with(" ost") || t.contains(" ost ") || t.contains("(ost)")
}

/// Minutes played and last-played time per app id, from every Steam account
/// that has signed in on this PC (`userdata/<account>/config/localconfig.vdf`).
/// Steam writes these itself, so no API key is needed.
pub fn local_playtimes() -> std::collections::HashMap<String, (u64, Option<i64>)> {
    let mut out: std::collections::HashMap<String, (u64, Option<i64>)> = std::collections::HashMap::new();
    let Some(root) = root() else { return out };
    let Ok(accounts) = fs::read_dir(root.join("userdata")) else { return out };
    for account in accounts.flatten() {
        let Ok(text) = fs::read_to_string(account.path().join("config").join("localconfig.vdf")) else {
            continue;
        };
        let doc = vdf::parse(&text);
        let apps = ["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"]
            .iter()
            .try_fold(&doc, |node, key| node.get(key));
        let Some(apps) = apps else { continue };
        for (appid, app) in apps.children() {
            let minutes = app.str("Playtime").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
            let last = app.str("LastPlayed").and_then(|v| v.parse::<i64>().ok()).filter(|&t| t > 0);
            let entry = out.entry(appid.clone()).or_insert((0, None));
            // Several accounts may have played it: keep the most of each.
            entry.0 = entry.0.max(minutes);
            entry.1 = entry.1.max(last);
        }
    }
    out
}

fn same_path(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    norm(a) == norm(b)
}
