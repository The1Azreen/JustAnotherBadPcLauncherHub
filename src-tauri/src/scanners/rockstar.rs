//! Rockstar Games Launcher: each game it installs gets an uninstall entry run
//! by the launcher, `"...\Rockstar Games\Launcher\uninstall.exe" -uninstall=gta5`,
//! with the game's folder as `InstallLocation`. The launcher starts a game
//! from its folder: `Launcher.exe -launchTitleInFolder "<folder>"`.

use std::path::Path;

use super::Uninstall;
use crate::model::{Game, Launch, Source};

pub fn scan() -> Result<Vec<Game>, String> {
    Ok(super::uninstall_entries().iter().filter_map(game_from_entry).filter(|g| g.install_dir.as_deref().is_some_and(|d| Path::new(d).is_dir())).collect())
}

fn game_from_entry(u: &Uninstall) -> Option<Game> {
    let program = super::command_program(&u.command);
    let launcher = Path::new(&program).parent()?;
    if !program.to_lowercase().ends_with(r"rockstar games\launcher\uninstall.exe") {
        return None;
    }
    let title_id = super::command_arg(&u.command, "-uninstall")?;
    // The launcher's own entry, and Social Club's.
    if matches!(title_id.to_lowercase().as_str(), "launcher" | "rgl" | "socialclub") || u.dir.is_empty() {
        return None;
    }
    let dir = u.dir.trim_end_matches('\\').to_string();
    Some(Game {
        id: format!("rockstar:{title_id}"),
        source: Source::Rockstar,
        title: if u.name.is_empty() { title_id.clone() } else { u.name.clone() },
        platform: "PC".into(),
        launch: Launch::Program {
            path: launcher.join("Launcher.exe").to_string_lossy().to_string(),
            args: format!("-launchTitleInFolder \"{dir}\""),
            cwd: String::new(),
        },
        install_dir: Some(dir),
        installed: true,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn games_come_from_the_launchers_uninstall_entries() {
        let gta = Uninstall {
            key: "{5EFC6C07-6B87-43FC-9524-F9E967241741}".into(),
            name: "Grand Theft Auto V".into(),
            dir: r"D:\Games\Grand Theft Auto V\".into(),
            command: r#""C:\Program Files\Rockstar Games\Launcher\uninstall.exe" -uninstall=gta5"#.into(),
        };
        let g = game_from_entry(&gta).unwrap();
        assert_eq!(g.id, "rockstar:gta5");
        assert_eq!(g.title, "Grand Theft Auto V");
        assert_eq!(g.install_dir.as_deref(), Some(r"D:\Games\Grand Theft Auto V"));
        let Launch::Program { path, args, .. } = g.launch else { panic!() };
        assert_eq!(path, r"C:\Program Files\Rockstar Games\Launcher\Launcher.exe");
        assert_eq!(args, r#"-launchTitleInFolder "D:\Games\Grand Theft Auto V""#);

        let launcher = Uninstall { command: r#""C:\Program Files\Rockstar Games\Launcher\uninstall.exe" -uninstall=launcher"#.into(), ..gta.clone() };
        assert!(game_from_entry(&launcher).is_none());
        let other = Uninstall { command: r#""C:\Program Files\Other\uninstall.exe" -uninstall=gta5"#.into(), ..gta };
        assert!(game_from_entry(&other).is_none());
    }
}
