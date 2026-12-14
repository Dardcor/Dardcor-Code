/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

const HOST_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const VSCODE_API_VERSION: &str = "1.132.0";
const MAX_MANIFEST_BYTES: usize = 2 * 1024 * 1024;
const MAX_ENTRY_BYTES: u64 = 64 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionManifest {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub publisher: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub engines: BTreeMap<String, String>,
    #[serde(default)]
    pub main: Option<String>,
    #[serde(default)]
    pub browser: Option<String>,
    #[serde(default)]
    pub activation_events: Vec<String>,
    #[serde(default)]
    pub extension_dependencies: Vec<String>,
    #[serde(default)]
    pub contributes: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ExtensionCommand {
    pub id: String,
    pub title: String,
    pub category: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ExtensionLanguage {
    pub id: String,
    pub extensions: Vec<String>,
    pub filenames: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionTheme {
    pub id: String,
    pub label: String,
    pub ui_theme: Option<String>,
    pub path: Option<String>,
}

#[derive(Clone, Debug)]
pub struct InstalledExtension {
    pub id: String,
    pub version: String,
    pub display_name: String,
    pub path: PathBuf,
    pub manifest: ExtensionManifest,
}

impl InstalledExtension {
    pub fn icon_path(&self) -> Option<PathBuf> {
        let rel = self.manifest.icon.as_deref()?.trim();
        if rel.is_empty() {
            return None;
        }
        let cleaned = rel.trim_start_matches("./").trim_start_matches(".\\");
        let candidate = self.path.join(cleaned);
        let root_canon = fs::canonicalize(&self.path).ok()?;
        let icon_canon = fs::canonicalize(&candidate).ok()?;
        if icon_canon.starts_with(&root_canon) && icon_canon.is_file() {
            Some(icon_canon)
        } else {
            None
        }
    }
}

impl ExtensionManifest {
    pub fn id(&self) -> String {
        extension_id(&self.publisher, &self.name)
    }

    pub fn commands(&self) -> Vec<ExtensionCommand> {
        array_items(&self.contributes, "commands")
            .into_iter()
            .filter_map(|item| {
                let id = item.get("command")?.as_str()?.trim();
                if id.is_empty() {
                    return None;
                }
                Some(ExtensionCommand {
                    id: id.to_string(),
                    title: item
                        .get("title")
                        .and_then(Value::as_str)
                        .unwrap_or(id)
                        .to_string(),
                    category: item
                        .get("category")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                })
            })
            .collect()
    }

    pub fn languages(&self) -> Vec<ExtensionLanguage> {
        array_items(&self.contributes, "languages")
            .into_iter()
            .filter_map(|item| {
                let id = item.get("id")?.as_str()?.trim();
                if id.is_empty() {
                    return None;
                }
                Some(ExtensionLanguage {
                    id: id.to_string(),
                    extensions: string_array(&item, "extensions"),
                    filenames: string_array(&item, "filenames"),
                })
            })
            .collect()
    }

    pub fn themes(&self) -> Vec<ExtensionTheme> {
        array_items(&self.contributes, "themes")
            .into_iter()
            .filter_map(|item| {
                let id = item.get("id")?.as_str()?.trim();
                if id.is_empty() {
                    return None;
                }
                Some(ExtensionTheme {
                    id: id.to_string(),
                    label: item
                        .get("label")
                        .and_then(Value::as_str)
                        .unwrap_or(id)
                        .to_string(),
                    ui_theme: item
                        .get("uiTheme")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    path: item.get("path").and_then(Value::as_str).map(str::to_string),
                })
            })
            .collect()
    }

    pub fn contribution_array(&self, key: &str) -> Vec<Value> {
        array_items(&self.contributes, key)
    }

    pub fn runs_code(&self) -> bool {
        self.main.is_some() || self.browser.is_some()
    }

    pub fn is_compatible_with(&self, host_version: &str) -> bool {
        let dardcor_ok = self
            .engines
            .get("dardcor")
            .is_none_or(|range| range_satisfies(range, host_version));
        let vscode_ok = self
            .engines
            .get("vscode")
            .is_none_or(|range| range_satisfies(range, VSCODE_API_VERSION));
        dardcor_ok && vscode_ok
    }
}

fn array_items(value: &Value, key: &str) -> Vec<Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn string_array(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

pub fn extension_id(publisher: &str, name: &str) -> String {
    format!("{}.{}", publisher.trim(), name.trim())
}

pub fn parse_manifest(json: &str) -> Result<ExtensionManifest, String> {
    if json.len() > MAX_MANIFEST_BYTES {
        return Err("Extension manifest exceeds 2 MiB".into());
    }
    let manifest: ExtensionManifest =
        serde_json::from_str(json).map_err(|e| format!("Invalid extension manifest: {e}"))?;
    validate_manifest(&manifest)?;
    Ok(manifest)
}

pub fn validate_manifest(manifest: &ExtensionManifest) -> Result<(), String> {
    if manifest.name.trim().is_empty() {
        return Err("Extension manifest is missing the name field".into());
    }
    if manifest.publisher.trim().is_empty() {
        return Err("Extension manifest is missing the publisher field".into());
    }
    if manifest.version.trim().is_empty() {
        return Err("Extension manifest is missing the version field".into());
    }
    if !manifest.is_compatible_with(HOST_VERSION) {
        let (engine, required, actual) = match manifest.engines.get("dardcor") {
            Some(range) if !range_satisfies(range, HOST_VERSION) => {
                ("Dardcor Code", range.as_str(), HOST_VERSION)
            }
            _ => (
                "VS Code API",
                manifest
                    .engines
                    .get("vscode")
                    .map(String::as_str)
                    .unwrap_or("*"),
                VSCODE_API_VERSION,
            ),
        };
        return Err(format!(
            "Extension requires {engine} {required} but this host provides {actual}"
        ));
    }
    let mut seen = std::collections::HashSet::new();
    for command in manifest.commands() {
        if !seen.insert(command.id.clone()) {
            return Err(format!("Duplicate extension command {}", command.id));
        }
    }
    Ok(())
}

pub fn scan_extensions(root: &Path) -> Vec<InstalledExtension> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let manifest_path = if path.join("package.json").is_file() {
            path.join("package.json")
        } else if path.join("extension/package.json").is_file() {
            path.join("extension/package.json")
        } else {
            continue;
        };
        let Ok(raw) = fs::read_to_string(manifest_path) else {
            continue;
        };
        let Ok(manifest) = parse_manifest(&raw) else {
            continue;
        };
        found.push(InstalledExtension {
            id: manifest.id(),
            version: manifest.version.clone(),
            display_name: manifest
                .display_name
                .clone()
                .unwrap_or_else(|| manifest.name.clone()),
            path,
            manifest,
        });
    }
    found.sort_by_key(|a| a.id.to_lowercase());
    found
}

pub fn install_from_vsix(
    vsix: &Path,
    extensions_root: &Path,
) -> Result<InstalledExtension, String> {
    let bytes = fs::read(vsix).map_err(|e| format!("Cannot read {}: {e}", vsix.display()))?;
    install_from_bytes(&bytes, extensions_root)
}

pub fn install_from_bytes(
    bytes: &[u8],
    extensions_root: &Path,
) -> Result<InstalledExtension, String> {
    install_checked(bytes, extensions_root, None)
}

pub fn install_checked(
    bytes: &[u8],
    extensions_root: &Path,
    expected: Option<(&str, &str)>,
) -> Result<InstalledExtension, String> {
    let archive = ZipArchive::parse(bytes)?;
    let manifest_entry = archive
        .find("extension/package.json")
        .or_else(|| archive.find("package.json"))
        .ok_or("VSIX does not contain extension/package.json")?;
    let manifest_raw = archive.read_entry(manifest_entry)?;
    let manifest = parse_manifest(
        std::str::from_utf8(&manifest_raw).map_err(|_| "Manifest is not valid UTF-8")?,
    )?;
    let id = manifest.id();
    if let Some((publisher_name, version)) = expected {
        if !id.eq_ignore_ascii_case(publisher_name) || manifest.version != version {
            return Err("Downloaded VSIX does not match the selected extension or version".into());
        }
    }
    let folder = format!(
        "{}-{}",
        sanitize_segment(&id),
        sanitize_segment(&manifest.version)
    );

    fs::create_dir_all(extensions_root)
        .map_err(|e| format!("Cannot create extensions directory: {e}"))?;
    let root = fs::canonicalize(extensions_root)
        .map_err(|e| format!("Cannot resolve extensions directory: {e}"))?;
    let target = root.join(&folder);
    let staging = root.join(format!(
        ".staging-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(|e| format!("Cannot create staging directory: {e}"))?;

    let result = extract_entries(&archive, &staging);
    if let Err(err) = result {
        let _ = fs::remove_dir_all(&staging);
        return Err(err);
    }

    if target.exists() {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!("Extension {id} is already installed"));
    }
    fs::rename(&staging, &target).map_err(|e| {
        let _ = fs::remove_dir_all(&staging);
        format!("Cannot finalize extension installation: {e}")
    })?;

    Ok(InstalledExtension {
        id,
        version: manifest.version.clone(),
        display_name: manifest
            .display_name
            .clone()
            .unwrap_or_else(|| manifest.name.clone()),
        path: target,
        manifest,
    })
}

fn extract_entries(archive: &ZipArchive, staging: &Path) -> Result<(), String> {
    let mut total = 0u64;
    for entry in &archive.entries {
        let name = entry.name.replace('\\', "/");
        let relative = match name.strip_prefix("extension/") {
            Some(rest) if !rest.is_empty() => rest,
            _ => continue,
        };
        if relative.ends_with('/') {
            continue;
        }
        if relative == ".DS_Store" || relative.starts_with("__MACOSX/") {
            continue;
        }
        let safe = safe_relative(relative)
            .ok_or_else(|| format!("VSIX contains an unsafe path: {}", entry.name))?;
        total = total.saturating_add(entry.uncompressed_size);
        if total > MAX_TOTAL_BYTES {
            return Err("VSIX expands beyond the 256 MiB limit".into());
        }
        if entry.uncompressed_size > MAX_ENTRY_BYTES {
            return Err(format!("VSIX entry {} exceeds 64 MiB", entry.name));
        }
        let data = archive.read_entry(entry)?;
        let destination = staging.join(safe);
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Cannot create {}: {e}", parent.display()))?;
        }
        fs::write(&destination, data)
            .map_err(|e| format!("Cannot write {}: {e}", destination.display()))?;
    }
    if !staging.join("package.json").is_file() {
        return Err("VSIX does not contain extension/package.json".into());
    }
    Ok(())
}

pub fn uninstall_extension(extensions_root: &Path, id: &str) -> Result<usize, String> {
    let root = fs::canonicalize(extensions_root)
        .map_err(|e| format!("Cannot resolve extensions directory: {e}"))?;
    let mut removed = 0usize;
    for extension in scan_extensions(&root) {
        if !extension.id.eq_ignore_ascii_case(id) {
            continue;
        }
        let canonical = fs::canonicalize(&extension.path)
            .map_err(|e| format!("Cannot resolve {}: {e}", extension.path.display()))?;
        if canonical.parent() != Some(root.as_path()) {
            return Err(format!(
                "Refusing to remove extension outside {}",
                root.display()
            ));
        }
        fs::remove_dir_all(&canonical)
            .map_err(|e| format!("Cannot remove {}: {e}", canonical.display()))?;
        removed += 1;
    }
    if removed == 0 {
        return Err(format!("Extension {id} is not installed"));
    }
    Ok(removed)
}

pub fn activation_matches(manifest: &ExtensionManifest, event: &str) -> bool {
    manifest.activation_events.iter().any(|candidate| {
        if candidate == "*" || candidate == event {
            return true;
        }
        match (candidate.split_once(':'), event.split_once(':')) {
            (Some(("workspaceContains", pattern)), Some(("workspaceContains", path))) => {
                glob_match(pattern, path)
            }
            (Some(("onLanguage", languages)), Some(("onLanguage", language))) => languages
                .split(',')
                .any(|item| item.trim().eq_ignore_ascii_case(language)),
            _ => false,
        }
    })
}

pub fn range_satisfies(range: &str, version: &str) -> bool {
    let Some(version) = parse_version(version) else {
        return false;
    };
    range.split("||").any(|alternative| {
        let alternative = alternative.trim();
        if alternative.is_empty() || alternative == "*" {
            return true;
        }
        if let Some((low, high)) = alternative.split_once(" - ") {
            return parse_version(low.trim()).is_some_and(|low| version >= low)
                && parse_version(high.trim()).is_some_and(|high| version <= high);
        }
        alternative
            .split_whitespace()
            .filter(|part| !part.is_empty())
            .all(|part| comparator_satisfies(part, version))
    })
}

fn comparator_satisfies(comparator: &str, version: (u64, u64, u64)) -> bool {
    let (operator, raw) = if let Some(rest) = comparator.strip_prefix(">=") {
        (">=", rest)
    } else if let Some(rest) = comparator.strip_prefix("<=") {
        ("<=", rest)
    } else if let Some(rest) = comparator.strip_prefix('>') {
        (">", rest)
    } else if let Some(rest) = comparator.strip_prefix('<') {
        ("<", rest)
    } else if let Some(rest) = comparator.strip_prefix('=') {
        ("=", rest)
    } else if let Some(rest) = comparator.strip_prefix('^') {
        ("^", rest)
    } else if let Some(rest) = comparator.strip_prefix('~') {
        ("~", rest)
    } else {
        ("=", comparator)
    };
    let Some(target) = parse_version(raw.trim()) else {
        return false;
    };
    match operator {
        ">=" => version >= target,
        "<=" => version <= target,
        ">" => version > target,
        "<" => version < target,
        "^" => {
            version >= target
                && if target.0 > 0 {
                    version.0 == target.0
                } else if target.1 > 0 {
                    version.0 == 0 && version.1 == target.1
                } else {
                    version.0 == 0 && version.1 == 0 && version.2 == target.2
                }
        }
        "~" => {
            version >= target
                && version.0 == target.0
                && (target.1 == u64::MAX || version.1 == target.1)
        }
        _ => version == target,
    }
}

fn parse_version(raw: &str) -> Option<(u64, u64, u64)> {
    let raw = raw.trim().trim_start_matches('v');
    let core = raw.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn glob_match(pattern: &str, text: &str) -> bool {
    let p = pattern.replace('\\', "/");
    let t = text.replace('\\', "/");
    let p: Vec<char> = p.chars().collect();
    let t: Vec<char> = t.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut matched) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            let double = pi + 1 < p.len() && p[pi + 1] == '*';
            if double {
                star = Some((pi + 2, true));
            } else {
                star = Some((pi + 1, false));
            }
            matched = ti;
            pi = star.map_or(pi + 1, |s| s.0);
        } else if let Some((next, double)) = star {
            if !double && t[matched] == '/' {
                return false;
            }
            matched += 1;
            ti = matched;
            pi = next;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn safe_relative(path: &str) -> Option<PathBuf> {
    let path = path.replace('\\', "/");
    if path.starts_with('/') || path.contains('\0') {
        return None;
    }
    let mut out = PathBuf::new();
    for segment in path.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." || segment.contains(':') {
            return None;
        }
        out.push(segment);
    }
    if out.as_os_str().is_empty() {
        return None;
    }
    if out.components().any(|c| !matches!(c, Component::Normal(_))) {
        return None;
    }
    Some(out)
}

fn sanitize_segment(value: &str) -> String {
    let clean: String = value
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .take(96)
        .collect();
    if clean.trim_matches('.').is_empty() {
        "extension".into()
    } else {
        clean
    }
}

struct ZipEntry {
    name: String,
    flags: u16,
    method: u16,
    crc32: u32,
    compressed_size: u64,
    uncompressed_size: u64,
    local_offset: u64,
}

struct ZipArchive<'a> {
    bytes: &'a [u8],
    entries: Vec<ZipEntry>,
}

impl<'a> ZipArchive<'a> {
    fn parse(bytes: &'a [u8]) -> Result<Self, String> {
        let eocd = find_eocd(bytes).ok_or("VSIX is not a valid ZIP archive")?;
        let entries_total = u16_at(bytes, eocd + 10)?;
        if entries_total == u16::MAX {
            return Err("ZIP64 VSIX archives are not supported".into());
        }
        let entries_total = entries_total as usize;
        let cd_size = u32_at(bytes, eocd + 12)? as usize;
        let cd_offset = u32_at(bytes, eocd + 16)? as usize;
        let cd = bytes
            .get(cd_offset..cd_offset.saturating_add(cd_size))
            .ok_or("Invalid ZIP central directory")?;
        let mut entries = Vec::with_capacity(entries_total);
        let mut cursor = 0usize;
        for _ in 0..entries_total {
            if cd.get(cursor..cursor + 4) != Some(b"PK\x01\x02") {
                return Err("Invalid ZIP central directory entry".into());
            }
            let flags = u16_at(cd, cursor + 8)?;
            let method = u16_at(cd, cursor + 10)?;
            let crc32 = u32_at(cd, cursor + 16)?;
            let compressed_size = u32_at(cd, cursor + 20)? as u64;
            let uncompressed_size = u32_at(cd, cursor + 24)? as u64;
            let name_len = u16_at(cd, cursor + 28)? as usize;
            let extra_len = u16_at(cd, cursor + 30)? as usize;
            let comment_len = u16_at(cd, cursor + 32)? as usize;
            let local_offset = u32_at(cd, cursor + 42)? as u64;
            if compressed_size == u32::MAX as u64
                || uncompressed_size == u32::MAX as u64
                || local_offset == u32::MAX as u64
            {
                return Err("ZIP64 entries are not supported".into());
            }
            let name_start = cursor + 46;
            let name = cd
                .get(name_start..name_start + name_len)
                .ok_or("Invalid ZIP entry name")?;
            let name = String::from_utf8_lossy(name).into_owned();
            entries.push(ZipEntry {
                name,
                flags,
                method,
                crc32,
                compressed_size,
                uncompressed_size,
                local_offset,
            });
            cursor = name_start
                .checked_add(name_len)
                .and_then(|v| v.checked_add(extra_len))
                .and_then(|v| v.checked_add(comment_len))
                .ok_or("Invalid ZIP central directory length")?;
        }
        Ok(Self { bytes, entries })
    }

    fn find(&self, name: &str) -> Option<&ZipEntry> {
        self.entries
            .iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(name))
    }

    fn read_entry(&self, entry: &ZipEntry) -> Result<Vec<u8>, String> {
        if entry.flags & 1 != 0 {
            return Err(format!(
                "Encrypted ZIP entry {} is not supported",
                entry.name
            ));
        }
        let local = entry.local_offset as usize;
        if self.bytes.get(local..local + 4) != Some(b"PK\x03\x04") {
            return Err(format!("Invalid local header for {}", entry.name));
        }
        let name_len = u16_at(self.bytes, local + 26)? as usize;
        let extra_len = u16_at(self.bytes, local + 28)? as usize;
        let start = local
            .checked_add(30)
            .and_then(|v| v.checked_add(name_len))
            .and_then(|v| v.checked_add(extra_len))
            .ok_or("Invalid ZIP entry offset")?;
        let end = start
            .checked_add(entry.compressed_size as usize)
            .ok_or("Invalid ZIP entry size")?;
        let compressed = self
            .bytes
            .get(start..end)
            .ok_or_else(|| format!("ZIP entry {} is truncated", entry.name))?;
        let data = match entry.method {
            0 => compressed.to_vec(),
            8 => {
                let mut decoder = flate2::read::DeflateDecoder::new(compressed);
                let mut out = Vec::with_capacity(entry.uncompressed_size as usize);
                decoder
                    .by_ref()
                    .take(MAX_ENTRY_BYTES)
                    .read_to_end(&mut out)
                    .map_err(|e| format!("Cannot inflate {}: {e}", entry.name))?;
                out
            }
            method => return Err(format!("Unsupported ZIP compression method {method}")),
        };
        if data.len() as u64 != entry.uncompressed_size {
            return Err(format!("ZIP entry {} has an invalid size", entry.name));
        }
        if crc32fast::hash(&data) != entry.crc32 {
            return Err(format!("ZIP entry {} failed CRC verification", entry.name));
        }
        Ok(data)
    }
}

fn find_eocd(bytes: &[u8]) -> Option<usize> {
    let start = bytes.len().saturating_sub(65_557);
    let window = &bytes[start..];
    window
        .windows(4)
        .rposition(|window| window == b"PK\x05\x06")
        .map(|offset| start + offset)
}

fn u16_at(bytes: &[u8], offset: usize) -> Result<u16, String> {
    bytes
        .get(offset..offset + 2)
        .and_then(|slice| slice.try_into().ok())
        .map(u16::from_le_bytes)
        .ok_or_else(|| "Unexpected end of ZIP archive".into())
}

fn u32_at(bytes: &[u8], offset: usize) -> Result<u32, String> {
    bytes
        .get(offset..offset + 4)
        .and_then(|slice| slice.try_into().ok())
        .map(u32::from_le_bytes)
        .ok_or_else(|| "Unexpected end of ZIP archive".into())
}

#[cfg(test)]
pub(crate) fn build_zip(entries: &[(&str, &[u8])], deflate: bool) -> Vec<u8> {
    use std::io::Write;
    #[derive(Clone)]
    struct Built {
        name: String,
        crc: u32,
        compressed: Vec<u8>,
        uncompressed: Vec<u8>,
        offset: u32,
        method: u16,
    }
    let mut built: Vec<Built> = Vec::new();
    let mut body = Vec::new();
    for (name, data) in entries {
        let compressed = if deflate {
            let mut encoder =
                flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            encoder.write_all(data).unwrap();
            encoder.finish().unwrap()
        } else {
            data.to_vec()
        };
        let offset = body.len() as u32;
        let method: u16 = if deflate { 8 } else { 0 };
        body.extend_from_slice(b"PK\x03\x04");
        body.extend_from_slice(&20u16.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&method.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&crc32fast::hash(data).to_le_bytes());
        body.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        body.extend_from_slice(&(data.len() as u32).to_le_bytes());
        body.extend_from_slice(&(name.len() as u16).to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(name.as_bytes());
        body.extend_from_slice(&compressed);
        built.push(Built {
            name: name.to_string(),
            crc: crc32fast::hash(data),
            compressed,
            uncompressed: data.to_vec(),
            offset,
            method,
        });
    }
    let cd_offset = body.len() as u32;
    for entry in &built {
        body.extend_from_slice(b"PK\x01\x02");
        body.extend_from_slice(&20u16.to_le_bytes());
        body.extend_from_slice(&20u16.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&entry.method.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&entry.crc.to_le_bytes());
        body.extend_from_slice(&(entry.compressed.len() as u32).to_le_bytes());
        body.extend_from_slice(&(entry.uncompressed.len() as u32).to_le_bytes());
        body.extend_from_slice(&(entry.name.len() as u16).to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        body.extend_from_slice(&entry.offset.to_le_bytes());
        body.extend_from_slice(entry.name.as_bytes());
    }
    let cd_size = body.len() as u32 - cd_offset;
    body.extend_from_slice(b"PK\x05\x06");
    body.extend_from_slice(&0u16.to_le_bytes());
    body.extend_from_slice(&0u16.to_le_bytes());
    body.extend_from_slice(&(built.len() as u16).to_le_bytes());
    body.extend_from_slice(&(built.len() as u16).to_le_bytes());
    body.extend_from_slice(&cd_size.to_le_bytes());
    body.extend_from_slice(&cd_offset.to_le_bytes());
    body.extend_from_slice(&0u16.to_le_bytes());
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    const MANIFEST: &str = r#"{
        "name": "demo",
        "publisher": "acme",
        "version": "1.2.3",
        "displayName": "Demo Extension",
        "engines": { "vscode": "^1.70.0" },
        "activationEvents": ["onLanguage:rust", "onCommand:demo.run", "workspaceContains:**/*.toml"],
        "contributes": {
            "commands": [{ "command": "demo.run", "title": "Run Demo", "category": "Demo" }],
            "languages": [{ "id": "demo-lang", "extensions": [".demo"], "filenames": ["DemoFile"] }],
            "themes": [{ "id": "demo-theme", "label": "Demo Theme", "uiTheme": "vs-dark", "path": "./theme.json" }]
        }
    }"#;

    #[test]
    fn parses_manifest_contributions_and_ids() {
        let manifest = parse_manifest(MANIFEST).unwrap();
        assert_eq!(manifest.id(), "acme.demo");
        assert_eq!(manifest.display_name.as_deref(), Some("Demo Extension"));
        assert_eq!(
            manifest.commands(),
            vec![ExtensionCommand {
                id: "demo.run".into(),
                title: "Run Demo".into(),
                category: Some("Demo".into()),
            }]
        );
        assert_eq!(manifest.languages()[0].id, "demo-lang");
        assert_eq!(manifest.languages()[0].filenames, vec!["DemoFile"]);
        assert_eq!(manifest.themes()[0].ui_theme.as_deref(), Some("vs-dark"));
        assert!(!manifest.runs_code());
    }

    #[test]
    fn validates_engine_ranges_and_activation_events() {
        assert!(range_satisfies("^1.70.0", "1.132.0"));
        assert!(!range_satisfies("^2.0.0", "1.0.1"));
        assert!(range_satisfies(">=1.0.0 <2.0.0", "1.0.1"));
        assert!(range_satisfies("1.0.0 - 1.5.0", "1.0.1"));
        assert!(range_satisfies("~1.0.0", "1.0.1"));
        assert!(!range_satisfies("~1.1.0", "1.0.1"));
        assert!(!range_satisfies("^2.0.0", "1.0.1"));

        let manifest = parse_manifest(MANIFEST).unwrap();
        assert!(activation_matches(&manifest, "onLanguage:rust"));
        assert!(activation_matches(&manifest, "onCommand:demo.run"));
        assert!(activation_matches(
            &manifest,
            "workspaceContains:src/Cargo.toml"
        ));
        assert!(!activation_matches(&manifest, "onLanguage:python"));
        assert!(!activation_matches(
            &manifest,
            "workspaceContains:src/main.py"
        ));
    }

    #[test]
    fn installs_scans_and_uninstalls_a_vsix_atomically() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("extensions");
        let vsix = build_zip(
            &[
                ("extension/package.json", MANIFEST.as_bytes()),
                ("extension/theme.json", b"{\"colors\":{}}"),
                ("extension/src/main.js", b"exports.activate=()=>{};"),
            ],
            false,
        );
        let installed = install_from_bytes(&vsix, &root).unwrap();
        assert_eq!(installed.id, "acme.demo");
        assert!(installed.path.join("package.json").is_file());
        assert!(installed.path.join("src/main.js").is_file());

        let scanned = scan_extensions(&root);
        assert_eq!(scanned.len(), 1);
        assert_eq!(scanned[0].id, "acme.demo");
        assert_eq!(scanned[0].version, "1.2.3");

        assert!(install_from_bytes(&vsix, &root).is_err());
        assert_eq!(uninstall_extension(&root, "ACME.DEMO").unwrap(), 1);
        assert!(scan_extensions(&root).is_empty());
        assert!(uninstall_extension(&root, "acme.demo").is_err());
    }

    #[test]
    fn installs_deflated_vsix_and_rejects_zip_slip_and_incompatible_engines() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("extensions");
        let deflated = build_zip(&[("extension/package.json", MANIFEST.as_bytes())], true);
        assert_eq!(
            install_from_bytes(&deflated, &root).unwrap().id,
            "acme.demo"
        );

        let slip = build_zip(
            &[
                ("extension/package.json", MANIFEST.as_bytes()),
                ("extension/../../escaped.txt", b"nope"),
            ],
            false,
        );
        let slip_root = dir.path().join("slip");
        assert!(install_from_bytes(&slip, &slip_root).is_err());
        assert!(!dir.path().join("escaped.txt").exists());

        let incompatible = MANIFEST.replace("^1.70.0", "^99.0.0");
        let bad = build_zip(
            &[("extension/package.json", incompatible.as_bytes())],
            false,
        );
        assert!(install_from_bytes(&bad, &dir.path().join("bad")).is_err());
    }

    #[test]
    fn resolves_local_vsix_icon_and_rejects_traversal() {
        let dir = tempdir().unwrap();
        let ext_dir = dir.path().join("acme.icon");
        fs::create_dir_all(ext_dir.join("media")).unwrap();
        fs::write(ext_dir.join("media/logo.png"), b"png").unwrap();
        let outside = dir.path().join("secret.png");
        fs::write(&outside, b"secret").unwrap();

        let mut ext = InstalledExtension {
            id: "acme.icon".into(),
            version: "1.0.0".into(),
            display_name: "Icon".into(),
            path: ext_dir.clone(),
            manifest: ExtensionManifest {
                name: "icon".into(),
                publisher: "acme".into(),
                version: "1.0.0".into(),
                display_name: None,
                description: None,
                icon: Some("./media/logo.png".into()),
                categories: Vec::new(),
                engines: BTreeMap::new(),
                main: None,
                browser: None,
                activation_events: Vec::new(),
                extension_dependencies: Vec::new(),
                contributes: Value::Null,
            },
        };
        assert_eq!(
            ext.icon_path().as_deref(),
            Some(
                fs::canonicalize(ext_dir.join("media/logo.png"))
                    .unwrap()
                    .as_path()
            )
        );

        ext.manifest.icon = Some("../secret.png".into());
        assert!(ext.icon_path().is_none());
    }
}
