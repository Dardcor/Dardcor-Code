//! Shared JSON-with-comments reader and loss-averse profile updates.
use serde_json::Value;
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

// Keep string contents (including URLs and escaped quotes) and source line numbers intact.
pub fn parse(raw: &str) -> io::Result<Value> {
    let mut buf = raw.trim_start_matches('\u{feff}').as_bytes().to_vec();
    let mut i = 0;
    let mut comma: Option<usize> = None;
    while i < buf.len() {
        match buf[i] {
            b'"' => {
                comma = None;
                i += 1;
                while i < buf.len() && buf[i] != b'"' {
                    if buf[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'/' if buf.get(i + 1) == Some(&b'/') => {
                while i < buf.len() && !matches!(buf[i], b'\r' | b'\n') {
                    buf[i] = b' ';
                    i += 1;
                }
            }
            b'/' if buf.get(i + 1) == Some(&b'*') => {
                let start = i;
                i += 2;
                while i + 1 < buf.len() && !buf[i..].starts_with(b"*/") {
                    i += 1;
                }
                if i + 1 >= buf.len() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Unclosed comment",
                    ));
                }
                i += 1;
                for b in &mut buf[start..=i] {
                    if *b != b'\n' {
                        *b = b' ';
                    }
                }
            }
            b',' => comma = Some(i),
            b'}' | b']' => {
                if let Some(j) = comma.take() {
                    if !matches!(
                        buf[..j]
                            .iter()
                            .rev()
                            .find(|b| !b.is_ascii_whitespace())
                            .copied(),
                        Some(b'[' | b'{')
                    ) {
                        buf[j] = b' ';
                    }
                }
            }
            b if b.is_ascii_whitespace() => {}
            _ => comma = None,
        }
        i += 1;
    }
    Ok(serde_json::from_slice(&buf)?)
}

// Never truncate an unreadable profile. Keep the first original, including comments,
// and replace the live file only after the merged document has been flushed.
pub fn update(
    path: &Path,
    defaults: Value,
    merge: impl FnOnce(&mut Value) -> io::Result<()>,
) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Missing profile directory"))?;
    fs::create_dir_all(parent)?;
    let original = match fs::read_to_string(path) {
        Ok(raw) => Some(raw),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let mut value = match &original {
        Some(raw) => parse(raw)?,
        None => defaults,
    };
    merge(&mut value)?;
    let mut next = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer_pretty(&mut next, &value)?;
    next.as_file().sync_all()?;
    if let Some(raw) = original {
        let backup = path.with_extension("json.pre-rust.bak");
        if !backup.try_exists()? {
            let mut copy = tempfile::NamedTempFile::new_in(parent)?;
            copy.write_all(raw.as_bytes())?;
            copy.as_file().sync_all()?;
            copy.persist_noclobber(backup).map_err(|e| e.error)?;
        }
        if fs::read_to_string(path)? != raw {
            return Err(io::Error::other("Profile changed on disk"));
        }
        next.persist(path).map_err(|e| e.error)?;
    } else {
        next.persist_noclobber(path).map_err(|e| e.error)?;
    }
    Ok(())
}

// v1.0.0 environment/node/userDataPath.ts. Legacy profiles are read only.
// Rust preferences live separately, so removing a Rust override restores the original.
pub fn legacy_user_dir() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    let var = |key: &str| {
        std::env::var_os(key)
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
    };
    if let Some(root) = var("VSCODE_PORTABLE") {
        return Some(root.join("user-data").join("User"));
    }
    let home = || var("USERPROFILE").or_else(|| var("HOME"));
    let base = var("VSCODE_APPDATA").or_else(|| {
        if cfg!(windows) {
            var("APPDATA").or_else(|| home().map(|p| p.join("AppData/Roaming")))
        } else if cfg!(target_os = "macos") {
            home().map(|p| p.join("Library/Application Support"))
        } else {
            var("XDG_CONFIG_HOME").or_else(|| home().map(|p| p.join(".config")))
        }
    })?;
    Some(base.join("Dardcor Code").join("User"))
}

pub fn merged_settings(local: &Path) -> Value {
    let mut result = serde_json::json!({});
    let paths = [
        legacy_user_dir().map(|p| p.join("settings.json")),
        Some(local.to_owned()),
    ];
    for path in paths.into_iter().flatten() {
        if let Ok(raw) = fs::read_to_string(path) {
            if let Ok(Value::Object(map)) = parse(&raw) {
                if let Value::Object(current) = &mut result {
                    current.extend(map);
                }
            }
        }
    }
    result
}

// v1.0.0 stores modes as strings. Older native builds wrote booleans.
pub fn mode(value: &Value) -> Option<bool> {
    value.as_bool().or_else(|| match value.as_str()? {
        "on" | "afterDelay" | "all" | "bounded" | "wordWrapColumn" => Some(true),
        "off" | "none" => Some(false),
        _ => None,
    })
}
