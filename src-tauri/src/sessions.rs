//! Times play sessions of games started from the hub, whatever launcher they
//! belong to. A launcher link gives the hub no process to wait on, so it
//! watches the game's own folder instead: the session runs while any process
//! started from that folder is alive.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::time::{Duration, Instant};

use crate::model::{Game, Launch};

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
        // An emulated game's folder holds its ROMs: the emulator's own folder
        // is where the processes come from.
        let folder = match &game.launch {
            Launch::Program { path, .. } => Path::new(path).parent().map(Path::to_path_buf),
            _ => game.install_dir.as_deref().map(PathBuf::from),
        }
        .filter(|f| game_folder(f));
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
