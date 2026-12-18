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
        401 | 403 => return Err("Steam rejected the Web API key; check it in Accounts".into()),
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
                notes: String::new(),
                installed: false,
                also_on: Vec::new(),
                hidden: false,
                customized: false,
                favorite: false,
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
