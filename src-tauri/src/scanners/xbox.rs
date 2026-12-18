//! Installed Xbox app (PC Game Pass / Microsoft Store) games. Gaming Services
//! keeps a list of the game packages it installed, with their folders, in
//! `HKLM\SOFTWARE\Microsoft\GamingServices\PackageRepository\Root`, and when
//! each was last started under `...\Metadata`. Games built with the GDK carry
//! their Xbox title ID in `MicrosoftGame.config`; that is the id GOG Galaxy
//! uses too, so an installed game and the owned entry meet.

use std::path::{Path, PathBuf};

use crate::model::{Game, Launch, Source};

#[cfg(windows)]
pub fn scan() -> Result<Vec<Game>, String> {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    let repo = r"SOFTWARE\Microsoft\GamingServices\PackageRepository";
    let mut games = Vec::new();
    for (entry, key) in super::reg_subkeys(HKEY_LOCAL_MACHINE, &format!(r"{repo}\Root")) {
        for name in key.enum_keys().flatten() {
            let Ok(sub) = key.open_subkey(&name) else { continue };
            let (Ok(package), Ok(root)) = (sub.get_value::<String, _>("Package"), sub.get_value::<String, _>("Root")) else {
                continue;
            };
            let root = PathBuf::from(root.trim_start_matches(r"\\?\").trim_end_matches('\\'));
            let last_played = winreg::RegKey::predef(HKEY_LOCAL_MACHINE)
                .open_subkey(format!(r"{repo}\Metadata\{entry}"))
                .and_then(|m| m.get_value::<u64, _>("LastActivationTime"))
                .ok()
                .and_then(filetime_to_unix);
            if let Some(game) = game_from_package(&package, &root, last_played) {
                games.push(game);
            }
        }
    }
    Ok(games)
}

#[cfg(not(windows))]
pub fn scan() -> Result<Vec<Game>, String> {
    Ok(Vec::new())
}

fn game_from_package(package: &str, root: &Path, last_played: Option<i64>) -> Option<Game> {
    // "Name_Version_Arch_ResourceId_PublisherHash": the family name, which
    // Windows starts apps by, is the first and last parts.
    let parts: Vec<&str> = package.split('_').collect();
    let family = format!("{}_{}", parts.first()?, parts.last()?);
    let manifest = std::fs::read_to_string(root.join("AppxManifest.xml")).map(|t| strip_comments(&t)).unwrap_or_default();
    let config = std::fs::read_to_string(root.join("MicrosoftGame.config")).map(|t| strip_comments(&t)).unwrap_or_default();
    let app_id = xml_attr(&manifest, "Application", "Id").unwrap_or_else(|| "Game".into());

    let readable = |s: Option<String>| s.filter(|t| !t.is_empty() && !t.starts_with("ms-resource:") && !t.starts_with('@'));
    let title = readable(xml_attr(&config, "ShellVisuals", "DefaultDisplayName"))
        .or_else(|| readable(registry_display_name(package)))
        .or_else(|| readable(xml_text(&manifest, "DisplayName")))
        .unwrap_or_else(|| parts[0].to_string());

    let title_id = xml_text(&config, "TitleId").and_then(|hex| u32::from_str_radix(hex.trim(), 16).ok());
    let id = match title_id {
        Some(t) => format!("xbox:{t}"),
        None => format!("xbox:{family}"),
    };
    let logo = ["Square150x150Logo", "StoreLogo"]
        .iter()
        .filter_map(|a| xml_attr(&config, "ShellVisuals", a))
        .chain(xml_text(&manifest, "Logo"))
        .find_map(|rel| find_logo(root, &rel));

    Some(Game {
        id,
        source: Source::Xbox,
        title,
        platform: "PC".into(),
        install_dir: Some(root.to_string_lossy().to_string()),
        launch: Launch::Uri { uri: format!(r"shell:AppsFolder\{family}!{app_id}") },
        covers: logo.into_iter().map(|p| p.to_string_lossy().to_string()).collect(),
        installed: true,
        last_played,
        ..Default::default()
    })
}

/// The name Windows shows for a package, from the per-user package list.
#[cfg(windows)]
fn registry_display_name(package: &str) -> Option<String> {
    super::reg_string(
        winreg::enums::HKEY_CURRENT_USER,
        &format!(r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages\{package}"),
        "DisplayName",
    )
}

#[cfg(not(windows))]
fn registry_display_name(_: &str) -> Option<String> {
    None
}

/// A package logo. Manifests name `Assets\Logo.png` but ship scaled copies
/// like `Logo.scale-200.png`; the largest one is the sharpest.
fn find_logo(root: &Path, rel: &str) -> Option<PathBuf> {
    let path = root.join(rel.replace('/', "\\"));
    if path.is_file() {
        return Some(path);
    }
    let stem = path.file_stem()?.to_string_lossy().to_lowercase();
    std::fs::read_dir(path.parent()?)
        .ok()?
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            n.starts_with(&format!("{stem}.")) && n.ends_with(".png") && !n.contains("contrast")
        })
        .max_by_key(|e| e.metadata().map(|m| m.len()).unwrap_or(0))
        .map(|e| e.path())
}

/// Windows FILETIME (100 ns steps since 1601) to Unix seconds.
fn filetime_to_unix(ft: u64) -> Option<i64> {
    (ft > 0).then(|| (ft / 10_000_000) as i64 - 11_644_473_600)
}

// ---------- Just enough XML ----------

pub(super) fn strip_comments(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        rest = rest[start..].find("-->").map_or("", |end| &rest[start + end + 3..]);
    }
    out.push_str(rest);
    out
}

/// The text of the first `<tag>...</tag>` (any namespace prefix on the tag is fine).
pub(super) fn xml_text(xml: &str, tag: &str) -> Option<String> {
    let mut search = xml;
    loop {
        let at = search.find('<')?;
        search = &search[at + 1..];
        let name_end = search.find(|c: char| c == '>' || c == ' ' || c == '/' || c.is_whitespace())?;
        let name = &search[..name_end];
        if name.rsplit(':').next() == Some(tag) {
            let open_end = search.find('>')?;
            if search[..open_end].ends_with('/') {
                return Some(String::new());
            }
            let body = &search[open_end + 1..];
            let close = body.find("</")?;
            return Some(unescape(body[..close].trim()));
        }
    }
}

/// An attribute of the first `<element ...>`.
pub(super) fn xml_attr(xml: &str, element: &str, attr: &str) -> Option<String> {
    let mut search = xml;
    loop {
        let at = search.find('<')?;
        search = &search[at + 1..];
        let name_end = search.find(|c: char| c == '>' || c == '/' || c.is_whitespace())?;
        if search[..name_end].rsplit(':').next() != Some(element) {
            continue;
        }
        let tag = &search[name_end..search.find('>')?];
        let needle = format!("{attr}=\"");
        let mut from = 0;
        while let Some(i) = tag[from..].find(&needle) {
            let start = from + i;
            // A whole attribute name, not the end of a longer one.
            if start == 0 || tag[..start].ends_with(char::is_whitespace) {
                let value = &tag[start + needle.len()..];
                return value.find('"').map(|end| unescape(&value[..end]));
            }
            from = start + needle.len();
        }
        return None;
    }
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = r#"<?xml version="1.0"?>
<Game configVersion="1">
    <!-- <TitleId>0A6D2730</TitleId> | an example in a comment -->
    <Identity Name="Microsoft.4297127D64EC6" Publisher="CN=Microsoft" Version="2.6.2.0" />
    <ShellVisuals DefaultDisplayName="Minecraft Launcher" Square150x150Logo="GraphicsLogo.png" StoreLogo="StoreLogo.png" />
    <TitleId>6AF6E7CC</TitleId>
</Game>"#;

    #[test]
    fn config_gives_title_and_xbox_title_id() {
        let c = strip_comments(CONFIG);
        assert_eq!(xml_text(&c, "TitleId").as_deref(), Some("6AF6E7CC"));
        assert_eq!(u32::from_str_radix("6AF6E7CC", 16).unwrap(), 1_794_566_092); // Galaxy's xboxone_1794566092
        assert_eq!(xml_attr(&c, "ShellVisuals", "DefaultDisplayName").as_deref(), Some("Minecraft Launcher"));
        assert_eq!(xml_attr(&c, "ShellVisuals", "Logo"), None); // not Square150x150Logo or StoreLogo
    }

    #[test]
    fn manifest_application_id_with_namespaces() {
        let m = r#"<Package><Properties><DisplayName>ms-resource:AppName</DisplayName><Logo>Assets\StoreLogo.png</Logo></Properties>
<Applications><Application Id="Minecraft" Executable="Minecraft.exe"><uap:VisualElements DisplayName="x"/></Application></Applications></Package>"#;
        assert_eq!(xml_attr(m, "Application", "Id").as_deref(), Some("Minecraft"));
        assert_eq!(xml_text(m, "Logo").as_deref(), Some(r"Assets\StoreLogo.png"));
    }

    #[test]
    fn filetimes_become_unix_seconds() {
        assert_eq!(filetime_to_unix(116_444_736_000_000_000), Some(0));
        assert_eq!(filetime_to_unix(0), None);
    }
}
