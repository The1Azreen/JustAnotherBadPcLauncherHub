//! Battle.net: `%ProgramData%\Battle.net\Agent\product.db` is a protobuf
//! list of what Blizzard's agent has installed, the Battle.net app itself
//! included. Each install has a uid (`fenris`), a product code (`Fen`), the
//! folder, and whether it is installed. Games start through the app with
//! `Battle.net.exe --exec="launch <code>"`; their names come from their
//! uninstall entries (`Blizzard Uninstaller.exe --uid=fenris ...`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::model::{Game, Launch, Source};

pub fn scan() -> Result<Vec<Game>, String> {
    let data = std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    let Ok(bytes) = std::fs::read(data.join(r"Battle.net\Agent\product.db")) else {
        return Ok(Vec::new()); // Battle.net not installed
    };
    let installs = parse_product_db(&bytes);
    let app = installs
        .iter()
        .find(|i| i.uid == "battle.net")
        .map(|i| Path::new(&i.path).join("Battle.net.exe"))
        .filter(|p| p.is_file());

    let names: HashMap<String, String> = super::uninstall_entries()
        .into_iter()
        .filter(|u| u.command.contains("Blizzard Uninstaller"))
        .filter_map(|u| Some((super::command_arg(&u.command, "--uid")?, u.name)))
        .collect();

    Ok(installs
        .into_iter()
        .filter(|i| !matches!(i.uid.as_str(), "agent" | "battle.net" | "bna") && !i.code.is_empty())
        .filter(|i| i.installed != Some(false) && Path::new(&i.path).is_dir())
        .map(|i| {
            let title = names
                .get(&i.uid)
                .filter(|n| !n.is_empty())
                .cloned()
                .or_else(|| Path::new(&i.path).file_name().map(|n| n.to_string_lossy().to_string()))
                .unwrap_or_else(|| i.code.clone());
            let launch = match &app {
                Some(exe) => Launch::Program {
                    path: exe.to_string_lossy().to_string(),
                    args: format!("--exec=\"launch {}\"", i.code),
                    cwd: String::new(),
                },
                None => Launch::Uri { uri: format!("battlenet://{}", i.code) },
            };
            Game {
                id: format!("battlenet:{}", i.uid),
                source: Source::Battlenet,
                title,
                platform: "PC".into(),
                install_dir: Some(i.path),
                launch,
                installed: true,
                ..Default::default()
            }
        })
        .collect())
}

#[derive(Debug, PartialEq)]
struct Install {
    uid: String,
    code: String,
    /// With backslashes; the file stores forward slashes.
    path: String,
    /// `None` when the file doesn't say.
    installed: Option<bool>,
}

/// The installs in product.db: each is field 1 of the file, holding the uid
/// (1), product code (2), settings (3, whose field 1 is the folder) and the
/// cached state (4 -> 1 -> 1 is "installed").
fn parse_product_db(bytes: &[u8]) -> Vec<Install> {
    fields(bytes)
        .into_iter()
        .filter_map(|(n, f)| (n == 1).then_some(f).and_then(Field::bytes))
        .map(|install| {
            let parts = fields(install);
            let text = |want: u32| {
                parts.iter().find_map(|(n, f)| (*n == want).then(|| f.text()).flatten()).unwrap_or_default()
            };
            fn sub(b: &[u8], want: u32) -> Option<Field<'_>> {
                fields(b).into_iter().find(|(n, _)| *n == want).map(|(_, f)| f)
            }
            let settings = parts.iter().find(|(n, _)| *n == 3).and_then(|(_, f)| f.bytes());
            let path = settings.and_then(|s| sub(s, 1)).and_then(|f| f.text()).unwrap_or_default();
            let installed = parts
                .iter()
                .find(|(n, _)| *n == 4)
                .and_then(|(_, f)| f.bytes())
                .and_then(|state| sub(state, 1)?.bytes())
                .and_then(|base| sub(base, 1))
                .and_then(|f| match f {
                    Field::Varint(v) => Some(v != 0),
                    Field::Bytes(_) => None,
                });
            Install { uid: text(1), code: text(2), path: path.replace('/', "\\"), installed }
        })
        .filter(|i| !i.uid.is_empty())
        .collect()
}

#[derive(Clone, Copy)]
enum Field<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
}

impl<'a> Field<'a> {
    fn bytes(self) -> Option<&'a [u8]> {
        match self {
            Field::Bytes(b) => Some(b),
            Field::Varint(_) => None,
        }
    }
    fn text(self) -> Option<String> {
        self.bytes().and_then(|b| std::str::from_utf8(b).ok()).map(str::to_string)
    }
}

/// The top-level fields of a protobuf message, stopping at anything malformed.
fn fields(mut b: &[u8]) -> Vec<(u32, Field<'_>)> {
    fn varint(b: &mut &[u8]) -> Option<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let (&byte, rest) = b.split_first()?;
            *b = rest;
            value |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Some(value);
            }
        }
        None
    }
    let mut out = Vec::new();
    while !b.is_empty() {
        let Some(key) = varint(&mut b) else { break };
        let field = (key >> 3) as u32;
        match key & 7 {
            0 => match varint(&mut b) {
                Some(v) => out.push((field, Field::Varint(v))),
                None => break,
            },
            2 => {
                let Some(len) = varint(&mut b).and_then(|n| usize::try_from(n).ok()).filter(|n| *n <= b.len()) else { break };
                let (value, rest) = b.split_at(len);
                out.push((field, Field::Bytes(value)));
                b = rest;
            }
            1 if b.len() >= 8 => b = &b[8..],
            5 if b.len() >= 4 => b = &b[4..],
            _ => break,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(parts: &[(u32, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        for (n, value) in parts {
            out.push(((n << 3) | 2) as u8);
            out.push(value.len() as u8);
            out.extend_from_slice(value);
        }
        out
    }

    #[test]
    fn reads_installs_from_product_db() {
        let state: &[u8] = &[0x08, 0x01]; // base state { installed: 1 }
        let fenris = msg(&[
            (1, b"fenris"),
            (2, b"Fen"),
            (3, &msg(&[(1, b"D:/Games/Diablo IV"), (2, b"us")])),
            (4, &msg(&[(1, &state)])),
        ]);
        let mut file = msg(&[(1, &msg(&[(1, b"agent"), (2, b"agent")]))]);
        file.extend(msg(&[(1, &fenris)]));
        // A fixed64 field among them is skipped, not fatal.
        file.extend([0x11, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(
            parse_product_db(&file),
            vec![
                Install { uid: "agent".into(), code: "agent".into(), path: String::new(), installed: None },
                Install { uid: "fenris".into(), code: "Fen".into(), path: r"D:\Games\Diablo IV".into(), installed: Some(true) },
            ]
        );
    }

    #[test]
    fn reads_the_real_file_when_there_is_one() {
        let Ok(bytes) = std::fs::read(r"C:\ProgramData\Battle.net\Agent\product.db") else { return };
        let installs = parse_product_db(&bytes);
        assert!(installs.iter().any(|i| i.uid == "battle.net" && i.path.ends_with("Battle.net")), "{installs:?}");
    }
}
