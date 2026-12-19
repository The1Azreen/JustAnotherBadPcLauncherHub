//! Riot Games: the Riot Client gives each game an uninstall entry for the
//! user, named `Riot Game <product>.<patchline>`, whose command is
//! `RiotClientServices.exe --uninstall-product=valorant --uninstall-patchline=live`.
//! The same program starts it with `--launch-product` and `--launch-patchline`.

use std::path::Path;

use super::Uninstall;
use crate::model::{Game, Launch, Source};

pub fn scan() -> Result<Vec<Game>, String> {
    Ok(super::uninstall_entries()
        .iter()
        .filter_map(game_from_entry)
        .filter(|g| g.install_dir.as_deref().is_some_and(|d| Path::new(d).is_dir()))
        .collect())
}

fn game_from_entry(u: &Uninstall) -> Option<Game> {
    if !u.key.starts_with("Riot Game ") {
        return None;
    }
    let client = super::command_program(&u.command);
    let product = super::command_arg(&u.command, "--uninstall-product")?;
    let patchline = super::command_arg(&u.command, "--uninstall-patchline").unwrap_or_else(|| "live".into());
    if client.is_empty() || u.dir.is_empty() {
        return None;
    }
    Some(Game {
        // The live game is the one most people have; other patchlines (PBE) are their own entry.
        id: if patchline == "live" { format!("riot:{product}") } else { format!("riot:{product}.{patchline}") },
        source: Source::Riot,
        title: if u.name.is_empty() { product.clone() } else { u.name.clone() },
        platform: "PC".into(),
        install_dir: Some(u.dir.trim_end_matches('\\').to_string()),
        launch: Launch::Program {
            path: client,
            args: format!("--launch-product={product} --launch-patchline={patchline}"),
            cwd: String::new(),
        },
        installed: true,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn games_come_from_the_riot_clients_uninstall_entries() {
        let valorant = Uninstall {
            key: "Riot Game valorant.live".into(),
            name: "VALORANT".into(),
            dir: r"C:\Riot Games\VALORANT\live".into(),
            command: r#""C:\Riot Games\Riot Client\RiotClientServices.exe" --uninstall-product=valorant --uninstall-patchline=live"#.into(),
        };
        let g = game_from_entry(&valorant).unwrap();
        assert_eq!((g.id.as_str(), g.title.as_str()), ("riot:valorant", "VALORANT"));
        let Launch::Program { path, args, .. } = g.launch else { panic!() };
        assert_eq!(path, r"C:\Riot Games\Riot Client\RiotClientServices.exe");
        assert_eq!(args, "--launch-product=valorant --launch-patchline=live");

        let pbe = Uninstall {
            key: "Riot Game league_of_legends.pbe".into(),
            command: r#""C:\Riot Games\Riot Client\RiotClientServices.exe" --uninstall-product=league_of_legends --uninstall-patchline=pbe"#.into(),
            ..valorant.clone()
        };
        assert_eq!(game_from_entry(&pbe).unwrap().id, "riot:league_of_legends.pbe");
        assert!(game_from_entry(&Uninstall { key: "Riot Vanguard".into(), ..valorant }).is_none());
    }
}
