//! Reads GOG Galaxy's local database for titles and portrait covers.
//!
//! Galaxy keeps metadata for every release it knows, keyed like `gog_1661434114`
//! or `uplay_232`, so it supplies art for GOG and Ubisoft games alike. Best
//! effort: if Galaxy is missing, locked or its schema changes, scanners still
//! work, just without art.

use std::collections::HashMap;
use std::path::PathBuf;

use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;

use crate::model::{parse_utc, year_of, Game, Info, Launch, Source};

#[derive(Default)]
pub struct Galaxy {
    /// releaseKey -> portrait cover URL
    pub covers: HashMap<String, String>,
    pub banners: HashMap<String, String>,
    /// releaseKey -> title
    pub titles: HashMap<String, String>,
    /// releaseKey -> (minutes played, last played as Unix seconds)
    pub times: HashMap<String, (u64, Option<i64>)>,
    /// releaseKey -> genres, year and so on
    pub info: HashMap<String, Info>,
}

pub fn db_path() -> PathBuf {
    let program_data = std::env::var("PROGRAMDATA").unwrap_or_else(|_| r"C:\ProgramData".into());
    PathBuf::from(program_data).join(r"GOG.com\Galaxy\storage\galaxy-2.0.db")
}

/// Loads metadata for every release whose key starts with `prefix_`.
pub fn load(prefix: &str) -> Galaxy {
    read(prefix).unwrap_or_else(|err| {
        eprintln!("GOG Galaxy metadata unavailable: {err}");
        Galaxy::default()
    })
}

#[derive(Deserialize)]
struct Images {
    #[serde(rename = "verticalCover")]
    vertical_cover: Option<String>,
    /// A wide banner Galaxy shows behind a game's page.
    background: Option<String>,
}

#[derive(Deserialize)]
struct Title {
    title: String,
}

fn read(prefix: &str) -> Result<Galaxy, rusqlite::Error> {
    let path = db_path();
    let mut out = Galaxy::default();
    if !path.exists() {
        return Ok(out);
    }
    // Read-only, so this never interferes with a running Galaxy client.
    let conn = Connection::open_with_flags(
        &path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    // `\_` matches a literal underscore: `gog_%`, not `gog` + any character.
    let mut stmt = conn.prepare(
        "SELECT gp.releaseKey, t.type, gp.value
         FROM GamePieces gp JOIN GamePieceTypes t ON gp.gamePieceTypeId = t.id
         WHERE t.type IN ('originalImages', 'title', 'meta') AND gp.releaseKey LIKE ?1 ESCAPE '\\'",
    )?;
    let rows = stmt.query_map([format!("{prefix}\\_%")], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
    })?;
    for row in rows.flatten() {
        let (key, kind, value) = row;
        if kind == "meta" {
            let info = info_from_meta(Some(&value), &key);
            out.info.insert(key, info);
            continue;
        }
        match kind.as_str() {
            "originalImages" => {
                if let Ok(images) = serde_json::from_str::<Images>(&value) {
                    if let Some(url) = images.background {
                        out.banners.insert(key.clone(), url);
                    }
                    if let Some(url) = images.vertical_cover {
                        out.covers.insert(key, url);
                    }
                }
            }
            "title" => {
                if let Ok(t) = serde_json::from_str::<Title>(&value) {
                    out.titles.insert(key, t.title);
                }
            }
            _ => {}
        }
    }

    let like = format!("{prefix}\\_%");
    let mut stmt = conn.prepare(
        "SELECT releaseKey, MAX(minutesInGame) FROM GameTimes WHERE releaseKey LIKE ?1 ESCAPE '\\' GROUP BY releaseKey",
    )?;
    for (key, minutes) in stmt
        .query_map([&like], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
        .flatten()
    {
        out.times.entry(key).or_insert((0, None)).0 = minutes.max(0) as u64;
    }
    let mut stmt = conn.prepare(
        "SELECT gameReleaseKey, MAX(lastPlayedDate) FROM LastPlayedDates WHERE gameReleaseKey LIKE ?1 ESCAPE '\\' GROUP BY gameReleaseKey",
    )?;
    for (key, last) in stmt
        .query_map([&like], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .flatten()
    {
        out.times.entry(key).or_insert((0, None)).1 = parse_utc(&last);
    }
    Ok(out)
}

impl Galaxy {
    /// Playtime, last played and info for a release, as fields to fill in.
    pub fn details(&self, key: &str) -> (u64, Option<i64>, Info) {
        let (minutes, last) = self.times.get(key).copied().unwrap_or((0, None));
        (minutes, last, self.info.get(key).cloned().unwrap_or_default())
    }
}

/// Every game you own on the accounts linked in GOG Galaxy (GOG, Epic, PSN,
/// Xbox, Amazon, Ubisoft, EA, Steam...), as not-installed entries. The merge
/// in `scanners::scan_all` replaces them with installed copies where those
/// exist. DLC, and releases Galaxy hides as duplicates or you hid, are left out.
pub fn owned() -> Result<Vec<super::Owned>, String> {
    let path = db_path();
    if !path.exists() {
        return Ok(Vec::new()); // Galaxy not installed
    }
    read_owned(&path).map_err(|e| format!("could not read the owned library ({e})"))
}

fn read_owned(path: &std::path::Path) -> Result<Vec<super::Owned>, rusqlite::Error> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let mut stmt = conn.prepare(
        "SELECT DISTINCT lr.releaseKey,
           (SELECT gp.value FROM GamePieces gp JOIN GamePieceTypes t ON gp.gamePieceTypeId = t.id
             WHERE t.type = 'title' AND gp.releaseKey = lr.releaseKey LIMIT 1),
           (SELECT gp.value FROM GamePieces gp JOIN GamePieceTypes t ON gp.gamePieceTypeId = t.id
             WHERE t.type = 'originalImages' AND gp.releaseKey = lr.releaseKey LIMIT 1),
           (SELECT gp.value FROM GamePieces gp JOIN GamePieceTypes t ON gp.gamePieceTypeId = t.id
             WHERE t.type = 'allGameReleases' AND gp.releaseKey = lr.releaseKey LIMIT 1),
           (SELECT gp.value FROM GamePieces gp JOIN GamePieceTypes t ON gp.gamePieceTypeId = t.id
             WHERE t.type = 'meta' AND gp.releaseKey = lr.releaseKey LIMIT 1),
           (SELECT MAX(minutesInGame) FROM GameTimes g WHERE g.releaseKey = lr.releaseKey),
           (SELECT MAX(lastPlayedDate) FROM LastPlayedDates l WHERE l.gameReleaseKey = lr.releaseKey)
         FROM LibraryReleases lr
         JOIN ReleaseProperties rp ON rp.releaseKey = lr.releaseKey
         WHERE rp.isDlc = 0 AND rp.isVisibleInLibrary = 1
           AND NOT EXISTS (SELECT 1 FROM UserReleaseProperties u
                           WHERE u.releaseKey = lr.releaseKey AND u.isHidden = 1)",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, Option<String>>(4)?,
            r.get::<_, Option<i64>>(5)?,
            r.get::<_, Option<String>>(6)?,
        ))
    })?;

    let mut games = Vec::new();
    for (key, title, images, releases, meta, minutes, last_played) in rows.flatten() {
        let Some(title) = title.and_then(|t| serde_json::from_str::<Title>(&t).ok()).map(|t| t.title) else {
            continue;
        };
        let images = images.and_then(|i| serde_json::from_str::<Images>(&i).ok());
        let cover = images.as_ref().and_then(|i| i.vertical_cover.clone());
        let banner = images.and_then(|i| i.background);
        let (source, id, platform, launch) = classify(&key);
        // Galaxy shows one entry per game and groups the other stores' copies
        // under it; their ids let an installed copy from any store replace it.
        let aliases = releases
            .and_then(|r| serde_json::from_str::<Releases>(&r).ok())
            .map(|r| r.releases.iter().map(|k| classify(k).1).filter(|a| *a != id).collect())
            .unwrap_or_default();
        let game = Game {
            id,
            source,
            title: title.trim().to_string(),
            platform,
            install_dir: None,
            launch,
            covers: cover.into_iter().collect(),
            banners: banner.into_iter().collect(),
            notes: String::new(),
            installed: false,
            also_on: Vec::new(),
            hidden: false,
            customized: false,
            favorite: false,
            playtime_minutes: minutes.unwrap_or(0).max(0) as u64,
            last_played: last_played.as_deref().and_then(parse_utc),
            info: info_from_meta(meta.as_deref(), &key),
            ..Default::default()
        };
        games.push(super::Owned { game, aliases });
    }
    Ok(games)
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Meta {
    #[serde(default)]
    genres: Vec<String>,
    #[serde(default)]
    developers: Vec<String>,
    #[serde(default)]
    publishers: Vec<String>,
    release_date: Option<i64>,
    critics_score: Option<f64>,
}

fn info_from_meta(meta: Option<&str>, key: &str) -> Info {
    let m: Meta = meta.and_then(|m| serde_json::from_str(m).ok()).unwrap_or_default();
    Info {
        genres: m.genres,
        developers: m.developers,
        publishers: m.publishers,
        year: m.release_date.map(year_of),
        critic_score: m.critics_score.map(|s| s.round().clamp(0.0, 100.0) as u8),
        galaxy_key: Some(key.to_string()),
    }
}

/// A release's description, for the details page. Read on demand, since
/// descriptions for a whole library would make every update heavy.
pub fn summary(key: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Summary {
        summary: String,
    }
    let conn = Connection::open_with_flags(
        db_path(),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let value: String = conn
        .query_row(
            "SELECT gp.value FROM GamePieces gp JOIN GamePieceTypes t ON gp.gamePieceTypeId = t.id
             WHERE t.type = 'summary' AND gp.releaseKey = ?1 LIMIT 1",
            [key],
            |r| r.get(0),
        )
        .ok()?;
    let text = serde_json::from_str::<Summary>(&value).ok()?.summary;
    Some(text.trim().to_string()).filter(|t| !t.is_empty())
}

#[derive(Deserialize)]
struct Releases {
    releases: Vec<String>,
}

/// Turns a Galaxy release key into our source, id, platform and install
/// action. Ids match the installed scanners' (`gog_123` -> `gog:123`,
/// `epic_Fortnite` -> `epic:Fortnite`, `uplay_232` -> `ubisoft:232`) so an
/// installed copy replaces its owned entry.
fn classify(key: &str) -> (Source, String, String, Launch) {
    let (prefix, rest) = key.split_once('_').unwrap_or((key, ""));
    // Galaxy opens the game's page, with an Install button, for any platform it links.
    let galaxy_view = Launch::Uri { uri: format!("goggalaxy://openGameView/{key}") };
    let pc = || "PC".to_string();
    match prefix {
        "gog" => (Source::Gog, format!("gog:{rest}"), pc(), galaxy_view),
        "epic" => (Source::Epic, format!("epic:{rest}"), pc(), galaxy_view),
        "uplay" => (Source::Ubisoft, format!("ubisoft:{rest}"), pc(), galaxy_view),
        "origin" => (Source::Ea, format!("ea:{rest}"), pc(), galaxy_view),
        "amazon" => (Source::Amazon, format!("amazon:{rest}"), pc(), galaxy_view),
        "steam" => (
            Source::Steam,
            format!("steam:{rest}"),
            pc(),
            Launch::Uri { uri: format!("steam://install/{rest}") },
        ),
        "xboxone" => (Source::Xbox, format!("xbox:{rest}"), "Xbox".into(), galaxy_view),
        // PlayStation titles cannot be installed on a PC: catalogue only.
        "psn" => {
            let platform = match &rest.get(..4) {
                Some("PPSA") => "PS5",
                Some("CUSA") => "PS4",
                Some("NPUA" | "NPUB" | "NPEA" | "NPEB" | "BLUS" | "BLES" | "BCUS" | "BCES") => "PS3",
                Some("PCSA" | "PCSB" | "PCSE" | "PCSG") => "PS Vita",
                _ => "PlayStation",
            };
            (Source::Psn, format!("psn:{rest}"), platform.into(), Launch::None)
        }
        "nswitch" => (Source::Galaxy, format!("galaxy:{key}"), "Switch".into(), Launch::None),
        "nwiiu" => (Source::Galaxy, format!("galaxy:{key}"), "Wii U".into(), Launch::None),
        "nwii" => (Source::Galaxy, format!("galaxy:{key}"), "Wii".into(), Launch::None),
        "ncube" => (Source::Galaxy, format!("galaxy:{key}"), "GameCube".into(), Launch::None),
        _ => (Source::Galaxy, format!("galaxy:{key}"), "Other".into(), galaxy_view),
    }
}
