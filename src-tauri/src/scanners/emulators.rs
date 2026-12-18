//! Emulated games. Each emulator you set up names its program, its command
//! line and the folders holding its games; every rescan walks those folders.
//! PS3 and PS4 games kept as folders are found by their PARAM.SFO.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::rom_art;
use crate::model::{Game, Launch, Source};

/// One emulator as you set it up. Stored in `library.json`.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Emulator {
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// The emulator's program.
    pub exe: String,
    /// Its command line; `{rom}` becomes the game's file.
    #[serde(default)]
    pub args: String,
    /// The platform of its games. Empty: guessed from each file's extension.
    #[serde(default)]
    pub platform: String,
    /// File types it plays, lowercase without the dot.
    #[serde(default)]
    pub extensions: Vec<String>,
    /// Folders to look in, subfolders included.
    #[serde(default)]
    pub folders: Vec<String>,
    /// "ps3" or "ps4": also find games kept as folders, by their PARAM.SFO.
    #[serde(default)]
    pub game_folders: String,
}

/// A known emulator: picking its program fills in the rest.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub name: &'static str,
    /// The start of its program's file name, lowercase.
    pub exe: &'static str,
    pub platform: &'static str,
    pub args: &'static str,
    pub extensions: &'static [&'static str],
    pub game_folders: &'static str,
}

const fn preset(
    name: &'static str,
    exe: &'static str,
    platform: &'static str,
    args: &'static str,
    extensions: &'static [&'static str],
) -> Preset {
    Preset { name, exe, platform, args, extensions, game_folders: "" }
}

/// RetroArch runs one core per system, named on its command line.
macro_rules! retroarch {
    ($system:literal, $core:literal, $exts:expr) => {
        preset(
            concat!("RetroArch: ", $system),
            "retroarch",
            $system,
            concat!(r#"-L "cores\"#, $core, r#"_libretro.dll" "{rom}""#),
            $exts,
        )
    };
}

pub const PRESETS: &[Preset] = &[
    preset("DuckStation", "duckstation", "PS1", r#"-batch -- "{rom}""#, &["cue", "chd", "m3u", "pbp", "iso", "img", "ecm", "mds", "bin"]),
    preset("PCSX2", "pcsx2", "PS2", r#"-batch -- "{rom}""#, &["iso", "chd", "cso", "zso", "gz", "cue", "bin", "elf"]),
    Preset { name: "RPCS3", exe: "rpcs3", platform: "PS3", args: r#"--no-gui "{rom}""#, extensions: &[], game_folders: "ps3" },
    Preset { name: "shadPS4", exe: "shadps4", platform: "PS4", args: r#"-g "{rom}""#, extensions: &[], game_folders: "ps4" },
    preset("PPSSPP", "ppsspp", "PSP", r#""{rom}""#, &["iso", "cso", "chd", "pbp"]),
    preset("Dolphin (Wii)", "dolphin", "Wii", r#"-b -e "{rom}""#, &["wbfs", "iso", "rvz", "wia", "gcz", "ciso", "wad"]),
    preset("Dolphin (GameCube)", "dolphin", "GameCube", r#"-b -e "{rom}""#, &["iso", "gcm", "rvz", "gcz", "ciso"]),
    preset("Cemu", "cemu", "Wii U", r#"-g "{rom}""#, &["wua", "wud", "wux", "rpx"]),
    preset("Ryujinx", "ryujinx", "Switch", r#""{rom}""#, &["nsp", "xci"]),
    preset("Eden", "eden", "Switch", r#"-g "{rom}""#, &["nsp", "xci"]),
    preset("Citron", "citron", "Switch", r#"-g "{rom}""#, &["nsp", "xci"]),
    preset("Azahar", "azahar", "3DS", r#""{rom}""#, &["3ds", "cci", "cxi", "3dsx", "app"]),
    preset("Citra", "citra", "3DS", r#""{rom}""#, &["3ds", "cci", "cxi", "3dsx", "app"]),
    preset("melonDS", "melonds", "DS", r#""{rom}""#, &["nds", "dsi", "srl", "zip", "7z"]),
    preset("mGBA", "mgba", "", r#""{rom}""#, &["gba", "gb", "gbc", "zip", "7z"]),
    preset("Snes9x", "snes9x", "SNES", r#""{rom}""#, &["sfc", "smc", "zip"]),
    preset("Project64", "project64", "N64", r#""{rom}""#, &["z64", "n64", "v64", "zip", "7z"]),
    preset("simple64", "simple64", "N64", r#""{rom}""#, &["z64", "n64", "v64", "zip", "7z"]),
    preset("Rosalie's Mupen GUI", "rmg", "N64", r#""{rom}""#, &["z64", "n64", "v64", "zip", "7z"]),
    preset("Flycast", "flycast", "Dreamcast", r#""{rom}""#, &["gdi", "cdi", "chd", "cue"]),
    preset("Redream", "redream", "Dreamcast", r#""{rom}""#, &["gdi", "cdi", "chd", "cue"]),
    preset("Mesen", "mesen", "NES", r#""{rom}""#, &["nes", "fds", "zip", "7z"]),
    preset("Xenia", "xenia", "Xbox 360", r#""{rom}""#, &["iso", "xex", "zar"]),
    preset("xemu", "xemu", "Xbox", r#"-dvd_path "{rom}""#, &["iso", "xiso"]),
    retroarch!("NES", "fceumm", &["nes", "fds", "zip", "7z"]),
    retroarch!("SNES", "snes9x", &["sfc", "smc", "zip", "7z"]),
    retroarch!("N64", "mupen64plus_next", &["z64", "n64", "v64", "zip", "7z"]),
    retroarch!("Game Boy", "gambatte", &["gb", "zip", "7z"]),
    retroarch!("Game Boy Color", "gambatte", &["gbc", "zip", "7z"]),
    retroarch!("Game Boy Advance", "mgba", &["gba", "zip", "7z"]),
    retroarch!("DS", "melondsds", &["nds", "zip", "7z"]),
    retroarch!("Virtual Boy", "mednafen_vb", &["vb", "zip", "7z"]),
    retroarch!("Pokemon Mini", "pokemini", &["min", "zip", "7z"]),
    retroarch!("Genesis", "genesis_plus_gx", &["md", "gen", "smd", "bin", "zip", "7z"]),
    retroarch!("Master System", "genesis_plus_gx", &["sms", "zip", "7z"]),
    retroarch!("Game Gear", "genesis_plus_gx", &["gg", "zip", "7z"]),
    retroarch!("Sega CD", "genesis_plus_gx", &["cue", "chd", "m3u"]),
    retroarch!("Saturn", "mednafen_saturn", &["cue", "chd", "m3u", "ccd"]),
    retroarch!("Dreamcast", "flycast", &["gdi", "cdi", "chd", "m3u", "zip", "7z"]),
    retroarch!("PS1", "swanstation", &["cue", "chd", "m3u", "pbp", "iso"]),
    retroarch!("PSP", "ppsspp", &["iso", "cso", "chd", "pbp"]),
    retroarch!("PC Engine", "mednafen_pce_fast", &["pce", "cue", "chd", "zip", "7z"]),
];

/// The platform a file's extension gives away, for emulators set to guess.
fn platform_of_extension(ext: &str) -> &'static str {
    match ext {
        "nes" | "fds" => "NES",
        "sfc" | "smc" => "SNES",
        "n64" | "z64" | "v64" => "N64",
        "gb" => "Game Boy",
        "gbc" => "Game Boy Color",
        "gba" => "Game Boy Advance",
        "nds" | "dsi" | "srl" => "DS",
        "3ds" | "cci" | "cxi" | "3dsx" => "3DS",
        "vb" => "Virtual Boy",
        "min" => "Pokemon Mini",
        "md" | "gen" | "smd" => "Genesis",
        "sms" => "Master System",
        "gg" => "Game Gear",
        "pce" => "PC Engine",
        "gdi" | "cdi" => "Dreamcast",
        "wbfs" | "wad" => "Wii",
        "gcm" => "GameCube",
        "nsp" | "xci" => "Switch",
        "wua" | "wud" | "wux" | "rpx" => "Wii U",
        "cso" => "PSP",
        "xex" => "Xbox 360",
        _ => "Other",
    }
}

/// Disc images that list other files: those files are not games of their own.
const LISTS: &[&str] = &["m3u", "cue", "gdi"];

/// Most folders and files one scan will look at, so pointing an emulator at
/// a whole drive cannot hang the app.
const BUDGET: usize = 200_000;
const MAX_DEPTH: usize = 8;

/// A game found on disk, before it becomes a `Game`.
struct Found {
    /// What the emulator is given: the ROM, or a folder game's EBOOT.BIN.
    target: PathBuf,
    /// The folder to open for "Open folder".
    folder: PathBuf,
    title: String,
    /// The name to look the cover up by: the file name, which for most
    /// dumps carries the region tags libretro's names use.
    art_name: String,
    platform: String,
    local_covers: Vec<PathBuf>,
}

pub fn scan(emulators: &[Emulator], art_dir: &Path, warnings: &mut Vec<String>) -> Vec<Game> {
    let mut games = Vec::new();
    let mut seen = HashSet::new();
    let mut by_platform: HashMap<String, Vec<(usize, String, String)>> = HashMap::new();
    let mut budget = BUDGET;

    for emu in emulators {
        if !Path::new(&emu.exe).is_file() {
            warnings.push(format!("{}: program not found at {}", emu.name, emu.exe));
        }
        let exts: HashSet<String> = emu.extensions.iter().map(|e| e.trim().trim_start_matches('.').to_lowercase()).collect();
        let mut found = Vec::new();
        for folder in &emu.folders {
            let root = Path::new(folder);
            if !root.is_dir() {
                warnings.push(format!("{}: folder not found: {folder}", emu.name));
                continue;
            }
            walk(root, true, 0, emu, &exts, &mut found, &mut budget);
        }
        if emu.game_folders == "ps3" {
            found.extend(rpcs3_games(Path::new(&emu.exe), emu));
        }
        if budget == 0 {
            warnings.push(format!("{}: stopped looking after {BUDGET} files; pick smaller folders", emu.name));
        }

        for f in found {
            let target = f.target.to_string_lossy().to_string();
            if !seen.insert(target.to_lowercase().replace('/', "\\")) {
                continue; // already listed under another emulator or folder
            }
            by_platform.entry(f.platform.clone()).or_default().push((games.len(), f.art_name.clone(), f.title.clone()));
            games.push(Game {
                id: format!("rom:{target}"),
                source: Source::Emulator,
                title: f.title,
                platform: f.platform,
                install_dir: Some(f.folder.to_string_lossy().to_string()),
                launch: Launch::Program { path: emu.exe.clone(), args: fill_args(&emu.args, &target), cwd: String::new() },
                covers: f.local_covers.iter().map(|p| p.to_string_lossy().to_string()).collect(),
                installed: true,
                emulator: emu.name.clone(),
                ..Default::default()
            });
        }
    }

    // Box art from the libretro thumbnail project, by platform.
    for (platform, entries) in by_platform {
        let Some(index) = rom_art::index_for(&platform, art_dir, warnings) else { continue };
        for (i, art_name, title) in entries {
            if let Some(url) = index.find(&art_name, &title) {
                // Before the game's own icons, after an image you placed beside it.
                let local_first = games[i].covers.iter().take_while(|c| !is_console_icon(c)).count();
                games[i].covers.insert(local_first, url);
            }
        }
    }
    games
}

/// The emulator's command line for one game.
fn fill_args(template: &str, target: &str) -> String {
    let template = template.trim();
    if template.contains("{rom}") {
        template.replace("{rom}", target)
    } else if template.is_empty() {
        format!("\"{target}\"")
    } else {
        format!("{template} \"{target}\"")
    }
}

fn walk(dir: &Path, is_root: bool, depth: usize, emu: &Emulator, exts: &HashSet<String>, out: &mut Vec<Found>, budget: &mut usize) {
    if *budget == 0 {
        return;
    }
    if let Some(game) = folder_game(dir, emu) {
        out.push(game);
        return; // its insides are the game's own files
    }
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    let mut program_folder = false;
    for entry in entries.flatten() {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name.starts_with('$') || name == "System Volume Information" {
            continue;
        }
        match entry.file_type() {
            Ok(t) if t.is_dir() => dirs.push(path),
            Ok(_) => {
                if let Some(ext) = path.extension().and_then(|e| e.to_str()).map(str::to_lowercase) {
                    program_folder |= matches!(ext.as_str(), "exe" | "dll") && !exts.contains(&ext);
                    if exts.contains(&ext) {
                        files.push((path, ext));
                    }
                }
            }
            Err(_) => {}
        }
    }

    // A program's own folder (a tool kept among the ROMs, its menu discs and
    // all) holds no games.
    if program_folder && !is_root {
        return;
    }

    // Leave out the tracks and discs a .cue, .gdi or .m3u lists.
    let listed: HashSet<String> = files
        .iter()
        .filter(|(_, ext)| LISTS.contains(&ext.as_str()))
        .flat_map(|(path, ext)| listed_files(path, ext))
        .collect();
    files.retain(|(path, _)| !listed.contains(&file_name_lower(path)));
    files.sort();

    let only_one = files.len() == 1;
    for (path, ext) in files {
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        // A lone disc in its own folder is better named by the folder:
        // "Fire Emblem [RFEE01]\RFEE01.wbfs", "Maken X\disc.gdi".
        let folder_name = dir.file_name().map(|s| s.to_string_lossy().to_string());
        let by_folder = !is_root && only_one && (looks_like_id(&stem) || matches!(ext.as_str(), "cue" | "gdi" | "m3u" | "cdi" | "chd"));
        let name = match (&folder_name, by_folder) {
            (Some(f), true) => f.clone(),
            _ => stem.clone(),
        };
        let platform = if emu.platform.trim().is_empty() { platform_of_extension(&ext).to_string() } else { emu.platform.trim().to_string() };
        out.push(Found {
            local_covers: images_beside(&path),
            target: path,
            folder: dir.to_path_buf(),
            title: clean_title(&name),
            art_name: name,
            platform,
        });
    }

    if depth < MAX_DEPTH {
        dirs.sort();
        for d in dirs {
            walk(&d, false, depth + 1, emu, exts, out, budget);
        }
    }
}

fn file_name_lower(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// The files a .cue, .gdi or .m3u refers to, by lowercase file name.
fn listed_files(path: &Path, ext: &str) -> Vec<String> {
    let Ok(bytes) = fs::read(path) else { return Vec::new() };
    if bytes.len() > 64 * 1024 {
        return Vec::new(); // not a text list
    }
    let text = String::from_utf8_lossy(&bytes);
    let name_of = |s: &str| Path::new(s.trim().trim_matches('"')).file_name().map(|n| n.to_string_lossy().to_lowercase());
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            match ext {
                // FILE "Game (Track 1).bin" BINARY
                "cue" => {
                    let rest = line.strip_prefix("FILE ").or_else(|| line.strip_prefix("file "))?;
                    let name = match rest.strip_prefix('"') {
                        Some(q) => q.split('"').next()?,
                        None => rest.split_whitespace().next()?,
                    };
                    name_of(name)
                }
                // 1 0 4 2352 "track01.bin" 0
                "gdi" => {
                    let name = match line.split_once('"') {
                        Some((_, q)) => q.split('"').next()?,
                        None => line.split_whitespace().nth(4)?,
                    };
                    name_of(name)
                }
                _ if line.is_empty() || line.starts_with('#') => None,
                _ => name_of(line),
            }
        })
        .collect()
}

/// A disc serial or title ID used as a file name, like `RFEE01`, `RDQEGD`
/// (Wii and GameCube IDs are six characters) or `SLUS_200.62`.
fn looks_like_id(stem: &str) -> bool {
    let s: String = stem.chars().filter(|c| !matches!(c, '_' | '.' | '-')).collect();
    (4..=10).contains(&s.len())
        && s.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && (s.len() == 6 || s.chars().any(|c| c.is_ascii_digit()))
}

/// Open PS2 Loader names games "SLUS_202.59.Title": the serial goes.
fn strip_serial(name: &str) -> &str {
    let b = name.as_bytes();
    let serial = b.len() > 12
        && b[..4].iter().all(u8::is_ascii_uppercase)
        && matches!(b[4], b'_' | b' ' | b'-')
        && b[5..8].iter().all(u8::is_ascii_digit)
        && b[8] == b'.'
        && b[9..11].iter().all(u8::is_ascii_digit)
        && matches!(b[11], b'.' | b' ');
    if serial { &name[12..] } else { name }
}

/// Cover images you placed next to a ROM, named like it.
fn images_beside(rom: &Path) -> Vec<PathBuf> {
    ["png", "jpg", "jpeg", "webp"].iter().map(|e| rom.with_extension(e)).filter(|p| p.is_file()).collect()
}

/// A title from a file or folder name: dump tags such as "(USA)" and "[!]"
/// dropped, but a disc number kept so multi-disc games stay apart.
pub fn clean_title(name: &str) -> String {
    let name = strip_serial(name);
    let mut out = String::new();
    let mut disc = None;
    let mut chars = name.chars().peekable();
    while let Some(c) = chars.next() {
        let close = match c {
            '(' => ')',
            '[' => ']',
            '{' => '}',
            _ => {
                out.push(c);
                continue;
            }
        };
        let mut tag = String::new();
        for t in chars.by_ref() {
            if t == close {
                break;
            }
            tag.push(t);
        }
        let lower = tag.to_lowercase();
        if let Some(n) = lower.strip_prefix("disc").or_else(|| lower.strip_prefix("disk")) {
            disc = Some(n.trim().to_string());
        }
    }
    // "Ratchet & Clank_ Quest for Booty": an underscore stood in for a colon.
    let mut title = out.replace("_ ", ": ").replace('_', " ");
    title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = title.trim_matches(|c: char| c == '-' || c == ',' || c.is_whitespace()).to_string();
    let title = if title.is_empty() { name.trim().to_string() } else { title };
    match disc {
        Some(n) if !n.is_empty() => format!("{title} (Disc {n})"),
        _ => title,
    }
}

// ---------- PS3 and PS4 games kept as folders ----------

/// A PS3 disc folder (PS3_GAME\PARAM.SFO), an installed PS3 game
/// (PARAM.SFO and USRDIR\EBOOT.BIN), or a PS4 game (sce_sys\param.sfo).
fn folder_game(dir: &Path, emu: &Emulator) -> Option<Found> {
    let (sfo, boot, icons) = match emu.game_folders.as_str() {
        "ps3" if dir.join("PS3_GAME").join("PARAM.SFO").is_file() => {
            let game = dir.join("PS3_GAME");
            (game.join("PARAM.SFO"), game.join("USRDIR").join("EBOOT.BIN"), vec![game.join("ICON0.PNG")])
        }
        "ps3" if dir.join("PARAM.SFO").is_file() && dir.join("USRDIR").join("EBOOT.BIN").is_file() => {
            (dir.join("PARAM.SFO"), dir.join("USRDIR").join("EBOOT.BIN"), vec![dir.join("ICON0.PNG")])
        }
        "ps4" if dir.join("sce_sys").join("param.sfo").is_file() && dir.join("eboot.bin").is_file() => {
            (dir.join("sce_sys").join("param.sfo"), dir.join("eboot.bin"), vec![dir.join("sce_sys").join("icon0.png")])
        }
        _ => return None,
    };
    let params = read_sfo(&sfo).unwrap_or_default();
    // Updates, patches and DLC have a PARAM.SFO too, but are not games.
    let ps4 = emu.game_folders == "ps4";
    if let Some(cat) = params.get("CATEGORY") {
        let is_game = if ps4 { cat.starts_with("gd") } else { matches!(cat.as_str(), "DG" | "HG") };
        if !is_game {
            return None;
        }
    }
    let folder_name = dir.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let title = params
        .get("TITLE")
        .map(|t| t.replace(['\n', '\r'], " ").replace(['™', '®', '©'], ""))
        .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| clean_title(&folder_name));
    Some(Found {
        target: boot,
        folder: dir.to_path_buf(),
        art_name: title.clone(),
        title,
        platform: match emu.platform.trim() {
            "" if ps4 => "PS4".to_string(),
            "" => "PS3".to_string(),
            p => p.to_string(),
        },
        local_covers: icons.into_iter().filter(|p| p.is_file()).collect(),
    })
}

/// Whether a cover is a console's small icon (ICON0), used only as a last resort.
fn is_console_icon(cover: &str) -> bool {
    cover.to_lowercase().ends_with("icon0.png")
}

/// Games RPCS3 itself knows: installed ones in its dev_hdd0\game folder,
/// and disc games you booted from elsewhere, listed in games.yml.
fn rpcs3_games(exe: &Path, emu: &Emulator) -> Vec<Found> {
    let Some(base) = exe.parent() else { return Vec::new() };
    let mut out = Vec::new();

    // dev_hdd0 can be moved in RPCS3's settings (config\vfs.yml).
    let vfs = fs::read_to_string(base.join("config").join("vfs.yml")).unwrap_or_default();
    let hdd0 = vfs
        .lines()
        .find_map(|l| l.trim().strip_prefix("/dev_hdd0/:"))
        .map(|p| p.trim().trim_matches('"').replace("$(EmulatorDir)", &format!("{}/", base.to_string_lossy())))
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| base.join("dev_hdd0"));
    if let Ok(entries) = fs::read_dir(hdd0.join("game")) {
        let mut dirs: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort();
        out.extend(dirs.iter().filter_map(|d| folder_game(d, emu)));
    }

    for yml in [base.join("config").join("games.yml"), base.join("games.yml")] {
        let Ok(text) = fs::read_to_string(&yml) else { continue };
        for line in text.lines() {
            let Some((_, path)) = line.split_once(':') else { continue };
            let path = path.trim().trim_matches('"');
            if path.is_empty() {
                continue;
            }
            let dir = PathBuf::from(path.trim_end_matches(['/', '\\']).replace('/', "\\"));
            if let Some(game) = folder_game(&dir, emu) {
                out.push(game);
            }
        }
        break;
    }
    out
}

/// The text values in a PS3/PS4/PSP PARAM.SFO file (TITLE, TITLE_ID, CATEGORY...).
pub fn read_sfo(path: &Path) -> Option<HashMap<String, String>> {
    let data = fs::read(path).ok()?;
    parse_sfo(&data)
}

fn parse_sfo(data: &[u8]) -> Option<HashMap<String, String>> {
    let u16_at = |i: usize| data.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize);
    let u32_at = |i: usize| data.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    if data.get(0..4)? != b"\0PSF" {
        return None;
    }
    let (keys, values, count) = (u32_at(8)?, u32_at(12)?, u32_at(16)?);
    let mut out = HashMap::new();
    for i in 0..count.min(256) {
        let entry = 20 + i * 16;
        let (key_at, format, len, value_at) = (u16_at(entry)?, u16_at(entry + 2)?, u32_at(entry + 4)?, u32_at(entry + 12)?);
        if format != 0x0204 && format != 0x0004 {
            continue; // numbers
        }
        let key_start = keys + key_at;
        let key_end = key_start + data.get(key_start..)?.iter().position(|&b| b == 0)?;
        let key = String::from_utf8_lossy(&data[key_start..key_end]).to_string();
        let value = data.get(values + value_at..values + value_at + len)?;
        let value = String::from_utf8_lossy(value).trim_end_matches('\0').to_string();
        out.insert(key, value);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_lose_dump_tags_but_keep_discs() {
        assert_eq!(clean_title("Banjo-Kazooie (USA) (Rev 1)"), "Banjo-Kazooie");
        assert_eq!(clean_title("Fire Emblem [RFEE01]"), "Fire Emblem");
        assert_eq!(clean_title("Ratchet & Clank_ Quest For Booty [BCES00301]"), "Ratchet & Clank: Quest For Booty");
        assert_eq!(clean_title("Sakura Wars 1 (English v2.1.1)[Disc 1]"), "Sakura Wars 1 (Disc 1)");
        assert_eq!(clean_title("[CDI] Sakura Wars - Columns 2 (English v2.0)"), "Sakura Wars - Columns 2");
        assert_eq!(clean_title("(USA)"), "(USA)");
        assert_eq!(clean_title("SLUS_202.59.Wizardry Tale of the Forsaken Land"), "Wizardry Tale of the Forsaken Land");
    }

    #[test]
    fn ids_are_told_from_names() {
        assert!(looks_like_id("RFEE01") && looks_like_id("RDQEGD") && looks_like_id("SLUS_200.62") && looks_like_id("BCES00301"));
        assert!(!looks_like_id("SAKURA TAISEN_1") && !looks_like_id("disc") && !looks_like_id("Tetris") && !looks_like_id("DISC"));
    }

    #[test]
    fn args_get_the_rom() {
        assert_eq!(fill_args(r#"-b -e "{rom}""#, r"D:\a b.iso"), r#"-b -e "D:\a b.iso""#);
        assert_eq!(fill_args("", r"D:\a.nds"), r#""D:\a.nds""#);
        assert_eq!(fill_args("-f", r"D:\a.nds"), r#"-f "D:\a.nds""#);
    }

    #[test]
    fn cue_and_gdi_hide_their_tracks() {
        let dir = std::env::temp_dir().join(format!("hub-emu-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for f in ["Game (Track 1).bin", "Game (Track 2).bin", "track01.raw", "track02.bin", "Other.bin"] {
            fs::write(dir.join(f), b"x").unwrap();
        }
        fs::write(dir.join("Game.cue"), "FILE \"Game (Track 1).bin\" BINARY\r\n  TRACK 01 MODE2/2352\r\nFILE \"Game (Track 2).bin\" BINARY\r\n").unwrap();
        fs::write(dir.join("disc.gdi"), "2\n1 0 4 2352 track01.raw 0\n2 600 0 2352 \"track02.bin\" 0\n").unwrap();
        let emu = Emulator { name: "t".into(), platform: "PS1".into(), ..Default::default() };
        let exts = ["cue", "gdi", "bin", "raw"].iter().map(|s| s.to_string()).collect();
        let mut found = Vec::new();
        walk(&dir, true, 0, &emu, &exts, &mut found, &mut 1000);
        let mut names: Vec<String> = found.iter().map(|f| file_name_lower(&f.target)).collect();
        names.sort();
        assert_eq!(names, ["disc.gdi", "game.cue", "other.bin"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn param_sfo_is_read() {
        // Header, two entries (TITLE, CATEGORY), key table, data table.
        let keys = b"CATEGORY\0TITLE\0";
        let mut data = Vec::new();
        data.extend(b"\0PSF");
        data.extend(1u32.to_le_bytes());
        let key_table = 20 + 2 * 16;
        let data_table = key_table + keys.len();
        data.extend((key_table as u32).to_le_bytes());
        data.extend((data_table as u32).to_le_bytes());
        data.extend(2u32.to_le_bytes());
        for (key_at, len, at) in [(0u16, 3u32, 0u32), (9, 8, 4)] {
            data.extend(key_at.to_le_bytes());
            data.extend(0x0204u16.to_le_bytes());
            data.extend(len.to_le_bytes());
            data.extend(len.to_le_bytes());
            data.extend(at.to_le_bytes());
        }
        data.extend(keys);
        data.extend(b"DG\0\0Game\nX\0\0");
        let sfo = parse_sfo(&data).unwrap();
        assert_eq!(sfo["CATEGORY"], "DG");
        assert_eq!(sfo["TITLE"], "Game\nX");
    }

    /// Scans the ROM folders on this machine with a profile per system:
    /// `cargo test print_rom_scan -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn print_rom_scan() {
        let root = r"D:\ROMS";
        let profile = |name: &str, platform: &str, folder: &str, exts: &[&str], game_folders: &str| Emulator {
            name: name.into(),
            exe: r"C:\missing\emu.exe".into(),
            platform: platform.into(),
            extensions: exts.iter().map(|s| s.to_string()).collect(),
            folders: vec![format!(r"{root}\{folder}")],
            game_folders: game_folders.into(),
            ..Default::default()
        };
        let emus = vec![
            profile("Dolphin", "Wii", r"Nintendo\Console\7. WII", &["wbfs", "iso"], ""),
            profile("RPCS3", "PS3", r"Playstation\CONSOLE\Playstation 3", &[], "ps3"),
            profile("PCSX2", "PS2", r"Playstation\CONSOLE\Playstation 2", &["iso", "cue", "chd"], ""),
            profile("Flycast", "Dreamcast", r"Sega\Console\DREAMCAST", &["gdi", "cdi", "chd", "zip", "7z"], ""),
            profile("Saturn", "Saturn", r"Sega\Console\SATURN", &["cue", "chd", "7z"], ""),
            profile("melonDS", "DS", r"Nintendo\Handheld\4. DS", &["nds", "zip", "7z"], ""),
            profile("N64", "N64", r"Nintendo\Console\4. N64", &["z64", "zip"], ""),
        ];
        let art = std::env::temp_dir().join("hub-rom-art-test");
        let mut warnings = Vec::new();
        let started = std::time::Instant::now();
        let games = scan(&emus, &art, &mut warnings);
        println!("{} games in {:?}", games.len(), started.elapsed());
        let mut per: HashMap<&str, (usize, usize)> = HashMap::new();
        for g in &games {
            let e = per.entry(g.platform.as_str()).or_default();
            e.0 += 1;
            e.1 += usize::from(g.covers.iter().any(|c| c.starts_with("https://")));
        }
        println!("per platform (games, with box art): {per:?}");
        for g in games.iter().filter(|g| g.platform != "DS" && g.platform != "N64").take(60) {
            println!("{:<10} {:<45} {}", g.platform, g.title, g.covers.first().map(String::as_str).unwrap_or("-"));
        }
        println!("warnings: {warnings:?}");
    }
}
