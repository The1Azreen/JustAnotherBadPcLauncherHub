//! Ubisoft Connect: installed games are keys under
//! `HKLM\SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs\<id>` holding only
//! `InstallDir`. The title comes from the game's uninstall entry, then from
//! GOG Galaxy if it has one, then from the folder name.

use crate::model::{Game, Launch, Source};

#[cfg(windows)]
pub fn scan() -> Result<Vec<Game>, String> {
    use std::path::PathBuf;
    use winreg::enums::HKEY_LOCAL_MACHINE;

    let keys = super::reg_subkeys(HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs");
    if keys.is_empty() {
        return Ok(Vec::new()); // Ubisoft Connect not installed, or no games
    }
    let galaxy = super::galaxy::load("uplay");

    let mut games = Vec::new();
    for (id, key) in keys {
        let Ok(dir) = key.get_value::<String, _>("InstallDir") else { continue };
        let dir = PathBuf::from(dir.replace('/', "\\").trim_end_matches('\\'));
        if !dir.exists() {
            continue;
        }
        let release = format!("uplay_{id}");
        let title = super::reg_string(
            HKEY_LOCAL_MACHINE,
            &format!(r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Uplay Install {id}"),
            "DisplayName",
        )
        .or_else(|| galaxy.titles.get(&release).cloned())
        .or_else(|| dir.file_name().map(|n| n.to_string_lossy().to_string()))
        .unwrap_or_else(|| format!("Ubisoft game {id}"));

        games.push(Game {
            id: format!("ubisoft:{id}"),
            source: Source::Ubisoft,
            title,
            platform: "PC".into(),
            install_dir: Some(dir.to_string_lossy().to_string()),
            launch: Launch::Uri { uri: format!("uplay://launch/{id}/0") },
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
