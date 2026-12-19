//! One module per launcher. Each `scan()` returns the installed games it
//! finds, an empty list when that launcher is not installed, or an error to
//! show the user. To add a launcher, add a module and a line in `SCANNERS`.
//!
//! Owned-but-not-installed games come from GOG Galaxy's synced libraries and
//! the Steam Web API, and are merged in by id: an installed copy always wins.

pub mod achievements;
mod amazon;
mod battlenet;
mod ea;
pub mod emulators;
mod epic;
mod galaxy;
mod gog;
mod itch;
pub mod steam;
mod riot;
mod rockstar;
mod rom_art;
mod steam_api;
mod ubisoft;
mod vdf;
mod xbox;

use std::collections::HashMap;
use std::path::Path;

use crate::library::Settings;
use crate::model::Game;

type Scanner = fn() -> Result<Vec<Game>, String>;

const SCANNERS: &[(&str, Scanner)] = &[
    ("Steam", steam::scan),
    ("Epic", epic::scan),
    ("GOG", gog::scan),
    ("Ubisoft", ubisoft::scan),
    ("EA app", ea::scan),
    ("Xbox", xbox::scan),
    ("Amazon Games", amazon::scan),
    ("Battle.net", battlenet::scan),
    ("Rockstar", rockstar::scan),
    ("Riot", riot::scan),
    ("itch", itch::scan),
];

pub use galaxy::summary as galaxy_summary;
pub use steam_api::store_details as steam_store_details;

/// A game you own, with the ids of the same game on other stores.
pub struct Owned {
    pub game: Game,
    pub aliases: Vec<String>,
}

pub struct ScanResult {
    pub games: Vec<Game>,
    pub warnings: Vec<String>,
}

/// Scans every launcher, the accounts in `settings`, and the folders of
/// each emulator. `art_dir` keeps the lists of emulated games' box art.
pub fn scan_all(settings: &Settings, emulators: &[emulators::Emulator], art_dir: &Path) -> ScanResult {
    let mut games = Vec::new();
    let mut warnings = Vec::new();
    for (name, scan) in SCANNERS {
        match scan() {
            Ok(found) => games.extend(found),
            Err(err) => warnings.push(format!("{name}: {err}")),
        }
    }
    drop_same_folder(&mut games);

    let mut owned = Vec::new();
    if settings.use_galaxy {
        match galaxy::owned() {
            Ok(found) => owned.extend(found),
            Err(err) => warnings.push(format!("GOG Galaxy: {err}")),
        }
    }
    let (key, profile) = (settings.steam_api_key.trim(), settings.steam_profile.trim());
    if !key.is_empty() && !profile.is_empty() {
        match steam_api::owned(key, profile, steam::root().as_deref()) {
            Ok(found) => owned.extend(found),
            Err(err) => warnings.push(format!("Steam account: {err}")),
        }
    }
    merge_owned(&mut games, owned);
    games.extend(emulators::scan(emulators, art_dir, &mut warnings));

    // Steam's own records cover games installed or not, with or without a key.
    let steam_times = steam::local_playtimes();
    for g in games.iter_mut().filter(|g| g.source == crate::model::Source::Steam) {
        if let Some((minutes, last)) = g.id.strip_prefix("steam:").and_then(|id| steam_times.get(id)) {
            g.playtime_minutes = g.playtime_minutes.max(*minutes);
            g.last_played = g.last_played.max(*last);
        }
    }
    achievements::fill_progress(&mut games, settings.use_galaxy);
    ScanResult { games, warnings }
}

/// Adds owned games that are not installed. Where a game is both (on the
/// same store, or on another store Galaxy groups with it), the installed
/// entry stays and gains the owned one's cover as a fallback.
fn merge_owned(games: &mut Vec<Game>, owned: Vec<Owned>) {
    let mut index: HashMap<String, usize> = games.iter().enumerate().map(|(i, g)| (g.id.clone(), i)).collect();
    // Installed games whose launcher gives no id the owned list shares (EA's
    // install data has no offer id) still meet their owned entry by title,
    // on the same store only.
    let by_title: HashMap<(crate::model::Source, String), usize> =
        games.iter().enumerate().map(|(i, g)| ((g.source, title_key(&g.title)), i)).collect();
    for Owned { game, aliases } in owned {
        let found = std::iter::once(&game.id)
            .chain(&aliases)
            .find_map(|id| index.get(id).copied())
            .or_else(|| by_title.get(&(game.source, title_key(&game.title))).copied());
        match found {
            Some(i) => {
                let existing = &mut games[i];
                if game.source != existing.source && !existing.also_on.contains(&game.source) {
                    existing.also_on.push(game.source);
                }
                if existing.info.is_empty() && !game.info.is_empty() {
                    existing.info = game.info;
                }
                // Playtime is per store: only the same store's record counts.
                if game.source == existing.source {
                    existing.playtime_minutes = existing.playtime_minutes.max(game.playtime_minutes);
                    existing.last_played = existing.last_played.max(game.last_played);
                }
                // An installed Xbox game only has its small package logo:
                // the store's box art goes first.
                let at = if existing.source == crate::model::Source::Xbox { 0 } else { existing.covers.len() };
                let new: Vec<String> = game.covers.into_iter().filter(|c| !existing.covers.contains(c)).collect();
                existing.covers.splice(at..at, new);
                let banners: Vec<String> = game.banners.into_iter().filter(|b| !existing.banners.contains(b)).collect();
                existing.banners.extend(banners);
            }
            None => {
                index.insert(game.id.clone(), games.len());
                games.push(game);
            }
        }
    }
}

/// A game bought on one store and run by its publisher's launcher (a Rockstar
/// or EA game from Steam) can be listed by both, in one folder: the first
/// scanner's entry, the store's, stays.
fn drop_same_folder(games: &mut Vec<Game>) {
    let mut seen = std::collections::HashSet::new();
    games.retain(|g| match g.install_dir.as_deref() {
        Some(dir) if !dir.is_empty() => seen.insert(dir.trim_end_matches(['\\', '/']).to_lowercase()),
        _ => true,
    });
}

/// A title reduced to lowercase letters and digits, so "Apex Legends™" and
/// "APEX LEGENDS" match.
fn title_key(title: &str) -> String {
    title.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

#[cfg(windows)]
pub(crate) fn reg_string(hive: winreg::HKEY, path: &str, value: &str) -> Option<String> {
    winreg::RegKey::predef(hive).open_subkey(path).ok()?.get_value(value).ok()
}

/// A program's entry in Windows' list of installed programs.
#[derive(Debug, Default, Clone)]
pub(crate) struct Uninstall {
    /// The registry key's own name, such as `Riot Game valorant.live`.
    pub key: String,
    pub name: String,
    pub dir: String,
    pub command: String,
}

/// Every uninstall entry, machine-wide (both registry views) and the user's own.
#[cfg(windows)]
pub(crate) fn uninstall_entries() -> Vec<Uninstall> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    const PATH: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    const WOW: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";
    [(HKEY_LOCAL_MACHINE, WOW), (HKEY_LOCAL_MACHINE, PATH), (HKEY_CURRENT_USER, PATH)]
        .into_iter()
        .flat_map(|(hive, path)| reg_subkeys(hive, path))
        .map(|(key, k)| {
            let get = |v: &str| k.get_value::<String, _>(v).unwrap_or_default().trim().trim_matches('"').to_string();
            Uninstall { key, name: get("DisplayName"), dir: get("InstallLocation"), command: k.get_value("UninstallString").unwrap_or_default() }
        })
        .collect()
}

#[cfg(not(windows))]
pub(crate) fn uninstall_entries() -> Vec<Uninstall> {
    Vec::new()
}

/// The program at the start of a command line, quoted or not.
pub(crate) fn command_program(command: &str) -> String {
    let c = command.trim();
    match c.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or_default().to_string(),
        None => c.split_whitespace().next().unwrap_or_default().to_string(),
    }
}

/// The value of `name=value` (or `name="value"`) in a command line, such as
/// `--uid=fenris` with `name` `--uid`.
pub(crate) fn command_arg(command: &str, name: &str) -> Option<String> {
    let at = command.find(&format!("{name}="))? + name.len() + 1;
    let rest = &command[at..];
    let value = match rest.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next()?,
        None => rest.split_whitespace().next()?,
    };
    (!value.is_empty()).then(|| value.to_string())
}

/// The subkeys of a registry key, by name; empty if the key does not exist.
#[cfg(windows)]
pub(crate) fn reg_subkeys(hive: winreg::HKEY, path: &str) -> Vec<(String, winreg::RegKey)> {
    let Ok(key) = winreg::RegKey::predef(hive).open_subkey(path) else {
        return Vec::new();
    };
    key.enum_keys()
        .flatten()
        .filter_map(|name| key.open_subkey(&name).ok().map(|k| (name, k)))
        .collect()
}

#[cfg(test)]
mod tests {
    /// Prints what the scanners find on this machine:
    /// `cargo test print_local_scan -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn print_local_scan() {
        let settings = crate::library::Settings::default();
        let result = super::scan_all(&settings, &[], &std::env::temp_dir());
        let installed = result.games.iter().filter(|g| g.installed).count();
        println!("{installed} installed, {} owned only", result.games.len() - installed);
        for g in result.games.iter().filter(|g| g.installed || g.playtime_minutes > 0) {
            println!("{:<18} {:<40} {:>6} min last={:?} year={:?} genres={:?} cover={:?} launch={:?}", g.id, g.title, g.playtime_minutes, g.last_played, g.info.year, g.info.genres, g.covers.first(), g.launch);
        }
        println!("{} games, warnings: {:?}", result.games.len(), result.warnings);
        for prefix in ["gog", "uplay"] {
            let g = super::galaxy::load(prefix);
            let sample = g.titles.iter().next();
            println!("Galaxy {prefix}: {} titles, {} covers, e.g. {sample:?}", g.titles.len(), g.covers.len());
        }
    }
}



#[cfg(test)]
mod folder_tests {
    use crate::model::{Game, Source};

    #[test]
    fn one_folder_keeps_the_first_launchers_entry() {
        let game = |id: &str, source, dir: &str| Game { id: id.into(), source, install_dir: Some(dir.into()), ..Default::default() };
        let mut games = vec![
            game("steam:271590", Source::Steam, r"D:\SteamLibrary\steamapps\common\Grand Theft Auto V"),
            game("rockstar:gta5", Source::Rockstar, r"D:\SteamLibrary\steamapps\common\grand theft auto v\"),
            game("riot:valorant", Source::Riot, r"C:\Riot Games\VALORANT\live"),
        ];
        super::drop_same_folder(&mut games);
        let ids: Vec<&str> = games.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, ["steam:271590", "riot:valorant"]);
    }
}
