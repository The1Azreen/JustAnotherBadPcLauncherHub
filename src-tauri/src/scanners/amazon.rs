//! Amazon Games (Prime Gaming): the app keeps its installs in
//! `%LOCALAPPDATA%\Amazon Games\Data\Games\Sql\GameInstallInfo.sqlite`, one
//! row per game it has ever installed, with `Installed` set while it still is.
//! Last played is in `GameInstallMetadataInfo.sqlite`. Ids are the ones GOG
//! Galaxy uses (`amazon_amzn1.adg.product...`), so covers come from Galaxy
//! and the owned entry shares the card.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use crate::model::{Game, Launch, Source};

pub fn scan() -> Result<Vec<Game>, String> {
    let Some(dir) = data_dir() else { return Ok(Vec::new()) };
    let installs = dir.join("GameInstallInfo.sqlite");
    if !installs.is_file() {
        return Ok(Vec::new()); // Amazon Games not installed
    }
    let rows = read_installs(&installs).map_err(|e| format!("could not read its game list ({e})"))?;
    let last_played = read_last_played(&dir.join("GameInstallMetadataInfo.sqlite")).unwrap_or_default();
    let galaxy = super::galaxy::load("amazon");

    Ok(rows
        .into_iter()
        .filter(|r| Path::new(&r.dir).is_dir())
        .map(|r| {
            let release = format!("amazon_{}", r.id);
            let (minutes, galaxy_last, info) = galaxy.details(&release);
            Game {
                id: format!("amazon:{}", r.id),
                source: Source::Amazon,
                title: r.title,
                platform: "PC".into(),
                install_dir: Some(r.dir),
                launch: Launch::Uri { uri: format!("amazon-games://play/{}", r.id) },
                covers: galaxy.covers.get(&release).cloned().into_iter().collect(),
                banners: galaxy.banners.get(&release).cloned().into_iter().collect(),
                playtime_minutes: minutes,
                last_played: last_played.get(&r.id).copied().max(galaxy_last),
                info,
                installed: true,
                ..Default::default()
            }
        })
        .collect())
}

fn data_dir() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(local).join(r"Amazon Games\Data\Games\Sql"))
}

fn open(path: &Path) -> rusqlite::Result<Connection> {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
}

struct Install {
    id: String,
    title: String,
    dir: String,
}

fn read_installs(path: &Path) -> rusqlite::Result<Vec<Install>> {
    let conn = open(path)?;
    let mut stmt = conn.prepare(
        "SELECT Id, ProductTitle, InstallDirectory FROM DbSet
         WHERE Installed = 1 AND InstallDirectory IS NOT NULL AND InstallDirectory <> ''",
    )?;
    let rows = stmt.query_map([], |row| {
        let id: String = row.get(0)?;
        let title: Option<String> = row.get(1)?;
        let dir: String = row.get(2)?;
        let title = title.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| folder_name(&dir));
        Ok(Install { id, title, dir })
    })?;
    rows.collect()
}

/// Game id -> last played; the app writes year 1 for never.
fn read_last_played(path: &Path) -> rusqlite::Result<HashMap<String, i64>> {
    let conn = open(path)?;
    let mut stmt = conn.prepare("SELECT Id, LastPlayed FROM DbSet WHERE LastPlayed IS NOT NULL")?;
    let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
    Ok(rows.flatten().filter_map(|(id, when)| Some((id, crate::model::parse_utc(&when).filter(|t| *t > 0)?))).collect())
}

fn folder_name(dir: &str) -> String {
    Path::new(dir).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| dir.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_installs_and_last_played() {
        let dir = std::env::temp_dir().join(format!("hub-amazon-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (installs, meta) = (dir.join("GameInstallInfo.sqlite"), dir.join("GameInstallMetadataInfo.sqlite"));
        for f in [&installs, &meta] {
            let _ = std::fs::remove_file(f);
        }
        // The tables as the Amazon Games app creates them (trimmed).
        Connection::open(&installs)
            .unwrap()
            .execute_batch(
                r#"CREATE TABLE DbSet (Id TEXT NOT NULL PRIMARY KEY, InstallDate TEXT, InstallDirectory TEXT,
                       Installed INTEGER NOT NULL, ProductAsin TEXT, ProductTitle TEXT);
                   INSERT INTO DbSet VALUES ('amzn1.adg.product.aaa', '2024-04-06T10:25:54Z', 'D:\Amazon Games\Library\Baldur''s Gate', 1, 'B0B', 'Baldur''s Gate: Enhanced Edition');
                   INSERT INTO DbSet VALUES ('amzn1.adg.product.bbb', NULL, 'D:\Amazon Games\Library\Gone', 0, NULL, 'Uninstalled');"#,
            )
            .unwrap();
        Connection::open(&meta)
            .unwrap()
            .execute_batch(
                "CREATE TABLE DbSet (Id TEXT NOT NULL PRIMARY KEY, LastKnownLatestVersion TEXT, LastPlayed TEXT);
                 INSERT INTO DbSet VALUES ('amzn1.adg.product.aaa', 'x', '2025-01-02T11:15:09.1322809Z');
                 INSERT INTO DbSet VALUES ('amzn1.adg.product.bbb', 'y', '0001-01-01 00:00:00');",
            )
            .unwrap();

        let rows = read_installs(&installs).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].id.as_str(), rows[0].title.as_str()), ("amzn1.adg.product.aaa", "Baldur's Gate: Enhanced Edition"));
        let played = read_last_played(&meta).unwrap();
        assert_eq!(played.get("amzn1.adg.product.aaa"), crate::model::parse_utc("2025-01-02 11:15:09").as_ref());
        assert!(!played.contains_key("amzn1.adg.product.bbb"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_the_real_files_when_there_are_some() {
        let Some(dir) = data_dir().filter(|d| d.join("GameInstallInfo.sqlite").is_file()) else { return };
        read_installs(&dir.join("GameInstallInfo.sqlite")).unwrap();
        read_last_played(&dir.join("GameInstallMetadataInfo.sqlite")).unwrap();
    }
}
