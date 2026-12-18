use std::path::Path;
use std::process::{Child, Command};

use crate::model::Launch;

/// Starts a game. For a program, returns its process so the caller can time
/// the session; launcher links return `None` (the launcher keeps playtime).
pub fn launch(target: &Launch) -> Result<Option<Child>, String> {
    match target {
        Launch::None => Err("This game has no launch target yet. Edit it to add one.".into()),
        Launch::Uri { uri } => open_with_shell(uri).map(|()| None),
        Launch::Program { path, args, cwd } => {
            let exe = Path::new(path);
            if !exe.exists() {
                return Err(format!("Program not found: {path}"));
            }
            let mut cmd = Command::new(exe);
            add_args(&mut cmd, args);
            let dir = if cwd.trim().is_empty() {
                exe.parent().map(Path::to_path_buf)
            } else {
                Some(cwd.into())
            };
            if let Some(dir) = dir {
                cmd.current_dir(dir);
            }
            cmd.spawn().map(Some).map_err(|e| format!("Could not start {path}: {e}"))
        }
    }
}

/// Opens a URI, URL or folder the way double-clicking it would.
pub fn open_with_shell(target: &str) -> Result<(), String> {
    #[cfg(windows)]
    let mut cmd = Command::new("explorer");
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("open");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = Command::new("xdg-open");
    cmd.arg(target)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open {target}: {e}"))
}

/// Arguments are kept as one string and passed through untouched on Windows,
/// so quoting works exactly as it would in a shortcut's Target field.
fn add_args(cmd: &mut Command, args: &str) {
    if args.trim().is_empty() {
        return;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.raw_arg(args);
    }
    #[cfg(not(windows))]
    cmd.args(args.split_whitespace());
}
