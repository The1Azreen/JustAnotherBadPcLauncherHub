//! Times play sessions of games started from the hub, whatever launcher they
//! belong to. A launcher link gives the hub no process to wait on, so it
//! watches the game's own folder instead: the session runs while any process
//! started from that folder is alive.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::time::{Duration, Instant};

use crate::model::{Game, Launch, Source};

/// How often the running processes are checked.
const POLL: Duration = Duration::from_secs(3);
/// How long a launcher gets to start the game (updates, launcher popups).
const START_WINDOW: Duration = Duration::from_secs(5 * 60);
/// How long the game may be gone before the session ends: some games
/// restart themselves, or go from their own launcher to the game.
const GRACE: Duration = Duration::from_secs(20);
/// A gap between checks longer than this is the PC sleeping, not playing.
const MAX_STEP: Duration = Duration::from_secs(30);

/// What to look for while a game is running.
pub struct Watch {
    /// Processes whose program lives under this folder belong to the game.
    folder: Option<String>,
    /// Program file names in that folder, for processes whose full path can't
    /// be read (games running as administrator, some anti-cheat).
    exe_names: HashSet<String>,
    /// The program the hub started itself, for custom and emulated games.
    child: Option<Child>,
}

impl Watch {
    /// What to watch for this launch, or `None` when the hub can't tell
    /// when the game runs (a launcher link with no install folder).
    pub fn new(game: &Game, child: Option<Child>) -> Option<Watch> {
        let folder = watch_folder(game);
        if folder.is_none() && child.is_none() {
            return None;
        }
        let exe_names = folder.as_deref().map(exe_names_in).unwrap_or_default();
        let folder = folder.map(|f| normalize(&f.to_string_lossy()));
        Some(Watch { folder, exe_names, child })
    }

    fn running(&mut self) -> bool {
        if let Some(child) = &mut self.child {
            if matches!(child.try_wait(), Ok(None)) {
                return true;
            }
            self.child = None;
        }
        let Some(folder) = &self.folder else { return false };
        processes().iter().any(|p| match &p.path {
            Some(path) => path.starts_with(folder.as_str()),
            None => self.exe_names.contains(&p.name),
        })
    }

    /// Blocks until the game has been and gone. `on_start` runs when it is
    /// first seen. Returns the minutes played, or `None` if it never ran.
    pub fn wait(mut self, on_start: impl FnOnce()) -> Option<u64> {
        let launched = Instant::now();
        let mut on_start = Some(on_start);
        let mut played = Duration::ZERO;
        let mut last_check = Instant::now();
        let mut last_seen: Option<Instant> = None;
        loop {
            let now = Instant::now();
            let step = now - last_check;
            last_check = now;
            if self.running() {
                if let Some(seen) = last_seen {
                    // Time while the PC slept isn't play.
                    if step <= MAX_STEP && now - seen <= MAX_STEP {
                        played += step;
                    }
                } else if let Some(f) = on_start.take() {
                    f();
                }
                last_seen = Some(now);
            } else {
                match last_seen {
                    Some(seen) if now - seen > GRACE => break,
                    None if now - launched > START_WINDOW => return None,
                    _ => {}
                }
            }
            std::thread::sleep(POLL);
        }
        Some((played.as_secs() + 30) / 60)
    }
}

/// The folder a game's processes run from: its install folder. A program's
/// own folder stands in only where that's the game: an emulated game (whose
/// install folder holds its ROMs) or a custom entry without one. A store
/// game started through its launcher's program (GOG's GalaxyClient.exe)
/// keeps its install folder, never the launcher's.
fn watch_folder(game: &Game) -> Option<PathBuf> {
    let program = || match &game.launch {
        Launch::Program { path, .. } => Path::new(path).parent().map(Path::to_path_buf),
        _ => None,
    };
    let folder = if game.source == Source::Emulator {
        program()
    } else {
        game.install_dir.as_deref().map(PathBuf::from).or_else(program)
    };
    folder.filter(|f| game_folder(f))
}

/// Which installed game each running program belongs to, by folder, for
/// noticing games started outside the hub.
pub struct Index {
    /// (normalized folder, game id), deepest folders first, so a game
    /// installed inside another's folder claims its own programs.
    folders: Vec<(String, String)>,
}

impl Index {
    /// Leaves out emulated games (one emulator plays many of them), games
    /// you asked not to time, and folders two games share.
    pub fn build(games: &[Game]) -> Index {
        let mut by_folder: HashMap<String, Option<String>> = HashMap::new();
        for g in games.iter().filter(|g| g.installed && !g.untracked && g.source != Source::Emulator) {
            if let Some(f) = watch_folder(g) {
                by_folder
                    .entry(normalize(&f.to_string_lossy()))
                    .and_modify(|owner| *owner = None)
                    .or_insert_with(|| Some(g.id.clone()));
            }
        }
        let mut folders: Vec<(String, String)> = by_folder.into_iter().filter_map(|(f, id)| Some((f, id?))).collect();
        folders.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.0.cmp(&b.0)));
        Index { folders }
    }

    pub fn is_empty(&self) -> bool {
        self.folders.is_empty()
    }

    fn owner(&self, path: &str) -> Option<&str> {
        self.folders.iter().find(|(f, _)| path.starts_with(f.as_str())).map(|(_, id)| id.as_str())
    }

    /// Ids of the games with a program running right now.
    pub fn running(&self) -> HashSet<String> {
        if self.folders.is_empty() {
            return HashSet::new();
        }
        processes().iter().filter_map(|p| p.path.as_deref().and_then(|path| self.owner(path))).map(str::to_string).collect()
    }
}

/// Sessions of games started outside the hub, fed what's running on each check.
#[derive(Default)]
pub struct Tracker {
    active: HashMap<String, Active>,
}

struct Active {
    /// Unix seconds when the game was first seen.
    start: i64,
    played: Duration,
    last_seen: Instant,
}

#[derive(Debug, PartialEq)]
pub enum Event {
    Started(String),
    Ended { id: String, start: i64, minutes: u64 },
}

impl Tracker {
    /// One check. `elsewhere(id)` says another timer (a launch from the hub)
    /// already has that game. `step` is the time since the last check.
    pub fn tick(
        &mut self,
        running: &HashSet<String>,
        elsewhere: impl Fn(&str) -> bool,
        now: Instant,
        step: Duration,
        unix: i64,
    ) -> Vec<Event> {
        let mut events = Vec::new();
        for id in running {
            match self.active.get_mut(id) {
                Some(a) => {
                    // Time while the PC slept isn't play.
                    if step <= MAX_STEP && now - a.last_seen <= MAX_STEP {
                        a.played += step;
                    }
                    a.last_seen = now;
                }
                None if !elsewhere(id) => {
                    self.active.insert(id.clone(), Active { start: unix, played: Duration::ZERO, last_seen: now });
                    events.push(Event::Started(id.clone()));
                }
                None => {}
            }
        }
        let gone: Vec<String> =
            self.active.iter().filter(|(_, a)| now - a.last_seen > GRACE).map(|(id, _)| id.clone()).collect();
        for id in gone {
            let a = self.active.remove(&id).expect("listed above");
            events.push(Event::Ended { id, start: a.start, minutes: (a.played.as_secs() + 30) / 60 });
        }
        events
    }

    /// Ends every session now, as when tracking is switched off.
    pub fn end_all(&mut self) -> Vec<Event> {
        self.active
            .drain()
            .map(|(id, a)| Event::Ended { id, start: a.start, minutes: (a.played.as_secs() + 30) / 60 })
            .collect()
    }
}

/// Lower-case with backslashes and a trailing separator, so a prefix test
/// can't match a sibling folder ("Game" vs "Game 2").
fn normalize(path: &str) -> String {
    let mut p = path.replace('/', "\\").to_lowercase();
    if let Some(rest) = p.strip_prefix("\\\\?\\") {
        p = rest.to_string();
    }
    if !p.ends_with('\\') {
        p.push('\\');
    }
    p
}

/// Whether a folder is specific enough to stand for one game. A drive root,
/// Windows or a shared folder like Program Files would match other programs.
fn game_folder(folder: &Path) -> bool {
    if !folder.is_dir() {
        return false;
    }
    let p = normalize(&folder.to_string_lossy());
    let windir = std::env::var("WINDIR").map(|w| normalize(&w)).unwrap_or_else(|_| "c:\\windows\\".into());
    if p.starts_with(&windir) {
        return false;
    }
    let depth = p.trim_end_matches('\\').split('\\').count();
    let last = p.trim_end_matches('\\').rsplit('\\').next().unwrap_or("");
    const SHARED: [&str; 9] = [
        "program files", "program files (x86)", "programdata", "common", "steamapps",
        "games", "windowsapps", "xboxgames", "users",
    ];
    depth >= 2 && !SHARED.contains(&last)
}

/// The program files in a game's folder, a few levels deep.
fn exe_names_in(folder: &Path) -> HashSet<String> {
    let mut names = HashSet::new();
    let mut dirs = vec![(folder.to_path_buf(), 0)];
    while let Some((dir, depth)) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let path = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                if depth < 3 {
                    dirs.push((path, depth + 1));
                }
            } else if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                let name = name.to_lowercase();
                if name.ends_with(".exe") && names.len() < 2000 {
                    names.insert(name);
                }
            }
        }
    }
    names
}

struct Process {
    /// The program file's name, lower-case.
    name: String,
    /// Its full path, normalized, when Windows lets the hub read it.
    path: Option<String>,
}

#[cfg(windows)]
fn processes() -> Vec<Process> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    let own = std::process::id();
    let mut out = Vec::new();
    // SAFETY: plain Win32 calls; every handle opened here is closed here, and
    // the buffers outlive the calls that fill them.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut entry) != 0;
        while ok {
            let pid = entry.th32ProcessID;
            if pid != 0 && pid != own {
                let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase();
                let mut path = None;
                let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                if !handle.is_null() {
                    let mut buf = [0u16; 1024];
                    let mut size = buf.len() as u32;
                    if QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size) != 0 {
                        path = Some(normalize(&String::from_utf16_lossy(&buf[..size as usize])));
                    }
                    CloseHandle(handle);
                }
                // A path gets a trailing separator from normalize; drop it so
                // it reads as a file under the folder.
                let path = path.map(|p: String| p.trim_end_matches('\\').to_string());
                out.push(Process { name, path });
            }
            ok = Process32NextW(snap, &mut entry) != 0;
        }
        CloseHandle(snap);
    }
    out
}

#[cfg(not(windows))]
fn processes() -> Vec<Process> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_match_only_their_own_files() {
        let folder = normalize(r"D:\SteamLibrary\steamapps\common\Game");
        assert_eq!(folder, r"d:\steamlibrary\steamapps\common\game\");
        assert!(r"d:\steamlibrary\steamapps\common\game\bin\game.exe".starts_with(&folder));
        assert!(!r"d:\steamlibrary\steamapps\common\game 2\game.exe".starts_with(&folder));
        assert_eq!(normalize(r"\\?\C:\XboxGames\Halo\Content"), r"c:\xboxgames\halo\content\");
    }

    #[test]
    fn shared_folders_are_not_game_folders() {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
        assert!(!game_folder(Path::new(&windir)));
        assert!(!game_folder(Path::new(&format!(r"{windir}\System32"))));
        assert!(!game_folder(Path::new(r"C:\Program Files")));
        assert!(!game_folder(Path::new(r"C:\")));
        assert!(game_folder(&std::env::current_dir().unwrap()));
    }

    #[test]
    fn a_launcher_program_never_stands_for_the_game() {
        let here = std::env::current_dir().unwrap();
        let src = here.join("src");
        let launcher = here.join("icons").join("launcher.exe"); // only its folder matters
        let galaxy_game = Game {
            source: Source::Gog,
            install_dir: Some(src.to_string_lossy().to_string()),
            launch: Launch::Program { path: launcher.to_string_lossy().to_string(), args: String::new(), cwd: String::new() },
            ..Default::default()
        };
        assert_eq!(watch_folder(&galaxy_game), Some(src.clone()));
        // An emulated game: the emulator's folder, not the ROMs'.
        let emulated = Game { source: Source::Emulator, ..galaxy_game.clone() };
        assert_eq!(watch_folder(&emulated), Some(here.join("icons")));
        // A custom program with no install folder: its own folder.
        let custom = Game { source: Source::Custom, install_dir: None, ..galaxy_game };
        assert_eq!(watch_folder(&custom), Some(here.join("icons")));
    }

    #[test]
    fn the_deepest_folder_owns_a_program() {
        let index = Index {
            folders: vec![
                (normalize(r"D:\Games\Big Game\Mods\Tool"), "tool".into()),
                (normalize(r"D:\Games\Big Game"), "big".into()),
            ],
        };
        assert_eq!(index.owner(r"d:\games\big game\bin\game.exe"), Some("big"));
        assert_eq!(index.owner(r"d:\games\big game\mods\tool\tool.exe"), Some("tool"));
        assert_eq!(index.owner(r"d:\games\big game 2\game.exe"), None);
    }

    #[test]
    fn shared_and_untracked_folders_are_left_out() {
        let dir = std::env::current_dir().unwrap().to_string_lossy().to_string();
        let game = |id: &str, untracked: bool| Game {
            id: id.into(),
            installed: true,
            untracked,
            install_dir: Some(dir.clone()),
            launch: Launch::Uri { uri: "x://".into() },
            ..Default::default()
        };
        assert_eq!(Index::build(&[game("a", false)]).folders.len(), 1);
        assert!(Index::build(&[game("a", false), game("b", false)]).folders.is_empty());
        assert!(Index::build(&[game("a", true)]).folders.is_empty());
    }

    #[test]
    fn a_session_runs_from_first_sight_until_the_game_is_gone() {
        let mut t = Tracker::default();
        let t0 = Instant::now();
        let step = Duration::from_secs(5);
        let on = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<HashSet<_>>();
        let none = |_: &str| false;

        assert_eq!(t.tick(&on(&["a"]), none, t0, step, 1_000), [Event::Started("a".into())]);
        // A game the hub launched is its own timer's.
        assert!(t.tick(&on(&["a", "b"]), |id| id == "b", t0 + step, step, 1_005).is_empty());
        let mut now = t0 + step;
        for _ in 0..24 {
            now += step;
            t.tick(&on(&["a"]), none, now, step, 0);
        }
        // Gone, but within the grace period: still running.
        now += step;
        assert!(t.tick(&on(&[]), none, now, step, 0).is_empty());
        now += GRACE;
        assert_eq!(t.tick(&on(&[]), none, now, step, 0), [Event::Ended { id: "a".into(), start: 1_000, minutes: 2 }]);
    }

    #[test]
    fn sees_running_processes_with_paths() {
        let list = processes();
        assert!(list.iter().any(|p| p.name == "explorer.exe"));
        assert!(list.iter().any(|p| p.path.as_deref().is_some_and(|x| x.ends_with(r"\explorer.exe"))));
    }
}

#[cfg(all(test, windows))]
mod live {
    use super::*;
    use crate::model::{Game, Launch, Source};
    use std::os::windows::process::CommandExt;

    /// Starts a stand-in "game" (a copy of ping.exe in its own folder) the
    /// way a launcher would, without the hub holding its process, and checks
    /// the folder watch times it. Takes about a minute and a half.
    #[test]
    #[ignore]
    fn times_a_game_started_by_someone_else() {
        let dir = std::env::temp_dir().join("launcher-hub-session-test").join("Stand-in Game");
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let exe = dir.join("bin").join("standin.exe");
        std::fs::copy(r"C:\Windows\System32\PING.EXE", &exe).unwrap();
        let game = Game {
            id: "test:1".into(),
            source: Source::Steam,
            title: "Stand-in".into(),
            install_dir: Some(dir.to_string_lossy().to_string()),
            launch: Launch::Uri { uri: "steam://rungameid/1".into() },
            ..Default::default()
        };
        let watch = Watch::new(&game, None).expect("the folder can be watched");
        // CREATE_NO_WINDOW: nothing shows on screen.
        let mut child = std::process::Command::new(&exe).args(["-n", "75", "127.0.0.1"])
            .creation_flags(0x0800_0000).stdout(std::process::Stdio::null()).spawn().unwrap();
        let started = std::sync::atomic::AtomicBool::new(false);
        let t = Instant::now();
        let minutes = watch.wait(|| started.store(true, std::sync::atomic::Ordering::SeqCst));
        let _ = child.wait();
        println!("{minutes:?} minutes after {:?}", t.elapsed());
        assert!(started.into_inner());
        assert_eq!(minutes, Some(1));
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}
