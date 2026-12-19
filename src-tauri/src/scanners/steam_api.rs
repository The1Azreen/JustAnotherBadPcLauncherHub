//! Every game on a Steam account, installed or not, from the official Steam
//! Web API (`IPlayerService/GetOwnedGames`). Needs the user's own Web API key
//! from https://steamcommunity.com/dev/apikey and their SteamID64 or profile.

use std::path::Path;
use std::time::Duration;

use serde::Deserialize;

use crate::model::{Game, Launch, Source};

const API: &str = "https://api.steampowered.com";

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .build()
        .into()
}

/// Calls a Steam Web API method and returns its `response` object.
fn call<T: for<'de> Deserialize<'de>>(agent: &ureq::Agent, url: &str, query: &[(&str, &str)]) -> Result<T, String> {
    let mut req = agent.get(url);
    for (k, v) in query {
        req = req.query(*k, *v);
    }
    let mut resp = req.call().map_err(|e| format!("could not reach Steam ({e})"))?;
    match resp.status().as_u16() {
        200 => {}
        401 | 403 => return Err("Steam rejected the Web API key; check it in Settings".into()),
        429 => return Err("Steam is rate-limiting requests; try again in a minute".into()),
        code => return Err(format!("Steam answered with HTTP {code}")),
    }
    #[derive(Deserialize)]
    struct Envelope<T> {
        response: T,
    }
    resp.body_mut()
        .read_json::<Envelope<T>>()
        .map(|e| e.response)
        .map_err(|e| format!("unexpected answer from Steam ({e})"))
}

/// Accepts a SteamID64, a profile URL (`/profiles/<id>` or `/id/<name>`) or a
/// bare custom URL name, and returns the SteamID64.
fn resolve_id(agent: &ureq::Agent, key: &str, input: &str) -> Result<String, String> {
    let input = input.trim().trim_end_matches('/');
    let after = |marker: &str| input.split(marker).nth(1).map(|s| s.split('/').next().unwrap_or(s));
    if let Some(id) = after("/profiles/") {
        return Ok(id.to_string());
    }
    let vanity = after("/id/").unwrap_or(input);
    if vanity.len() == 17 && vanity.chars().all(|c| c.is_ascii_digit()) {
        return Ok(vanity.to_string());
    }

    #[derive(Deserialize)]
    struct Resolved {
        success: u8,
        steamid: Option<String>,
    }
    let r: Resolved = call(
        agent,
        &format!("{API}/ISteamUser/ResolveVanityURL/v1/"),
        &[("key", key), ("vanityurl", vanity)],
    )?;
    match (r.success, r.steamid) {
        (1, Some(id)) => Ok(id),
        _ => Err(format!("no Steam profile called \"{vanity}\"; paste your SteamID64 or profile link instead")),
    }
}

/// Description and facts for a Steam game from the public store API (no key
/// needed). Used when a game's details are opened, then cached on disk.
pub fn store_details(appid: &str) -> Result<(Option<String>, crate::model::Info), String> {
    #[derive(Deserialize)]
    struct App {
        success: bool,
        data: Option<Data>,
    }
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Data {
        short_description: String,
        genres: Vec<Named>,
        developers: Vec<String>,
        publishers: Vec<String>,
        release_date: Option<Released>,
        metacritic: Option<Score>,
    }
    #[derive(Deserialize)]
    struct Named {
        description: String,
    }
    #[derive(Deserialize)]
    struct Released {
        date: String,
    }
    #[derive(Deserialize)]
    struct Score {
        score: u8,
    }

    let mut resp = agent()
        .get("https://store.steampowered.com/api/appdetails")
        .query("appids", appid)
        .query("l", "english")
        .call()
        .map_err(|e| format!("could not reach the Steam store ({e})"))?;
    if resp.status().as_u16() == 429 {
        return Err("the Steam store is busy; try again in a minute".into());
    }
    let mut body: std::collections::HashMap<String, App> =
        resp.body_mut().read_json().map_err(|e| format!("unexpected answer from the Steam store ({e})"))?;
    let app = body.remove(appid).filter(|a| a.success).and_then(|a| a.data).unwrap_or_default();

    // A year is the only four-digit number in dates like "1 Mar, 2011".
    let year = app.release_date.and_then(|r| {
        r.date.split(|c: char| !c.is_ascii_digit()).find(|w| w.len() == 4).and_then(|w| w.parse().ok())
    });
    let description = Some(decode_entities(&app.short_description)).filter(|d| !d.is_empty());
    let info = crate::model::Info {
        genres: app.genres.into_iter().map(|g| g.description).collect(),
        developers: app.developers,
        publishers: app.publishers,
        year,
        critic_score: app.metacritic.map(|m| m.score),
        galaxy_key: None,
    };
    Ok((description, info))
}

/// The few HTML entities Steam's plain-text descriptions contain.
fn decode_entities(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .trim()
        .to_string()
}

pub fn owned(key: &str, profile: &str, steam_root: Option<&Path>) -> Result<Vec<super::Owned>, String> {
    let agent = agent();
    let steam_id = resolve_id(&agent, key, profile)?;

    #[derive(Deserialize)]
    struct Owned {
        #[serde(default)]
        games: Option<Vec<OwnedGame>>,
    }
    #[derive(Deserialize)]
    struct OwnedGame {
        appid: u64,
        #[serde(default)]
        name: String,
        #[serde(default)]
        playtime_forever: u64,
        #[serde(default)]
        rtime_last_played: i64,
    }
    let owned: Owned = call(
        &agent,
        &format!("{API}/IPlayerService/GetOwnedGames/v1/"),
        &[
            ("key", key),
            ("steamid", &steam_id),
            ("include_appinfo", "1"),
            ("include_played_free_games", "1"),
        ],
    )?;
    let games = owned.games.ok_or(
        "Steam returned no games. If the API key is from another account, set your profile's Game details to Public",
    )?;

    Ok(games
        .into_iter()
        .filter_map(|g| {
            let appid = g.appid.to_string();
            let title = if g.name.is_empty() { format!("Steam app {appid}") } else { g.name };
            if !super::steam::is_game(&appid, &title) {
                return None;
            }
            let game = Game {
                id: format!("steam:{appid}"),
                source: Source::Steam,
                title,
                platform: "PC".into(),
                install_dir: None,
                launch: Launch::Uri { uri: format!("steam://install/{appid}") },
                covers: super::steam::covers(steam_root, &appid),
                banners: super::steam::banners(steam_root, &appid),
                notes: String::new(),
                installed: false,
                also_on: Vec::new(),
                hidden: false,
                customized: false,
                favorite: false,
                playtime_minutes: g.playtime_forever,
                last_played: Some(g.rtime_last_played).filter(|&t| t > 0),
                ..Default::default()
            };
            Some(super::Owned { game, aliases: Vec::new() })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    /// Calls the real Steam API with a fake key: it must fail with a clear message.
    #[test]
    #[ignore]
    fn bad_key_gives_clear_error() {
        let err = super::owned("0000000000000000000000000000000F", "76561197960287930", None).err();
        println!("{err:?}");
        assert!(err.is_some());
    }
}

#[cfg(test)]
mod store_tests {
    /// Fetches a real game's store details: `cargo test store_details -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn store_details_for_dust() {
        let (description, info) = super::store_details("236090").unwrap();
        println!("{description:?}\n{info:?}");
        assert!(description.is_some() && info.year == Some(2013));
    }
}
