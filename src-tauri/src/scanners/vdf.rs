//! A minimal reader for Valve's text KeyValues format (`.vdf` / `.acf`).

#[derive(Debug, Clone)]
pub enum Vdf {
    Str(String),
    Obj(Vec<(String, Vdf)>),
}

impl Vdf {
    /// Looks up a child by key, ignoring case as Steam does.
    pub fn get(&self, key: &str) -> Option<&Vdf> {
        match self {
            Vdf::Obj(items) => items
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v),
            Vdf::Str(_) => None,
        }
    }

    pub fn str(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Vdf::Str(s) => Some(s),
            Vdf::Obj(_) => None,
        }
    }

    pub fn children(&self) -> &[(String, Vdf)] {
        match self {
            Vdf::Obj(items) => items,
            Vdf::Str(_) => &[],
        }
    }
}

/// Reads Valve's binary KeyValues, as in `appcache\stats\*.bin`. Numbers
/// come back as text, so the same `Vdf` serves both formats. `None` if the
/// data is cut short or holds a type this reader does not know.
pub fn parse_binary(data: &[u8]) -> Option<Vdf> {
    let mut at = 0;
    let items = binary_object(data, &mut at, 0)?;
    Some(Vdf::Obj(items))
}

fn binary_object(data: &[u8], at: &mut usize, depth: usize) -> Option<Vec<(String, Vdf)>> {
    if depth > 64 {
        return None;
    }
    let mut items = Vec::new();
    loop {
        let Some(&kind) = data.get(*at) else { return Some(items) }; // end of file
        *at += 1;
        if kind == 8 || kind == 11 {
            return Some(items);
        }
        let name = binary_cstr(data, at)?;
        let mut take = |n: usize| -> Option<&[u8]> {
            let bytes = data.get(*at..*at + n)?;
            *at += n;
            Some(bytes)
        };
        let value = match kind {
            0 => Vdf::Obj(binary_object(data, at, depth + 1)?),
            1 => Vdf::Str(binary_cstr(data, at)?),
            2 | 4 | 6 => Vdf::Str(i32::from_le_bytes(take(4)?.try_into().ok()?).to_string()),
            3 => Vdf::Str(f32::from_le_bytes(take(4)?.try_into().ok()?).to_string()),
            7 => Vdf::Str(u64::from_le_bytes(take(8)?.try_into().ok()?).to_string()),
            10 => Vdf::Str(i64::from_le_bytes(take(8)?.try_into().ok()?).to_string()),
            _ => return None,
        };
        items.push((name, value));
    }
}

fn binary_cstr(data: &[u8], at: &mut usize) -> Option<String> {
    let len = data.get(*at..)?.iter().position(|&b| b == 0)?;
    let s = String::from_utf8_lossy(&data[*at..*at + len]).to_string();
    *at += len + 1;
    Some(s)
}

#[derive(Debug, PartialEq)]
enum Tok {
    Open,
    Close,
    Text(String),
}

fn tokenize(src: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut chars = src.chars().peekable();
    while let Some(&c) = chars.peek() {
        match c {
            c if c.is_whitespace() => {
                chars.next();
            }
            '{' => {
                chars.next();
                out.push(Tok::Open);
            }
            '}' => {
                chars.next();
                out.push(Tok::Close);
            }
            '/' => {
                // `//` comment to end of line; a lone `/` starts a bare word.
                chars.next();
                if chars.peek() == Some(&'/') {
                    for c in chars.by_ref() {
                        if c == '\n' {
                            break;
                        }
                    }
                } else {
                    let mut s = String::from("/");
                    read_bare(&mut chars, &mut s);
                    out.push(Tok::Text(s));
                }
            }
            '"' => {
                chars.next();
                let mut s = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some(other) => s.push(other),
                            None => break,
                        },
                        _ => s.push(c),
                    }
                }
                out.push(Tok::Text(s));
            }
            _ => {
                let mut s = String::new();
                read_bare(&mut chars, &mut s);
                // Platform conditionals like [$WIN32] carry no data we need.
                if !(s.starts_with('[') && s.ends_with(']')) {
                    out.push(Tok::Text(s));
                }
            }
        }
    }
    out
}

fn read_bare(chars: &mut std::iter::Peekable<std::str::Chars>, s: &mut String) {
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() || c == '{' || c == '}' || c == '"' {
            break;
        }
        s.push(c);
        chars.next();
    }
}

fn parse_obj(toks: &mut std::vec::IntoIter<Tok>) -> Vec<(String, Vdf)> {
    let mut items = Vec::new();
    loop {
        let key = match toks.next() {
            Some(Tok::Text(k)) => k,
            Some(Tok::Close) | None => return items,
            Some(Tok::Open) => continue, // malformed: stray brace
        };
        match toks.next() {
            Some(Tok::Open) => items.push((key, Vdf::Obj(parse_obj(toks)))),
            Some(Tok::Text(v)) => items.push((key, Vdf::Str(v))),
            Some(Tok::Close) | None => return items,
        }
    }
}

/// Parses a whole file into one root object.
pub fn parse(src: &str) -> Vdf {
    let mut toks = tokenize(src).into_iter();
    Vdf::Obj(parse_obj(&mut toks))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_binary_keyvalues() {
        // "cache" { "crc" int 7, "2" { "data" int 5, "AchievementTimes" { "0" int 1000 } } }
        let mut b = vec![0u8];
        b.extend(b"cache\0");
        b.push(2);
        b.extend(b"crc\0");
        b.extend(7i32.to_le_bytes());
        b.push(0);
        b.extend(b"2\0");
        b.push(2);
        b.extend(b"data\0");
        b.extend(5i32.to_le_bytes());
        b.push(0);
        b.extend(b"AchievementTimes\0");
        b.push(2);
        b.extend(b"0\0");
        b.extend(1000i32.to_le_bytes());
        b.extend([8, 8, 8, 8]);
        let v = parse_binary(&b).unwrap();
        let cache = v.get("cache").unwrap();
        assert_eq!(cache.str("crc"), Some("7"));
        assert_eq!(cache.get("2").unwrap().str("data"), Some("5"));
        assert_eq!(cache.get("2").unwrap().get("AchievementTimes").unwrap().str("0"), Some("1000"));
        assert!(parse_binary(&[0, b'x']).is_none()); // cut short
    }

    #[test]
    fn parses_appmanifest() {
        let src = r#"
"AppState"
{
	"appid"		"440"
	"name"		"Team \"Fortress\" 2"
	"installdir"		"Team Fortress 2"
	// comment
	"UserConfig" { "language" "english" }
}"#;
        let root = parse(src);
        let app = root.get("appstate").unwrap();
        assert_eq!(app.str("appid"), Some("440"));
        assert_eq!(app.str("name"), Some("Team \"Fortress\" 2"));
        assert_eq!(app.get("UserConfig").unwrap().str("language"), Some("english"));
    }

    #[test]
    fn parses_libraryfolders_paths() {
        let src = r#""libraryfolders" { "0" { "path" "C:\\Program Files (x86)\\Steam" "apps" { "228980" "1" } } "1" { "path" "D:\\SteamLibrary" } }"#;
        let root = parse(src);
        let paths: Vec<_> = root
            .get("libraryfolders")
            .unwrap()
            .children()
            .iter()
            .filter_map(|(_, v)| v.str("path"))
            .collect();
        assert_eq!(paths, ["C:\\Program Files (x86)\\Steam", "D:\\SteamLibrary"]);
    }
}
