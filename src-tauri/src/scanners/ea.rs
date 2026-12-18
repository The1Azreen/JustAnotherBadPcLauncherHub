//! Installed EA app games. The EA app's own list of installs is encrypted
//! with a key tied to the machine, but every game it installs is also an
//! ordinary Windows program: it gets an uninstall entry run by EA's installer
//! (`EAInstaller\...\Cleanup.exe`) and usually an `Install Dir` value under
//! `EA Games` or `Electronic Arts` in the registry. Each install folder holds
//! `__Installer\installerdata.xml`, which names the game and its exe.
//!
//! The installed entry has no EA offer id (GOG Galaxy's id for EA games), so
//! it is matched with the owned entry by title.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::xbox::{strip_comments, xml_text};
use crate::model::{Game, Launch, Source};

#[cfg(windows)]
pub fn scan() -> Result<Vec<Game>, String> {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    let mut found: Vec<(PathBuf, String)> = Vec::new();

    for uninstall in [
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
    ] {
        for (_, key) in super::reg_subkeys(HKEY_LOCAL_MACHINE, uninstall) {
            let uninstaller: String = key.get_value("UninstallString").unwrap_or_default();
            if !uninstaller.to_lowercase().contains("eainstaller") {
                continue;
            }
            let dir: String = key.get_value("InstallLocation").unwrap_or_default();
            let name: String = key.get_value("DisplayName").unwrap_or_default();
            if !dir.trim().is_empty() {
                found.push((PathBuf::from(dir.trim().trim_matches('"')), name));
            }
        }
    }
    // Older installs, and ones whose uninstall entry lacks a folder.
    for parent in [r"SOFTWARE\WOW6432Node\EA Games", r"SOFTWARE\WOW6432Node\Electronic Arts", r"SOFTWARE\WOW6432Node\Electronic Arts\EA Games"] {
        for (name, key) in super::reg_subkeys(HKEY_LOCAL_MACHINE, parent) {
            if let Ok(dir) = key.get_value::<String, _>("Install Dir") {
                found.push((PathBuf::from(dir.trim()), name));
            }
        }
    }

    let mut seen = HashSet::new();
    Ok(found
        .into_iter()
        .filter(|(dir, _)| seen.insert(dir.to_string_lossy().trim_end_matches('\\').to_lowercase()))
        .filter_map(|(dir, name)| game_from_folder(&dir, &name))
        .collect())
}

#[cfg(not(windows))]
pub fn scan() -> Result<Vec<Game>, String> {
    Ok(Vec::new())
}

/// A game from its install folder; `None` when it holds no EA install data.
fn game_from_folder(dir: &Path, registry_name: &str) -> Option<Game> {
    let xml = std::fs::read_to_string(dir.join("__Installer").join("installerdata.xml")).ok()?;
    let data = InstallerData::parse(&xml);
    let title = data.title.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| registry_name.to_string());
    if title.is_empty() {
        return None;
    }
    let launch = match data.exe.as_deref().map(|rel| dir.join(rel)) {
        Some(exe) if exe.is_file() => Launch::Program {
            path: exe.to_string_lossy().to_string(),
            args: data.args.clone().unwrap_or_default(),
            cwd: String::new(),
        },
        _ => Launch::None,
    };
    let key = data
        .content_id
        .clone()
        .unwrap_or_else(|| dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
    Some(Game {
        id: format!("ea:installed:{key}"),
        source: Source::Ea,
        title,
        platform: "PC".into(),
        install_dir: Some(dir.to_string_lossy().to_string()),
        launch,
        installed: true,
        ..Default::default()
    })
}

/// What the hub needs from `installerdata.xml`.
#[derive(Debug, Default, PartialEq)]
struct InstallerData {
    title: Option<String>,
    /// The game's exe, relative to its install folder.
    exe: Option<String>,
    args: Option<String>,
    content_id: Option<String>,
}

impl InstallerData {
    fn parse(xml: &str) -> InstallerData {
        let xml = strip_comments(xml);
        // The full game's launcher, not a trial's; English title if listed.
        let launcher = blocks(&xml, "launcher").into_iter().find(|b| xml_text(b, "trial").as_deref() != Some("true"));
        let exe = launcher.and_then(|b| xml_text(b, "filePath")).map(|p| {
            // "[HKEY_...\Install Dir]bin\game.exe": the bracket is the install folder.
            let rel = p.rsplit_once(']').map_or(p.as_str(), |(_, r)| r);
            rel.trim_start_matches(['\\', '/']).to_string()
        });
        let titles = blocks(&xml, "gameTitles").into_iter().next().unwrap_or_default();
        let title = titles
            .split("<gameTitle")
            .skip(1)
            .find(|t| t.contains("locale=\"en_US\""))
            .or_else(|| titles.split("<gameTitle").nth(1))
            .and_then(|t| Some(t[t.find('>')? + 1..t.find("</gameTitle")?].trim().to_string()));
        InstallerData {
            title,
            exe: exe.filter(|e| !e.is_empty()),
            args: launcher.and_then(|b| xml_text(b, "parameters")).filter(|a| !a.is_empty()),
            content_id: xml_text(&xml, "contentID"),
        }
    }
}

/// The inside of every `<tag ...>...</tag>` in order.
fn blocks<'a>(xml: &'a str, tag: &str) -> Vec<&'a str> {
    let (open, close) = (format!("<{tag}"), format!("</{tag}>"));
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find(&open) {
        let after = &rest[i + open.len()..];
        // "<launcher " or "<launcher>", not "<launcherSomething".
        if !after.starts_with([' ', '>', '\t', '\r', '\n']) {
            rest = after;
            continue;
        }
        let Some(end) = after.find(&close) else { break };
        out.push(&after[..end]);
        rest = &after[end + close.len()..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installer_data_names_the_game_and_its_exe() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<DiPManifest version="4.0">
  <runtime>
    <launcher uid="trial">
      <filePath>[HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\EA Games\Dead Space 2\Install Dir]trial.exe</filePath>
      <trial>true</trial>
    </launcher>
    <launcher uid="full">
      <filePath>[HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\EA Games\Dead Space 2\Install Dir]bin\deadspace2.exe</filePath>
      <parameters>-windowed</parameters>
      <trial>false</trial>
    </launcher>
  </runtime>
  <contentIDs><contentID>71171</contentID><contentID>71172</contentID></contentIDs>
  <gameTitles>
    <gameTitle locale="de_DE">Dead Space™ 2 (DE)</gameTitle>
    <gameTitle locale="en_US">Dead Space™ 2</gameTitle>
  </gameTitles>
</DiPManifest>"#;
        assert_eq!(
            InstallerData::parse(xml),
            InstallerData {
                title: Some("Dead Space™ 2".into()),
                exe: Some(r"bin\deadspace2.exe".into()),
                args: Some("-windowed".into()),
                content_id: Some("71171".into()),
            }
        );
    }
}
