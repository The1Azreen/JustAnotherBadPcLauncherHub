use serde::{Deserialize, Serialize};

/// Where a game entry came from.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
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
    /// Amazon Games / Prime Gaming, via GOG Galaxy.
    Amazon,
    /// Games added by hand in GOG Galaxy.
    Galaxy,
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

#[derive(Serialize, Deserialize, Clone, Debug)]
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
}

fn yes() -> bool {
    true
}
