//! Box art for emulated games from the libretro thumbnail project
//! (github.com/libretro-thumbnails), one repository per system. Each
//! system's list of covers is fetched once and kept for a month, so a rescan
//! needs no network; names are matched loosely, so "Advance Wars - Dual
//! Strike.nds" finds "Advance Wars - Dual Strike (USA).png".

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// libretro's repository for each platform name the hub uses.
fn repo_for(platform: &str) -> Option<&'static str> {
    let key: String = platform.to_lowercase().chars().filter(char::is_ascii_alphanumeric).collect();
    Some(match key.as_str() {
        "nes" | "famicom" => "Nintendo_-_Nintendo_Entertainment_System",
        "snes" | "superfamicom" | "supernintendo" => "Nintendo_-_Super_Nintendo_Entertainment_System",
        "n64" | "nintendo64" => "Nintendo_-_Nintendo_64",
        "gamecube" | "gc" | "ngc" => "Nintendo_-_GameCube",
        "wii" => "Nintendo_-_Wii",
        "gameboy" | "gb" => "Nintendo_-_Game_Boy",
        "gameboycolor" | "gbc" => "Nintendo_-_Game_Boy_Color",
        "gameboyadvance" | "gba" => "Nintendo_-_Game_Boy_Advance",
        "ds" | "nds" | "nintendods" => "Nintendo_-_Nintendo_DS",
        "3ds" | "nintendo3ds" => "Nintendo_-_Nintendo_3DS",
        "virtualboy" => "Nintendo_-_Virtual_Boy",
        "pokemonmini" => "Nintendo_-_Pokemon_Mini",
        "ps1" | "psx" | "playstation" | "playstation1" => "Sony_-_PlayStation",
        "ps2" | "playstation2" => "Sony_-_PlayStation_2",
        "ps3" | "playstation3" => "Sony_-_PlayStation_3",
        "psp" | "playstationportable" => "Sony_-_PlayStation_Portable",
        "psvita" | "vita" | "playstationvita" => "Sony_-_PlayStation_Vita",
        "genesis" | "megadrive" | "segagenesis" => "Sega_-_Mega_Drive_-_Genesis",
        "mastersystem" | "sms" => "Sega_-_Master_System_-_Mark_III",
        "gamegear" | "gg" => "Sega_-_Game_Gear",
        "segacd" | "megacd" => "Sega_-_Mega-CD_-_Sega_CD",
        "saturn" | "segasaturn" => "Sega_-_Saturn",
        "dreamcast" | "dc" => "Sega_-_Dreamcast",
        "pcengine" | "turbografx16" | "tg16" => "NEC_-_PC_Engine_-_TurboGrafx_16",
        "xbox" => "Microsoft_-_Xbox",
        _ => return None,
    })
}

/// A cached list of one system's box art.
#[derive(Serialize, Deserialize)]
struct Cached {
    fetched: i64,
    names: Vec<String>,
}

const MONTH: i64 = 30 * 86_400;

pub struct Index {
    repo: &'static str,
    /// Exact libretro names, by the name with libretro's character swaps.
    exact: HashMap<String, String>,
    /// Names by a loose key: lowercase letters and digits, no tags, no "the".
    loose: HashMap<String, Vec<String>>,
}

/// The cover index for a platform; `None` for platforms libretro has no
/// art for, or when the list cannot be fetched and none is cached.
pub fn index_for(platform: &str, art_dir: &Path, warnings: &mut Vec<String>) -> Option<Index> {
    let repo = repo_for(platform)?;
    let path = art_dir.join(format!("{repo}.json"));
    let cached: Option<Cached> = fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok());
    let now = crate::now();
    let names = match cached {
        Some(c) if now - c.fetched < MONTH => c.names,
        stale => match fetch_names(repo) {
            Ok(names) => {
                let text = serde_json::to_string(&Cached { fetched: now, names: names.clone() }).unwrap_or_default();
                let _ = crate::library::write_atomic(&path, &text);
                names
            }
            Err(err) => {
                // An old list still finds covers; only say so when there is none.
                if stale.is_none() {
                    warnings.push(format!("{platform} cover art: {err}"));
                }
                stale?.names
            }
        },
    };
    Some(Index::new(repo, names))
}

impl Index {
    fn new(repo: &'static str, names: Vec<String>) -> Index {
        let mut exact = HashMap::new();
        let mut loose: HashMap<String, Vec<String>> = HashMap::new();
        for name in names {
            exact.insert(name.to_lowercase(), name.clone());
            loose.entry(loose_key(&name)).or_default().push(name);
        }
        Index { repo, exact, loose }
    }

    /// The URL of the best cover for a game: the exact dump name first, then
    /// the closest name, preferring USA, then world and European releases.
    pub fn find(&self, file_name: &str, title: &str) -> Option<String> {
        let name = self.exact.get(&libretro_name(file_name).to_lowercase()).cloned().or_else(|| {
            [file_name, title]
                .iter()
                .filter_map(|n| self.loose.get(&loose_key(n)))
                .flat_map(|names| names.iter())
                .min_by_key(|n| (rank(n), n.len()))
                .cloned()
        })?;
        Some(format!(
            "https://raw.githubusercontent.com/libretro-thumbnails/{}/HEAD/Named_Boxarts/{}.png",
            self.repo,
            percent_encode(&name)
        ))
    }
}

/// libretro writes these characters as underscores in file names.
fn libretro_name(name: &str) -> String {
    name.chars().map(|c| if "&*/:`<>?\\|\"".contains(c) { '_' } else { c }).collect()
}

/// Letters and digits only, without (tags), [tags] or the word "the", so
/// "Legend of Zelda, The - A Link to the Past (USA)" and "The Legend of
/// Zelda: A Link to the Past" meet.
fn loose_key(name: &str) -> String {
    let mut depth = 0;
    let mut plain = String::new();
    for c in name.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            _ if depth == 0 => plain.push(c),
            _ => {}
        }
    }
    plain
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && *w != "the")
        .collect()
}

/// Lower is better: USA first, unfinished releases last.
fn rank(name: &str) -> u8 {
    let n = name.to_lowercase();
    let unfinished = ["(beta", "(proto", "(demo", "(sample", "(kiosk", "(pirate"].iter().any(|t| n.contains(t));
    let region = if n.contains("usa") {
        0
    } else if n.contains("world") {
        1
    } else if n.contains("europe") || n.contains("australia") {
        2
    } else if n.contains("japan") {
        4
    } else {
        3
    };
    region + if unfinished { 10 } else { 0 }
}

fn percent_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The names of a repository's box art, from GitHub's API: two requests,
/// one for the top folder and one for Named_Boxarts. Symbolic links are left
/// out: GitHub serves them as text, not images.
fn fetch_names(repo: &str) -> Result<Vec<String>, String> {
    #[derive(Deserialize)]
    struct Tree {
        tree: Vec<Entry>,
    }
    #[derive(Deserialize)]
    struct Entry {
        path: String,
        mode: String,
        sha: String,
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .build()
        .into();
    let get_once = |url: &str| -> Result<Tree, String> {
        let mut resp = agent
            .get(url)
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "launcher-hub")
            .call()
            .map_err(|e| format!("could not reach GitHub ({e})"))?;
        match resp.status().as_u16() {
            200 => {}
            403 | 429 => return Err("GitHub's hourly limit was reached; covers come on a later rescan".into()),
            code => return Err(format!("GitHub answered with HTTP {code}")),
        }
        resp.body_mut()
            .with_config()
            .limit(64 * 1024 * 1024)
            .read_json::<Tree>()
            .map_err(|e| format!("unexpected answer from GitHub ({e})"))
    };
    // GitHub sometimes answers a large listing with a 502; a second try usually works.
    let get = |url: &str| get_once(url).or_else(|e| if e.contains("HTTP 5") { get_once(url) } else { Err(e) });
    let api = format!("https://api.github.com/repos/libretro-thumbnails/{repo}/git/trees");
    let top = get(&format!("{api}/HEAD"))?;
    let Some(boxarts) = top.tree.iter().find(|e| e.path == "Named_Boxarts") else {
        return Ok(Vec::new());
    };
    let list = get(&format!("{api}/{}", boxarts.sha))?;
    Ok(list
        .tree
        .into_iter()
        .filter(|e| e.mode != "120000")
        .filter_map(|e| e.path.strip_suffix(".png").map(str::to_string))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index() -> Index {
        Index::new(
            "Nintendo_-_Nintendo_DS",
            [
                "Advance Wars - Dual Strike (Europe)",
                "Advance Wars - Dual Strike (USA, Australia)",
                "Legend of Zelda, The - Phantom Hourglass (USA) (Beta)",
                "Legend of Zelda, The - Phantom Hourglass (Japan)",
                "Ratchet _ Clank (USA)",
            ]
            .map(String::from)
            .to_vec(),
        )
    }

    #[test]
    fn covers_match_loosely_and_prefer_usa() {
        let i = index();
        let url = |f: &str, t: &str| i.find(f, t).map(|u| u.rsplit('/').next().unwrap().to_string());
        assert_eq!(url("Advance Wars - Dual Strike", "Advance Wars - Dual Strike").unwrap(), "Advance%20Wars%20-%20Dual%20Strike%20%28USA%2C%20Australia%29.png");
        assert_eq!(url("Advance Wars - Dual Strike (Europe)", "x").unwrap(), "Advance%20Wars%20-%20Dual%20Strike%20%28Europe%29.png");
        assert!(url("The Legend of Zelda - Phantom Hourglass", "").unwrap().contains("Japan"));
        assert!(url("Ratchet & Clank (USA)", "").is_some());
        assert!(url("Tetris", "Tetris").is_none());
    }

    #[test]
    fn platforms_map_to_repositories() {
        assert_eq!(repo_for("Game Boy Advance"), Some("Nintendo_-_Game_Boy_Advance"));
        assert_eq!(repo_for("PS1"), Some("Sony_-_PlayStation"));
        assert_eq!(repo_for("Switch"), None);
    }
}
