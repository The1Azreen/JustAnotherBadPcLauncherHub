//! GOG: every installed game (installed by Galaxy or by an offline installer)
//! has a key under `HKLM\SOFTWARE\WOW6432Node\GOG.com\Games\<gameID>`.

use crate::model::{Game, Launch, Source};

#[cfg(windows)]
pub fn scan() -> Result<Vec<Game>, String> {
    use std::path::Path;
    use winreg::enums::HKEY_LOCAL_MACHINE;

    let keys = super::reg_subkeys(HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\GOG.com\Games");
    if keys.is_empty() {
        return Ok(Vec::new()); // no GOG games installed
    }
    let galaxy = super::galaxy::load("gog");
    let galaxy_exe = super::reg_string(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\WOW6432Node\GOG.com\GalaxyClient\paths",
        "client",
    )
    .map(|dir| Path::new(&dir).join("GalaxyClient.exe"))
    .filter(|exe| exe.exists());

    let mut games = Vec::new();
    for (id, key) in keys {
        let val = |name: &str| key.get_value::<String, _>(name).unwrap_or_default();
        // DLC and add-ons are registered too, pointing at their base game.
        if !val("dependsOn").trim().is_empty() {
            continue;
        }
        let game_id = Some(val("gameID")).filter(|s| !s.is_empty()).unwrap_or(id);
        let path = val("path");
        if path.is_empty() || !Path::new(&path).exists() {
            continue; // stale entry for a game whose folder was deleted
        }
        let release = format!("gog_{game_id}");
        let title = Some(val("gameName"))
            .filter(|s| !s.is_empty())
            .or_else(|| galaxy.titles.get(&release).cloned())
            .unwrap_or_else(|| game_id.clone());

        // Through Galaxy when it is installed, for cloud saves, playtime and the
        // overlay; otherwise straight to the game's exe (GOG games are DRM-free).
        let exe = val("exe");
        let launch = match &galaxy_exe {
            Some(galaxy) => Launch::Program {
                path: galaxy.to_string_lossy().to_string(),
                args: format!("/command=runGame /gameId={game_id} /path=\"{path}\""),
                cwd: String::new(),
            },
            None if !exe.is_empty() => Launch::Program {
                path: exe,
                args: val("launchParam"),
                cwd: val("workingDir"),
            },
            None => Launch::None,
        };

        games.push(Game {
            id: format!("gog:{game_id}"),
            source: Source::Gog,
            title,
            platform: "PC".into(),
            install_dir: Some(path),
            launch,
            covers: galaxy.covers.get(&release).cloned().into_iter().collect(),
            banners: galaxy.banners.get(&release).cloned().into_iter().collect(),
            playtime_minutes: galaxy.details(&release).0,
            last_played: galaxy.details(&release).1,
            info: galaxy.details(&release).2,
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

#[cfg(not(windows))]
pub fn scan() -> Result<Vec<Game>, String> {
    Ok(Vec::new())
}
