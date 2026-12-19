// No console window behind the app in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod art;
mod history;
mod launch;
mod library;
mod model;
mod scanners;
mod sessions;
mod tray;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager, State};

use library::{Library, Override, PlayRecord, Session, Settings};
use model::{Game, Info, Launch, Source};
use scanners::emulators::{self, Emulator};

struct AppState {
    library: Mutex<Library>,
    library_path: PathBuf,
    covers_dir: PathBuf,
    /// Where each scan is saved for the next launch to show at once.
    scan_cache_path: PathBuf,
    /// Games from the last scan, so launching does not need a rescan.
    scanned: Mutex<Vec<Game>>,
    /// Details fetched from the Steam store, by game id, kept on disk so each
    /// game is fetched once.
    info_cache: Mutex<HashMap<String, Details>>,
    info_cache_path: PathBuf,
    /// Steam's global unlock rates, by app id, fetched once per session.
    steam_rarity: Mutex<HashMap<String, HashMap<String, f32>>>,
    /// Cached lists of box art for emulated games, one file per system.
    art_dir: PathBuf,
    /// Games started from the hub whose sessions are being timed, by id.
    playing: Mutex<HashSet<String>>,
    /// When you played, for playtime over time.
    history: Mutex<history::History>,
    history_path: PathBuf,
    /// The update the last check found, ready to install.
    update: Mutex<Option<tauri_plugin_updater::Update>>,
}

/// What a game's details page shows beyond the library list.
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
struct Details {
    description: Option<String>,
    info: Info,
}

#[derive(Serialize)]
struct ScanView {
    games: Vec<Game>,
    warnings: Vec<String>,
}

/// What the Add/Edit form sends. `cover` is an https URL, a local image
/// path (copied into the app's covers folder), or empty.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CustomInput {
    id: Option<String>,
    title: String,
    platform: String,
    launch: Launch,
    cover: String,
    notes: String,
}

/// What the Edit form sends for a scanned game. Empty fields, and fields
/// equal to what the scan found, mean "use the original".
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OverrideInput {
    title: String,
    platform: String,
    cover: String,
    notes: String,
}

/// One change for many games at once. `None` leaves that detail alone; an
/// empty platform puts each game's original platform back.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BulkChange {
    platform: Option<String>,
    hidden: Option<bool>,
    favorite: Option<bool>,
    /// Completion status; empty clears it.
    status: Option<String>,
}

fn all_games(state: &AppState) -> Vec<Game> {
    let lib = state.library.lock().unwrap();
    let mut games: Vec<Game> = state.scanned.lock().unwrap().clone();
    games.extend(lib.custom.iter().cloned());
    lib.decorate(&mut games);
    // Steam games get genres and years once their details have been opened.
    let cache = state.info_cache.lock().unwrap();
    for g in games.iter_mut().filter(|g| g.info.is_empty()) {
        if let Some(d) = cache.get(&g.id) {
            g.info = d.info.clone();
        }
    }
    games.sort_by_key(|g| g.title.to_lowercase());
    games
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// A game as the scan (or the custom list) has it, before any override.
fn original_game(state: &AppState, lib: &Library, id: &str) -> Result<Game, String> {
    state
        .scanned
        .lock()
        .unwrap()
        .iter()
        .chain(&lib.custom)
        .find(|g| g.id == id)
        .cloned()
        .ok_or_else(|| format!("No game with id {id}; try Rescan."))
}

fn find_game(state: &AppState, id: &str) -> Result<Game, String> {
    all_games(state)
        .into_iter()
        .find(|g| g.id == id)
        .ok_or_else(|| format!("No game with id {id}; try Rescan."))
}

fn new_id() -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{nanos:x}")
}

/// Lets the page show the cover art Steam has already downloaded.
fn allow_steam_art(app: &tauri::AppHandle) {
    if let Some(root) = scanners::steam::root() {
        let _ = app
            .asset_protocol_scope()
            .allow_directory(root.join("appcache").join("librarycache"), true);
    }
}

/// Lets the page show local cover images the scan found (an image next to a
/// ROM, a PS3/PS4 game's icon, an Xbox package's logo), one file at a time.
fn allow_local_art(app: &tauri::AppHandle, games: &[Game]) {
    let scope = app.asset_protocol_scope();
    for g in games.iter().filter(|g| matches!(g.source, Source::Emulator | Source::Xbox)) {
        for cover in g.covers.iter().filter(|c| !c.starts_with("http")) {
            let _ = scope.allow_file(cover);
        }
    }
}

/// The library as the last scan left it, for an instant first paint; `None`
/// on the very first launch. The page rescans straight after.
#[tauri::command]
fn cached_library(app: tauri::AppHandle, state: State<'_, AppState>) -> Option<Vec<Game>> {
    let cached = library::load_scan_cache(&state.scan_cache_path)?;
    allow_local_art(&app, &cached);
    {
        let mut scanned = state.scanned.lock().unwrap();
        if scanned.is_empty() {
            *scanned = cached;
        }
    }
    Some(all_games(&state))
}

#[tauri::command]
async fn scan_library(app: tauri::AppHandle, state: State<'_, AppState>) -> Result<ScanView, String> {
    let (settings, emulators) = {
        let lib = state.library.lock().unwrap();
        (lib.settings.clone(), lib.emulators.clone())
    };
    let art_dir = state.art_dir.clone();
    let result = tauri::async_runtime::spawn_blocking(move || scanners::scan_all(&settings, &emulators, &art_dir))
        .await
        .map_err(|e| e.to_string())?;
    allow_steam_art(&app);
    allow_local_art(&app, &result.games);
    if let Ok(json) = serde_json::to_string(&result.games) {
        if let Err(err) = library::write_atomic(&state.scan_cache_path, &json) {
            eprintln!("could not save the scan cache: {err}");
        }
    }
    {
        let mut history = state.history.lock().unwrap();
        history.record_scan(&result.games, now());
        if let Err(err) = history.save(&state.history_path) {
            eprintln!("could not save the playtime history: {err}");
        }
    }
    *state.scanned.lock().unwrap() = result.games;
    tray::refresh(&app);
    Ok(ScanView { games: all_games(&state), warnings: result.warnings })
}

/// The library as it stands, without rescanning: for refreshing the page
/// after something changed on the Rust side (a timed session ending).
#[tauri::command]
fn current_library(state: State<'_, AppState>) -> Vec<Game> {
    all_games(&state)
}

/// The description and facts for a game's details page: from GOG Galaxy for
/// games it knows, otherwise from the Steam store for Steam games.
#[tauri::command]
async fn game_details(state: State<'_, AppState>, id: String) -> Result<Details, String> {
    let game = find_game(&state, &id)?;
    if let Some(key) = game.info.galaxy_key.clone() {
        let description = tauri::async_runtime::spawn_blocking(move || scanners::galaxy_summary(&key))
            .await
            .map_err(|e| e.to_string())?;
        return Ok(Details { description, info: game.info });
    }
    if let Some(cached) = state.info_cache.lock().unwrap().get(&id).cloned() {
        return Ok(cached);
    }
    let Some(appid) = id.strip_prefix("steam:").map(str::to_string) else {
        return Ok(Details { description: None, info: game.info });
    };
    let (description, info) = tauri::async_runtime::spawn_blocking(move || scanners::steam_store_details(&appid))
        .await
        .map_err(|e| e.to_string())??;
    let details = Details { description, info };
    let mut cache = state.info_cache.lock().unwrap();
    cache.insert(id, details.clone());
    if let Ok(json) = serde_json::to_string(&*cache) {
        let _ = library::write_atomic(&state.info_cache_path, &json);
    }
    Ok(details)
}

/// A game's achievements, for its details page. Steam games get each
/// achievement's rarity from Steam; without a connection they still list.
#[tauri::command]
async fn game_achievements(state: State<'_, AppState>, id: String) -> Result<Vec<scanners::achievements::Achievement>, String> {
    let game = find_game(&state, &id)?;
    let use_galaxy = state.library.lock().unwrap().settings.use_galaxy;
    let appid = (game.source == Source::Steam).then(|| id.trim_start_matches("steam:").to_string());
    let cached = appid.as_ref().and_then(|a| state.steam_rarity.lock().unwrap().get(a).cloned());
    let (mut list, rarity) = tauri::async_runtime::spawn_blocking(move || {
        let list = scanners::achievements::list(&game, use_galaxy);
        let rarity = match (&appid, cached) {
            (_, Some(r)) => Some(r),
            (Some(a), None) if !list.is_empty() => scanners::achievements::steam_rarity(a).ok(),
            _ => None,
        };
        (list, rarity)
    })
    .await
    .map_err(|e| e.to_string())?;
    if let Some(rarity) = rarity {
        for a in &mut list {
            a.rarity = rarity.get(&a.api_name).copied();
        }
        scanners::achievements::sort(&mut list);
        state.steam_rarity.lock().unwrap().insert(id.trim_start_matches("steam:").to_string(), rarity);
    }
    Ok(list)
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> Settings {
    state.library.lock().unwrap().settings.clone()
}

/// Saves account settings. The page rescans afterwards to apply them.
#[tauri::command]
fn save_settings(state: State<'_, AppState>, settings: Settings) -> Result<(), String> {
    let mut lib = state.library.lock().unwrap();
    lib.settings = Settings {
        use_galaxy: settings.use_galaxy,
        steam_api_key: settings.steam_api_key.trim().to_string(),
        steam_profile: settings.steam_profile.trim().to_string(),
        steamgriddb_key: settings.steamgriddb_key.trim().to_string(),
        track_outside: settings.track_outside,
        close_to_tray: settings.close_to_tray,
    };
    lib.save(&state.library_path)
}

/// Opens Steam's Web API key page in the browser. A fixed address, so the
/// page cannot use this to open arbitrary links.
#[tauri::command]
fn open_steam_key_page() -> Result<(), String> {
    launch::open_with_shell("https://steamcommunity.com/dev/apikey")
}

// ---------- Starting with Windows ----------

/// The sign-in programs list, for this user only.
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "Launcher Hub";

/// What the sign-in entry runs: this program, straight to the tray.
fn autostart_command() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(format!("\"{}\" --tray", exe.display()))
}

/// Whether the hub starts when you sign in to Windows (this copy of it).
#[tauri::command]
fn get_autostart() -> bool {
    #[cfg(windows)]
    {
        let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(RUN_KEY);
        let value: Option<String> = key.ok().and_then(|k| k.get_value(RUN_NAME).ok());
        value.zip(autostart_command().ok()).is_some_and(|(v, ours)| v.eq_ignore_ascii_case(&ours))
    }
    #[cfg(not(windows))]
    false
}

#[tauri::command]
fn set_autostart(on: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};
        let (key, _) = winreg::RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey_with_flags(RUN_KEY, KEY_SET_VALUE)
            .map_err(|e| format!("Couldn't open the sign-in programs list: {e}"))?;
        if on {
            key.set_value(RUN_NAME, &autostart_command()?)
                .map_err(|e| format!("Couldn't add the hub to the sign-in programs: {e}"))?;
        } else {
            match key.delete_value(RUN_NAME) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("Couldn't remove the hub from the sign-in programs: {e}")),
            }
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = on;
        Err("Starting with the system is only set up on Windows.".into())
    }
}

/// Opens SteamGridDB's API key page in the browser (a fixed address).
#[tauri::command]
fn open_sgdb_key_page() -> Result<(), String> {
    launch::open_with_shell("https://www.steamgriddb.com/profile/preferences/api")
}

// ---------- Art ----------

/// SteamGridDB games matching a game in the library.
#[derive(Serialize)]
struct ArtSearch {
    /// What was searched for, for the search box.
    term: String,
    games: Vec<art::ArtGame>,
}

/// Finds a game on SteamGridDB: by `term` if given, else by Steam app id
/// (for Steam games) and the game's title.
#[tauri::command]
async fn art_search(state: State<'_, AppState>, id: String, term: Option<String>) -> Result<ArtSearch, String> {
    let game = find_game(&state, &id)?;
    let key = state.library.lock().unwrap().settings.steamgriddb_key.clone();
    let term = term.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).unwrap_or_else(|| game.title.clone());
    let appid = id.strip_prefix("steam:").map(str::to_string);
    let searched = term.clone();
    let games = tauri::async_runtime::spawn_blocking(move || -> Result<Vec<art::ArtGame>, String> {
        let client = art::Client::new(&key)?;
        let mut games: Vec<art::ArtGame> = appid.and_then(|a| client.by_steam_app(&a)).into_iter().collect();
        for g in client.search(&searched)? {
            if !games.iter().any(|x| x.id == g.id) {
                games.push(g);
            }
        }
        Ok(games)
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(ArtSearch { term, games })
}

/// The covers or banners SteamGridDB has for one of its games.
#[tauri::command]
async fn art_images(state: State<'_, AppState>, game_id: u64, kind: art::Kind) -> Result<Vec<art::ArtImage>, String> {
    let key = state.library.lock().unwrap().settings.steamgriddb_key.clone();
    tauri::async_runtime::spawn_blocking(move || art::Client::new(&key)?.images(game_id, kind))
        .await
        .map_err(|e| e.to_string())?
}

/// Sets a game's cover or banner to an image URL or a local file (copied
/// into the covers folder), or with `None` goes back to the launcher's.
#[tauri::command]
fn set_art(state: State<'_, AppState>, id: String, kind: art::Kind, image: Option<String>) -> Result<Vec<Game>, String> {
    let image = match image.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(i) => import_cover(&state.covers_dir, i)?,
        None => None,
    };
    {
        let mut lib = state.library.lock().unwrap();
        let old = if let Some(g) = lib.custom.iter_mut().find(|g| g.id == id) {
            let list = match kind {
                art::Kind::Cover => &mut g.covers,
                art::Kind::Banner => &mut g.banners,
            };
            std::mem::replace(list, image.into_iter().collect())
        } else {
            original_game(&state, &lib, &id)?;
            let entry = lib.overrides.entry(id.clone()).or_default();
            let slot = match kind {
                art::Kind::Cover => &mut entry.cover,
                art::Kind::Banner => &mut entry.banner,
            };
            let old = std::mem::replace(slot, image).into_iter().collect::<Vec<_>>();
            if entry.is_empty() {
                lib.overrides.remove(&id);
            }
            old
        };
        for o in &old {
            remove_cover_if_unused(&state.covers_dir, &lib, o);
        }
        lib.save(&state.library_path)?;
    }
    Ok(all_games(&state))
}

/// Known emulators, so picking one's program fills in the rest of the form.
#[tauri::command]
fn emulator_presets() -> &'static [emulators::Preset] {
    emulators::PRESETS
}

#[tauri::command]
fn get_emulators(state: State<'_, AppState>) -> Vec<Emulator> {
    state.library.lock().unwrap().emulators.clone()
}

/// Adds an emulator (empty id) or changes one. The page rescans afterwards.
#[tauri::command]
fn save_emulator(state: State<'_, AppState>, emulator: Emulator) -> Result<Vec<Emulator>, String> {
    let mut e = emulator;
    e.name = e.name.trim().to_string();
    e.exe = e.exe.trim().trim_matches('"').to_string();
    e.args = e.args.trim().to_string();
    e.platform = e.platform.trim().to_string();
    let mut exts = Vec::new();
    for ext in &e.extensions {
        let ext = ext.trim().trim_start_matches('.').to_lowercase();
        if !ext.is_empty() && !exts.contains(&ext) {
            exts.push(ext);
        }
    }
    e.extensions = exts;
    e.folders = e.folders.iter().map(|f| f.trim().to_string()).filter(|f| !f.is_empty()).collect();
    if !matches!(e.game_folders.as_str(), "ps3" | "ps4") {
        e.game_folders.clear();
    }
    if e.name.is_empty() {
        return Err("Give the emulator a name.".into());
    }
    if e.exe.is_empty() {
        return Err("Pick the emulator's program.".into());
    }
    if e.extensions.is_empty() && e.game_folders.is_empty() {
        return Err("List the file types it plays, such as iso, chd.".into());
    }
    let mut lib = state.library.lock().unwrap();
    if e.id.is_empty() {
        e.id = new_id();
        lib.emulators.push(e);
    } else {
        let slot = lib.emulators.iter_mut().find(|x| x.id == e.id).ok_or("That emulator no longer exists.")?;
        *slot = e;
    }
    lib.save(&state.library_path)?;
    Ok(lib.emulators.clone())
}

#[tauri::command]
fn delete_emulator(state: State<'_, AppState>, id: String) -> Result<Vec<Emulator>, String> {
    let mut lib = state.library.lock().unwrap();
    lib.emulators.retain(|e| e.id != id);
    lib.save(&state.library_path)?;
    Ok(lib.emulators.clone())
}

#[tauri::command]
fn save_custom_game(state: State<'_, AppState>, input: CustomInput) -> Result<Vec<Game>, String> {
    let title = input.title.trim().to_string();
    if title.is_empty() {
        return Err("A game needs a title.".into());
    }
    let cover = import_cover(&state.covers_dir, input.cover.trim())?;
    {
        let mut lib = state.library.lock().unwrap();
        let game = Game {
            id: input.id.clone().unwrap_or_else(|| format!("custom:{}", new_id())),
            source: Source::Custom,
            title,
            platform: match input.platform.trim() {
                "" => "Other".to_string(),
                p => p.to_string(),
            },
            install_dir: None,
            launch: input.launch,
            covers: cover.into_iter().collect(),
            notes: input.notes,
            installed: true,
            also_on: Vec::new(),
            hidden: false,
            customized: false,
            favorite: false,
            ..Default::default()
        };
        match &input.id {
            Some(id) => {
                let slot = lib
                    .custom
                    .iter_mut()
                    .find(|g| &g.id == id)
                    .ok_or("That custom game no longer exists.")?;
                let mut game = game;
                game.banners = slot.banners.clone(); // set from the art picker, not this form
                let old = std::mem::replace(slot, game);
                for cover in &old.covers {
                    remove_cover_if_unused(&state.covers_dir, &lib, cover);
                }
            }
            None => lib.custom.push(game),
        }
        lib.save(&state.library_path)?;
    }
    Ok(all_games(&state))
}

#[tauri::command]
fn delete_custom_game(state: State<'_, AppState>, id: String) -> Result<Vec<Game>, String> {
    {
        let mut lib = state.library.lock().unwrap();
        let pos = lib.custom.iter().position(|g| g.id == id).ok_or("Only custom games can be deleted.")?;
        let removed = lib.custom.remove(pos);
        lib.favorites.remove(&id);
        lib.overrides.remove(&id);
        for cover in removed.covers.iter().chain(&removed.banners) {
            remove_cover_if_unused(&state.covers_dir, &lib, cover);
        }
        lib.save(&state.library_path)?;
    }
    Ok(all_games(&state))
}

/// Changes the title, platform, cover or notes of a scanned game. Custom
/// games are edited with `save_custom_game` instead.
#[tauri::command]
fn save_override(state: State<'_, AppState>, id: String, input: OverrideInput) -> Result<Vec<Game>, String> {
    {
        let mut lib = state.library.lock().unwrap();
        let original = original_game(&state, &lib, &id)?;
        if original.source == Source::Custom {
            return Err("Custom games are edited directly.".into());
        }
        // Keep a value only if it differs from what the scan found.
        let changed = |new: &str, old: &str| {
            let new = new.trim();
            (!new.is_empty() && new != old).then(|| new.to_string())
        };
        let cover_input = input.cover.trim();
        let cover = if cover_input.is_empty() || original.covers.first().map(String::as_str) == Some(cover_input) {
            None
        } else {
            import_cover(&state.covers_dir, cover_input)?
        };
        // Notes may be cleared on purpose, so only "unchanged" means original.
        let notes = (input.notes != original.notes).then(|| input.notes.clone());

        let entry = lib.overrides.entry(id.clone()).or_default();
        let old_cover = entry.cover.take();
        entry.title = changed(&input.title, &original.title);
        entry.platform = changed(&input.platform, &original.platform);
        entry.cover = cover;
        entry.notes = notes;
        if entry.is_empty() {
            lib.overrides.remove(&id);
        }
        if let Some(old) = old_cover {
            remove_cover_if_unused(&state.covers_dir, &lib, &old);
        }
        lib.save(&state.library_path)?;
    }
    Ok(all_games(&state))
}

/// Puts a game back as the scan found it. Whether it is hidden is kept.
#[tauri::command]
fn reset_override(state: State<'_, AppState>, id: String) -> Result<Vec<Game>, String> {
    {
        let mut lib = state.library.lock().unwrap();
        if let Some(o) = lib.overrides.get(&id).cloned() {
            // Hidden and the completion status are yours, not the launcher's details.
            let kept = Override { hidden: o.hidden, untracked: o.untracked, status: o.status.clone(), ..Default::default() };
            if kept.is_empty() {
                lib.overrides.remove(&id);
            } else {
                lib.overrides.insert(id.clone(), kept);
            }
            for image in o.cover.iter().chain(&o.banner) {
                remove_cover_if_unused(&state.covers_dir, &lib, image);
            }
            lib.save(&state.library_path)?;
        }
    }
    Ok(all_games(&state))
}

#[tauri::command]
fn set_hidden(state: State<'_, AppState>, id: String, hidden: bool) -> Result<Vec<Game>, String> {
    {
        let mut lib = state.library.lock().unwrap();
        let entry = lib.overrides.entry(id.clone()).or_default();
        entry.hidden = hidden;
        if entry.is_empty() {
            lib.overrides.remove(&id);
        }
        lib.save(&state.library_path)?;
    }
    Ok(all_games(&state))
}

/// Applies one change to every selected game and saves once.
#[tauri::command]
fn bulk_update(state: State<'_, AppState>, ids: Vec<String>, change: BulkChange) -> Result<Vec<Game>, String> {
    {
        let mut lib = state.library.lock().unwrap();
        let originals: std::collections::HashMap<String, Game> = state
            .scanned
            .lock()
            .unwrap()
            .iter()
            .chain(&lib.custom)
            .filter(|g| ids.contains(&g.id))
            .map(|g| (g.id.clone(), g.clone()))
            .collect();

        for id in &ids {
            let Some(original) = originals.get(id) else { continue }; // gone since the last scan
            if let Some(platform) = &change.platform {
                let platform = platform.trim();
                if original.source == Source::Custom {
                    if let Some(g) = lib.custom.iter_mut().find(|g| &g.id == id) {
                        g.platform = if platform.is_empty() { "Other".into() } else { platform.into() };
                    }
                } else {
                    lib.overrides.entry(id.clone()).or_default().platform =
                        (!platform.is_empty() && platform != original.platform).then(|| platform.to_string());
                }
            }
            if let Some(hidden) = change.hidden {
                lib.overrides.entry(id.clone()).or_default().hidden = hidden;
            }
            if let Some(status) = &change.status {
                let status = status.trim();
                lib.overrides.entry(id.clone()).or_default().status =
                    (!status.is_empty()).then(|| status.to_string());
            }
            if let Some(favorite) = change.favorite {
                if favorite {
                    lib.favorites.insert(id.clone());
                } else {
                    lib.favorites.remove(id);
                }
            }
            if lib.overrides.get(id).is_some_and(Override::is_empty) {
                lib.overrides.remove(id);
            }
        }
        lib.save(&state.library_path)?;
    }
    Ok(all_games(&state))
}

#[tauri::command]
fn toggle_favorite(state: State<'_, AppState>, id: String) -> Result<Vec<Game>, String> {
    {
        let mut lib = state.library.lock().unwrap();
        if !lib.favorites.remove(&id) {
            lib.favorites.insert(id);
        }
        lib.save(&state.library_path)?;
    }
    Ok(all_games(&state))
}

/// Takes an id, not a path, so the page can only start games in the library.
/// Records the launch as "last played" and, for an installed game of any
/// launcher, times the session: "session-started" goes to the page once the
/// game is seen running, "session-ended" when it has closed.
#[tauri::command]
fn launch_game(app: tauri::AppHandle, id: String) -> Result<(), String> {
    start_game(&app, &id).map(|_| ())
}

/// Starts a game, from the page or the tray; returns its title.
fn start_game(app: &tauri::AppHandle, id: &str) -> Result<String, String> {
    let state = app.state::<AppState>();
    let game = find_game(&state, id)?;
    let child = launch::launch(&game.launch)?;
    if !game.installed {
        return Ok(game.title);
    }
    let start = now();
    {
        let mut lib = state.library.lock().unwrap();
        lib.play_log.entry(id.to_string()).or_default().last_played = start;
        lib.save(&state.library_path)?;
    }
    tray::refresh(app);
    // Pressing Play again while a session runs doesn't start a second timer.
    if state.playing.lock().unwrap().contains(id) {
        return Ok(game.title);
    }
    let Some(watch) = sessions::Watch::new(&game, child) else { return Ok(game.title) };
    state.playing.lock().unwrap().insert(id.to_string());
    let (app, id) = (app.clone(), id.to_string());
    std::thread::spawn(move || {
        let minutes = watch.wait(|| {
            let _ = app.emit("session-started", &id);
        });
        finish_session(&app, &id, start, minutes.unwrap_or(0));
    });
    Ok(game.title)
}

/// Saves a finished session, from either timer, and tells the page.
fn finish_session(app: &tauri::AppHandle, id: &str, start: i64, minutes: u64) {
    let state = app.state::<AppState>();
    state.playing.lock().unwrap().remove(id);
    if minutes > 0 {
        let mut lib = state.library.lock().unwrap();
        let record: &mut PlayRecord = lib.play_log.entry(id.to_string()).or_default();
        record.sessions.push(Session { start, end: now(), minutes });
        record.last_played = record.last_played.max(start);
        if let Err(e) = lib.save(&state.library_path) {
            eprintln!("could not save the session of {id}: {e}");
        }
        drop(lib);
        // A launcher that keeps playtime shows this session as growth at
        // the next scan; the rest go in the history now.
        let launcher_counts = state.scanned.lock().unwrap().iter().any(|g| g.id == id && g.playtime_minutes > 0);
        if !launcher_counts {
            let mut history = state.history.lock().unwrap();
            history.record_session(id, start, minutes);
            let _ = history.save(&state.history_path);
        }
    }
    let _ = app.emit("session-ended", serde_json::json!({ "id": id, "minutes": minutes }));
    tray::refresh(app);
}

/// Watches for installed games started outside the hub (from Steam, a
/// desktop shortcut...) and times them like the hub's own launches.
fn watch_outside_sessions(app: tauri::AppHandle) {
    use std::time::{Duration, Instant};
    const CHECK: Duration = Duration::from_secs(5);
    const REINDEX: Duration = Duration::from_secs(60);
    let mut tracker = sessions::Tracker::default();
    let mut index: Option<(sessions::Index, Instant)> = None;
    let mut last = Instant::now();
    loop {
        std::thread::sleep(CHECK);
        let state = app.state::<AppState>();
        let now = Instant::now();
        let step = now - last;
        last = now;
        let enabled = state.library.lock().unwrap().settings.track_outside;
        let events = if enabled {
            // Rebuilt now and then, so new installs and "don't time this" count.
            if index.as_ref().is_none_or(|(i, built)| i.is_empty() || now - *built > REINDEX) {
                index = Some((sessions::Index::build(&all_games(&state)), now));
            }
            let running = index.as_ref().map(|(i, _)| i.running()).unwrap_or_default();
            let playing = state.playing.lock().unwrap().clone();
            tracker.tick(&running, |id| playing.contains(id), now, step, crate::now())
        } else {
            index = None;
            tracker.end_all()
        };
        for event in events {
            match event {
                sessions::Event::Started(id) => {
                    state.playing.lock().unwrap().insert(id.clone());
                    let _ = app.emit("session-started", &id);
                }
                sessions::Event::Ended { id, start, minutes } => finish_session(&app, &id, start, minutes),
            }
        }
    }
}

/// Stops (or resumes) timing a game when it's started outside the hub.
#[tauri::command]
fn set_untracked(state: State<'_, AppState>, id: String, untracked: bool) -> Result<Vec<Game>, String> {
    {
        let mut lib = state.library.lock().unwrap();
        let entry = lib.overrides.entry(id.clone()).or_default();
        entry.untracked = untracked;
        if entry.is_empty() {
            lib.overrides.remove(&id);
        }
        lib.save(&state.library_path)?;
    }
    Ok(all_games(&state))
}

// ---------- Updates ----------

/// A newer version on GitHub, for the page to offer.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateInfo {
    version: String,
    current: String,
    notes: Option<String>,
    /// Unix seconds.
    date: Option<i64>,
}

/// The updater, reading GitHub's latest release. LAUNCHER_HUB_UPDATE_URL
/// points it elsewhere for testing; whatever it finds must still be signed
/// with the project's key.
fn updater(app: &tauri::AppHandle) -> Result<tauri_plugin_updater::Updater, String> {
    use tauri_plugin_updater::UpdaterExt;
    let mut builder = app.updater_builder();
    if let Ok(url) = std::env::var("LAUNCHER_HUB_UPDATE_URL") {
        let url: tauri::Url = url.parse().map_err(|e| format!("LAUNCHER_HUB_UPDATE_URL: {e}"))?;
        builder = builder.endpoints(vec![url]).map_err(|e| e.to_string())?;
    }
    builder.build().map_err(|e| e.to_string())
}

/// Asks GitHub whether a newer version is out.
#[tauri::command]
async fn check_update(app: tauri::AppHandle, state: State<'_, AppState>) -> Result<Option<UpdateInfo>, String> {
    let update = updater(&app)?.check().await.map_err(|e| format!("Couldn't check for updates: {e}"))?;
    let info = update.as_ref().map(|u| UpdateInfo {
        version: u.version.clone(),
        current: u.current_version.clone(),
        notes: u.body.clone().filter(|b| !b.trim().is_empty()),
        date: u.date.map(|d| d.unix_timestamp()),
    });
    *state.update.lock().unwrap() = update;
    Ok(info)
}

/// Downloads the update found by `check_update`, checks its signature, and
/// runs its installer, which closes the hub and opens the new version.
/// Sends "update-progress" ({ done, total } in bytes) while downloading.
#[tauri::command]
async fn install_update(app: tauri::AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let update = state.update.lock().unwrap().take().ok_or("No update is waiting. Check for updates first.")?;
    let progress = app.clone();
    let mut done = 0u64;
    let bytes = update
        .download(
            move |chunk, total| {
                done += chunk as u64;
                let _ = progress.emit("update-progress", serde_json::json!({ "done": done, "total": total }));
            },
            || {},
        )
        .await
        .map_err(|e| match e {
            tauri_plugin_updater::Error::Minisign(_) | tauri_plugin_updater::Error::SignatureUtf8(_) => {
                "The download doesn't carry this project's signature, so it wasn't installed.".to_string()
            }
            e => format!("Couldn't download the update: {e}"),
        })?;
    update.install(bytes).map_err(|e| format!("Couldn't install the update: {e}"))?;
    app.restart();
}

/// Your collections, in the order you made them.
#[tauri::command]
fn list_collections(state: State<'_, AppState>) -> Vec<library::Collection> {
    state.library.lock().unwrap().collections.clone()
}

/// Makes a collection, holding `ids` to start with. Returns its id.
#[tauri::command]
fn create_collection(state: State<'_, AppState>, name: String, ids: Vec<String>) -> Result<String, String> {
    let mut lib = state.library.lock().unwrap();
    let id = new_id();
    lib.create_collection(id.clone(), &name, ids)?;
    lib.save(&state.library_path)?;
    Ok(id)
}

#[tauri::command]
fn rename_collection(state: State<'_, AppState>, id: String, name: String) -> Result<Vec<Game>, String> {
    {
        let mut lib = state.library.lock().unwrap();
        lib.rename_collection(&id, &name)?;
        lib.save(&state.library_path)?;
    }
    Ok(all_games(&state))
}

/// Deletes a collection; its games stay in the library.
#[tauri::command]
fn delete_collection(state: State<'_, AppState>, id: String) -> Result<Vec<Game>, String> {
    {
        let mut lib = state.library.lock().unwrap();
        lib.delete_collection(&id);
        lib.save(&state.library_path)?;
    }
    Ok(all_games(&state))
}

/// Puts games in a collection (`add`), or takes them out.
#[tauri::command]
fn set_in_collection(state: State<'_, AppState>, id: String, ids: Vec<String>, add: bool) -> Result<Vec<Game>, String> {
    {
        let mut lib = state.library.lock().unwrap();
        lib.set_in_collection(&id, ids, add)?;
        lib.save(&state.library_path)?;
    }
    Ok(all_games(&state))
}

/// The playtime history for the Stats page: when it starts, and each
/// stretch of play (`t` Unix seconds, game `id`, `m` minutes).
#[derive(Serialize)]
struct HistoryView {
    since: i64,
    entries: Vec<history::Entry>,
}

#[tauri::command]
fn playtime_history(state: State<'_, AppState>) -> HistoryView {
    let h = state.history.lock().unwrap();
    HistoryView { since: h.since, entries: h.entries.clone() }
}

/// Ids of the games whose sessions are being timed right now.
#[tauri::command]
fn playing_now(state: State<'_, AppState>) -> Vec<String> {
    state.playing.lock().unwrap().iter().cloned().collect()
}

#[tauri::command]
fn open_install_dir(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let game = find_game(&state, &id)?;
    let dir = match (&game.install_dir, &game.launch) {
        (Some(d), _) => PathBuf::from(d),
        (None, Launch::Program { path, .. }) => Path::new(path).parent().map(Path::to_path_buf).unwrap_or_default(),
        _ => return Err("This game has no folder on disk.".into()),
    };
    if !dir.is_dir() {
        return Err(format!("Folder not found: {}", dir.display()));
    }
    launch::open_with_shell(&dir.to_string_lossy())
}

/// Copies a local image into the covers folder (the only local folder the
/// page may load images from besides Steam's cache) and returns its new path.
/// URLs and images already in the folder pass through unchanged.
fn import_cover(covers_dir: &Path, cover: &str) -> Result<Option<String>, String> {
    if cover.is_empty() {
        return Ok(None);
    }
    if cover.starts_with("https://") || cover.starts_with("http://") {
        return Ok(Some(cover.to_string()));
    }
    let src = Path::new(cover);
    if src.starts_with(covers_dir) {
        return Ok(Some(cover.to_string()));
    }
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .filter(|e| ["png", "jpg", "jpeg", "webp", "gif", "bmp"].contains(&e.as_str()))
        .ok_or("The cover must be a PNG, JPG, WEBP, GIF or BMP image.")?;
    fs::create_dir_all(covers_dir).map_err(|e| e.to_string())?;
    let dest = covers_dir.join(format!("{}.{ext}", new_id()));
    fs::copy(src, &dest).map_err(|e| format!("Could not copy the cover image: {e}"))?;
    Ok(Some(dest.to_string_lossy().to_string()))
}

/// Deletes a cover file from the covers folder once nothing uses it.
fn remove_cover_if_unused(covers_dir: &Path, lib: &Library, cover: &str) {
    if Path::new(cover).starts_with(covers_dir) && !lib.cover_in_use(cover) {
        let _ = fs::remove_file(cover);
    }
}

fn main() {
    tauri::Builder::default()
        // First: a second copy only brings this one to the front, then quits.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| tray::show_main(app)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let data = app.path().app_data_dir()?;
            let library_path = data.join("library.json");
            app.manage(AppState {
                library: Mutex::new(Library::load(&library_path)),
                library_path,
                covers_dir: data.join("covers"),
                scan_cache_path: data.join("scan-cache.json"),
                scanned: Mutex::new(Vec::new()),
                info_cache: Mutex::new(
                    fs::read_to_string(data.join("info-cache.json"))
                        .ok()
                        .and_then(|t| serde_json::from_str(&t).ok())
                        .unwrap_or_default(),
                ),
                info_cache_path: data.join("info-cache.json"),
                steam_rarity: Mutex::new(HashMap::new()),
                art_dir: data.join("rom-art"),
                playing: Mutex::new(HashSet::new()),
                update: Mutex::new(None),
                history: Mutex::new(history::History::load(&data.join("playtime-history.json"))),
                history_path: data.join("playtime-history.json"),
            });
            // Cached games may show Steam's local art before the first scan.
            allow_steam_art(app.handle());
            let handle = app.handle().clone();
            std::thread::spawn(move || watch_outside_sessions(handle));
            tray::create(app.handle())?;
            // Started with Windows: stay in the tray until you open it.
            if !std::env::args().any(|a| a == "--tray") {
                tray::show_main(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing keeps the hub in the tray (timing games), unless you
            // turned that off in Settings.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let state = window.app_handle().state::<AppState>();
                let to_tray = state.library.lock().unwrap().settings.close_to_tray;
                if to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                    let _ = window.app_handle().emit("hidden-to-tray", ());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            cached_library,
            current_library,
            game_details,
            game_achievements,
            scan_library,
            get_settings,
            save_settings,
            open_steam_key_page,
            save_custom_game,
            delete_custom_game,
            toggle_favorite,
            save_override,
            reset_override,
            set_hidden,
            bulk_update,
            launch_game,
            playing_now,
            get_autostart,
            set_autostart,
            set_untracked,
            playtime_history,
            check_update,
            open_sgdb_key_page,
            art_search,
            art_images,
            set_art,
            install_update,
            list_collections,
            create_collection,
            rename_collection,
            delete_collection,
            set_in_collection,
            open_install_dir,
            emulator_presets,
            get_emulators,
            save_emulator,
            delete_emulator,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the launcher");
}
