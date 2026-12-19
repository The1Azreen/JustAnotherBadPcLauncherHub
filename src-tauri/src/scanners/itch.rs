//! itch.io: the itch app keeps everything in `%APPDATA%\itch\db\butler.db`.
//! An install is a "cave": its game, its install location (a folder the user
//! picked) plus folder name, or a custom folder, how long it has run and when
//! it was last touched. The app starts one with `itch://caves/<id>/launch`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use crate::model::{Game, Launch, Source};

pub fn scan() -> Result<Vec<Game>, String> {
    let Some(appdata) = std::env::var_os("APPDATA") else { return Ok(Vec::new()) };
    let db = PathBuf::from(appdata).join(r"itch\db\butler.db");
    if !db.is_file() {
        return Ok(Vec::new()); // the itch app not installed
    }
    let caves = read(&db).map_err(|e| format!("could not read its game list ({e})"))?;
    Ok(caves.into_iter().filter(|c| c.dir.is_dir()).map(Cave::into_game).collect())
}

#[derive(Debug)]
struct Cave {
    id: String,
    title: String,
    cover: Option<String>,
    dir: PathBuf,
    seconds_run: i64,
    last_touched: Option<String>,
}

impl Cave {
    fn into_game(self) -> Game {
        Game {
            id: format!("itch:{}", self.id),
            source: Source::Itch,
            title: self.title,
            platform: "PC".into(),
            install_dir: Some(self.dir.to_string_lossy().to_string()),
            launch: Launch::Uri { uri: format!("itch://caves/{}/launch", self.id) },
            // itch's covers are landscape (315x250): the card crops them, the page shows them whole.
            covers: self.cover.iter().cloned().collect(),
            banners: self.cover.into_iter().collect(),
            playtime_minutes: u64::try_from(self.seconds_run / 60).unwrap_or(0),
            last_played: self.last_touched.as_deref().and_then(crate::model::parse_utc),
            installed: true,
            ..Default::default()
        }
    }
}

fn read(db: &Path) -> rusqlite::Result<Vec<Cave>> {
    let conn = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    let columns = |table: &str| -> rusqlite::Result<HashSet<String>> {
        let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
        let names = stmt.query_map([], |r| r.get::<_, String>(1))?;
        names.collect()
    };
    let (caves, games) = (columns("caves")?, columns("games")?);
    // Columns some versions lack read as NULL.
    let pick = |have: &HashSet<String>, table: &str, col: &str| {
        if have.contains(col) { format!("{table}.{col}") } else { "NULL".to_string() }
    };
    let sql = format!(
        "SELECT caves.id, games.title, {cover}, {still}, install_locations.path, {folder}, {custom}, {seconds}, {touched}
         FROM caves JOIN games ON games.id = caves.game_id
         LEFT JOIN install_locations ON install_locations.id = caves.install_location_id",
        cover = pick(&games, "games", "cover_url"),
        still = pick(&games, "games", "still_cover_url"),
        folder = pick(&caves, "caves", "install_folder_name"),
        custom = pick(&caves, "caves", "custom_install_folder"),
        seconds = pick(&caves, "caves", "seconds_run"),
        touched = pick(&caves, "caves", "last_touched_at"),
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |r| {
        let text = |i: usize| r.get::<_, Option<String>>(i).map(|v| v.filter(|s| !s.trim().is_empty()));
        let (location, folder, custom) = (text(4)?, text(5)?, text(6)?);
        let dir = match (custom, location, folder) {
            (Some(custom), _, _) => PathBuf::from(custom),
            (None, Some(location), Some(folder)) => Path::new(&location).join(folder),
            _ => PathBuf::new(),
        };
        Ok(Cave {
            id: text(0)?.unwrap_or_default(),
            title: text(1)?.unwrap_or_default(),
            // A still image over an animated GIF.
            cover: text(3)?.or(text(2)?),
            dir,
            seconds_run: r.get::<_, Option<i64>>(7)?.unwrap_or(0),
            last_touched: text(8)?,
        })
    })?;
    Ok(rows.flatten().filter(|c| !c.id.is_empty() && !c.title.is_empty()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_caves_from_the_itch_database() {
        let dir = std::env::temp_dir().join(format!("hub-itch-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("lib").join("celeste")).unwrap();
        let db = dir.join("butler.db");
        let _ = std::fs::remove_file(&db);
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch(&format!(
            "CREATE TABLE games (id INTEGER PRIMARY KEY, title TEXT, cover_url TEXT, still_cover_url TEXT);
             CREATE TABLE install_locations (id TEXT PRIMARY KEY, path TEXT);
             CREATE TABLE caves (id TEXT PRIMARY KEY, game_id INTEGER, install_location_id TEXT,
                                 install_folder_name TEXT, seconds_run INTEGER, last_touched_at DATETIME);
             INSERT INTO games VALUES (1, 'Celeste Classic', 'https://img.itch.zone/a.gif', 'https://img.itch.zone/a.png');
             INSERT INTO install_locations VALUES ('loc', '{}');
             INSERT INTO caves VALUES ('cave-1', 1, 'loc', 'celeste', 5400, '2026-03-01 10:00:00.5+00:00');",
            dir.join("lib").display()
        ))
        .unwrap();
        drop(conn);

        let caves = read(&db).unwrap();
        assert_eq!(caves.len(), 1);
        let g = caves.into_iter().next().unwrap().into_game();
        assert_eq!(g.id, "itch:cave-1");
        assert_eq!(g.title, "Celeste Classic");
        assert_eq!(g.covers, vec!["https://img.itch.zone/a.png".to_string()]);
        assert_eq!(g.playtime_minutes, 90);
        assert_eq!(g.last_played, crate::model::parse_utc("2026-03-01 10:00:00"));
        assert!(Path::new(g.install_dir.as_deref().unwrap()).is_dir());
        let Launch::Uri { uri } = g.launch else { panic!() };
        assert_eq!(uri, "itch://caves/cave-1/launch");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
