//! Covers and banners from SteamGridDB (https://www.steamgriddb.com), a
//! community library of game art. Needs a free API key from
//! https://www.steamgriddb.com/profile/preferences/api.

use std::time::Duration;

use serde::{Deserialize, Serialize};

const API: &str = "https://www.steamgriddb.com/api/v2";

/// A game on SteamGridDB.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ArtGame {
    pub id: u64,
    pub name: String,
    /// Unix seconds, when known.
    #[serde(default)]
    pub release_date: Option<i64>,
    #[serde(default)]
    pub verified: bool,
}

/// One image on offer.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ArtImage {
    pub url: String,
    pub thumb: String,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub score: i64,
    #[serde(default)]
    pub author: Option<Author>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Author {
    pub name: String,
}

/// Covers are tall grids; banners are what SteamGridDB calls heroes.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Cover,
    Banner,
}

pub struct Client {
    agent: ureq::Agent,
    key: String,
}

impl Client {
    pub fn new(key: &str) -> Result<Client, String> {
        let key = key.trim();
        if key.is_empty() {
            return Err("Add a SteamGridDB API key under Settings to browse art.".into());
        }
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            .build()
            .into();
        Ok(Client { agent, key: key.to_string() })
    }

    fn get<T: for<'de> Deserialize<'de>>(&self, path: &str, query: &[(&str, &str)]) -> Result<T, String> {
        let mut req = self.agent.get(format!("{API}{path}")).header("Authorization", format!("Bearer {}", self.key));
        for (k, v) in query {
            req = req.query(*k, *v);
        }
        let mut resp = req.call().map_err(|e| format!("Couldn't reach SteamGridDB ({e})."))?;
        let status = resp.status().as_u16();
        let body: Envelope<T> = match status {
            401 | 403 => return Err("SteamGridDB didn't accept the API key. Check it under Settings.".into()),
            429 => return Err("SteamGridDB is limiting requests. Try again in a minute.".into()),
            _ => resp.body_mut().read_json().map_err(|_| format!("SteamGridDB answered with HTTP {status}."))?,
        };
        match body {
            Envelope { success: true, data: Some(data), .. } => Ok(data),
            Envelope { errors, .. } if !errors.is_empty() => Err(format!("SteamGridDB: {}", errors.join(", "))),
            _ => Err(format!("SteamGridDB answered with HTTP {status}.")),
        }
    }

    /// Games whose names match what you typed.
    pub fn search(&self, term: &str) -> Result<Vec<ArtGame>, String> {
        let term = term.trim();
        if term.is_empty() {
            return Ok(Vec::new());
        }
        // A path segment: escape everything but letters and digits.
        let encoded: String = term
            .bytes()
            .map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") })
            .collect();
        self.get(&format!("/search/autocomplete/{encoded}"), &[])
    }

    /// The SteamGridDB entry for a Steam app id, if it has one.
    pub fn by_steam_app(&self, appid: &str) -> Option<ArtGame> {
        if appid.is_empty() || !appid.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        self.get(&format!("/games/steam/{appid}"), &[]).ok()
    }

    /// The covers or banners for a game, best rated first. Covers keep to
    /// portrait images, since that's the card's shape.
    pub fn images(&self, game_id: u64, kind: Kind) -> Result<Vec<ArtImage>, String> {
        let what = match kind {
            Kind::Cover => "grids",
            Kind::Banner => "heroes",
        };
        let path = format!("/{what}/game/{game_id}");
        let mut images: Vec<ArtImage> = self
            .get(&path, &[("nsfw", "false"), ("humor", "false")])
            // Some filter values may not be understood: ask plainly instead.
            .or_else(|_| self.get(&path, &[]))?;
        if kind == Kind::Cover {
            images.retain(|i| i.height > i.width);
        }
        images.sort_by(|a, b| b.score.cmp(&a.score));
        Ok(images)
    }
}

#[derive(Deserialize)]
struct Envelope<T> {
    #[serde(default)]
    success: bool,
    data: Option<T>,
    #[serde(default)]
    errors: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_steamgriddb_answers() {
        let games: Envelope<Vec<ArtGame>> = serde_json::from_str(
            r#"{"success":true,"data":[{"id":5246,"name":"Portal 2","types":["steam"],"verified":true,"release_date":1303171200}]}"#,
        )
        .unwrap();
        assert_eq!(games.data.unwrap()[0], ArtGame { id: 5246, name: "Portal 2".into(), release_date: Some(1303171200), verified: true });

        let images: Envelope<Vec<ArtImage>> = serde_json::from_str(
            r#"{"success":true,"data":[{"id":1,"score":3,"style":["alternate"],"url":"https://cdn2.steamgriddb.com/grid/a.png",
                "thumb":"https://cdn2.steamgriddb.com/thumb/a.jpg","tags":[],"author":{"name":"someone","steam64":"1","avatar":"https://x"},
                "language":"en","notes":null,"width":600,"height":900,"upvotes":3,"downvotes":0}]}"#,
        )
        .unwrap();
        let img = &images.data.unwrap()[0];
        assert_eq!((img.width, img.height, img.author.as_ref().unwrap().name.as_str()), (600, 900, "someone"));

        let failed: Envelope<Vec<ArtGame>> = serde_json::from_str(r#"{"success":false,"errors":["Game not found"]}"#).unwrap();
        assert_eq!(failed.errors, ["Game not found"]);
    }

    #[test]
    fn a_missing_key_asks_for_one() {
        assert!(Client::new("  ").err().unwrap().contains("Settings"));
    }
}
