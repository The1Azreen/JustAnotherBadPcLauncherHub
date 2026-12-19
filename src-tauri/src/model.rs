use serde::{Deserialize, Serialize};

/// Where a game entry came from.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Steam,
    Epic,
    Gog,
    Ubisoft,
    Ea,
    Xbox,
    /// PlayStation Network, via GOG Galaxy.
    Psn,
    /// Amazon Games / Prime Gaming: installed games from the Amazon Games
    /// app, owned ones via GOG Galaxy.
    Amazon,
    Battlenet,
    Rockstar,
    Riot,
    Itch,
    /// Games added by hand in GOG Galaxy.
    Galaxy,
    /// ROMs and console games found in your emulators' folders.
    Emulator,
    #[default]
    Custom,
}

/// How to start a game. `None` is valid: a custom entry can be a catalogue
/// record only (a console game you own, for example).
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Launch {
    #[default]
    None,
    /// A protocol link or URL, such as `steam://rungameid/440`.
    Uri { uri: String },
    /// A program, with its arguments as one Windows command-line string.
    Program {
        path: String,
        #[serde(default)]
        args: String,
        #[serde(default)]
        cwd: String,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Game {
    /// Unique across sources, e.g. `steam:440`, `epic:Fortnite`, `custom:18c3a…`.
    pub id: String,
    pub source: Source,
    pub title: String,
    /// "PC" for scanned games; anything for custom ones (PS5, Switch…).
    pub platform: String,
    #[serde(default)]
    pub install_dir: Option<String>,
    #[serde(default)]
    pub launch: Launch,
    /// Cover images to try in order: https URLs or absolute local paths.
    #[serde(default)]
    pub covers: Vec<String>,
    /// Wide banner candidates, best first, like `covers`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub banners: Vec<String>,
    #[serde(default)]
    pub notes: String,
    /// False for games you own but have not installed; their `launch` then
    /// installs or opens them in their launcher instead of playing.
    #[serde(default = "yes")]
    pub installed: bool,
    /// Other stores you own this game on (from GOG Galaxy's grouping).
    #[serde(default)]
    pub also_on: Vec<Source>,
    /// Set from the library's overrides when sent to the UI: hidden from the
    /// normal views, and whether any detail was changed by the user.
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub customized: bool,
    /// Filled in from the library's favourites set when sent to the UI.
    #[serde(default)]
    pub favorite: bool,
    /// Minutes played, as the launcher reports it (plus sessions the hub timed).
    #[serde(default)]
    pub playtime_minutes: u64,
    /// Minutes the hub has timed itself, all sessions (filled in for the page).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub timed_minutes: u64,
    /// Unix seconds, from the launcher or the hub's own launches.
    #[serde(default)]
    pub last_played: Option<i64>,
    /// Your completion status ("Playing", "Beaten"...); empty when unset.
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub info: Info,
    /// The emulator that plays it, for emulated games.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub emulator: String,
    /// Achievements unlocked of the game's total, where known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub achievements: Option<Progress>,
    /// You asked not to time this game when it's started outside the hub.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub untracked: bool,
    /// Ids of your collections this game is in (filled in for the page).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub collections: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub unlocked: u32,
    pub total: u32,
}

/// Facts about a game for its details page and filters. Small on purpose:
/// descriptions are fetched only when a game's details are opened.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub developers: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub publishers: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    /// 0 to 100.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub critic_score: Option<u8>,
    /// The Galaxy release this came from, to look up its description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub galaxy_key: Option<String>,
}

impl Info {
    pub fn is_empty(&self) -> bool {
        self.genres.is_empty() && self.developers.is_empty() && self.year.is_none() && self.critic_score.is_none()
    }
}

/// The calendar year of a Unix timestamp (UTC).
pub fn year_of(unix: i64) -> i32 {
    // Howard Hinnant's civil-from-days algorithm.
    let z = unix.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2)) as i32
}

/// Unix seconds for a UTC "YYYY-MM-DD HH:MM:SS" timestamp, as Galaxy stores them.
pub fn parse_utc(s: &str) -> Option<i64> {
    let num = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hh, mm, ss) = (num(11..13).unwrap_or(0), num(14..16).unwrap_or(0), num(17..19).unwrap_or(0));
    // Days from civil, the inverse of year_of's algorithm.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hh * 3600 + mm * 60 + ss)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip() {
        assert_eq!(parse_utc("1970-01-01 00:00:00"), Some(0));
        assert_eq!(parse_utc("2026-02-21 06:49:26"), Some(1_771_656_566));
        assert_eq!(year_of(957_139_200), 2000); // Dino Crisis' release date
        assert_eq!(year_of(1_524_182_400), 2018);
        assert_eq!(year_of(-1), 1969);
    }
}

fn yes() -> bool {
    true
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}
