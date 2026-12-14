/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use std::{ops::Range, path::Path};
pub mod catalog;
pub mod install;
pub mod snippets;
pub mod wasm;
pub use catalog::{LANGUAGES, THEMES};
pub use install::{
    activation_matches, extension_id, install_from_bytes, install_from_vsix, parse_manifest,
    range_satisfies, scan_extensions, uninstall_extension, validate_manifest, ExtensionCommand,
    ExtensionLanguage, ExtensionManifest, ExtensionTheme, InstalledExtension,
};
pub use snippets::{
    expand as expand_snippet, ExpandedSnippet, Snippet, SnippetContext, SnippetRegistry, TabStop,
};

pub struct Language {
    pub id: &'static str,
    pub name: &'static str,
    pub filenames: &'static [&'static str],
    pub filename_patterns: &'static [&'static str],
    pub suffixes: &'static [&'static str],
    pub first_line: &'static str,
}
pub struct Theme {
    pub name: &'static str,
    pub label: &'static str,
    pub dark: bool,
    pub hc: bool,
    pub editor: &'static str,
    pub editor_fg: &'static str,
    pub cursor: &'static str,
    pub sidebar: &'static str,
    pub titlebar: &'static str,
    pub activitybar: &'static str,
    pub statusbar: &'static str,
    pub statusbar_fg: &'static str,
    pub statusbar_debug: &'static str,
    pub statusbar_remote: &'static str,
    pub panel: &'static str,
    pub text: &'static str,
    pub muted: &'static str,
    pub accent: &'static str,
    pub border: &'static str,
    pub selection: &'static str,
    pub list_active: &'static str,
    pub list_hover: &'static str,
    pub line_highlight: &'static str,
    pub line_number: &'static str,
    pub line_number_active: &'static str,
    pub chat_bubble: &'static str,
    pub chat_bubble_hover: &'static str,
    pub button: &'static str,
    pub button_hover: &'static str,
    pub tab_inactive: &'static str,
    pub focus_border: &'static str,
}

pub fn migrate_theme_id(id: &str) -> &str {
    match id {
        "Default Dark Modern" => "Dark Modern",
        "Default Light Modern" => "Light Modern",
        "Default Dark+" => "Dark+",
        "Default Light+" => "Light+",
        "Dardcor Code Dark" => "Dark 2026",
        "Dardcor Code Light" => "Light 2026",
        "Visual Studio Dark" => "Dark (Dardcor Classic)",
        "Visual Studio Light" => "Light (Dardcor Classic)",
        "Dark High Contrast" => "Default High Contrast",
        "Light High Contrast" => "Default High Contrast Light",
        other => other,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum FileIconTheme {
    #[default]
    Seti,
    Modern,
    Minimal,
}

impl FileIconTheme {
    pub const ALL: &'static [Self] = &[Self::Seti, Self::Modern, Self::Minimal];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Seti => "vs-seti",
            Self::Modern => "modern",
            Self::Minimal => "vs-minimal",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Seti => "Seti",
            Self::Modern => "Modern Icons",
            Self::Minimal => "Minimal",
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id {
            "modern" | "Modern" | "Modern Icons" => Self::Modern,
            "vs-minimal" | "minimal" | "Minimal" => Self::Minimal,
            _ => Self::Seti,
        }
    }
}

fn match_pattern(pattern: &str, text: &str) -> bool {
    let p = pattern.as_bytes();
    let t = text.as_bytes();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == b'?' || p[pi].eq_ignore_ascii_case(&t[ti])) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == b'*' {
            star_p = Some(pi);
            pi += 1;
            star_t = ti;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

pub fn language(path: &Path) -> Option<&'static Language> {
    let name = path.file_name()?.to_str()?;
    if let Some(found) = LANGUAGES
        .iter()
        .find(|l| l.filenames.iter().any(|n| name.eq_ignore_ascii_case(n)))
    {
        return Some(found);
    }
    if let Some(found) = LANGUAGES.iter().find(|l| {
        l.filename_patterns
            .iter()
            .any(|pat| match_pattern(pat, name))
    }) {
        return Some(found);
    }
    LANGUAGES
        .iter()
        .flat_map(|lang| lang.suffixes.iter().map(move |suffix| (*suffix, lang)))
        .filter(|(suffix, _)| {
            name.get(name.len().saturating_sub(suffix.len())..)
                .is_some_and(|end| end.eq_ignore_ascii_case(suffix))
        })
        .max_by_key(|(suffix, _)| suffix.len())
        .map(|(_, lang)| lang)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Replace(String),
    Select(Range<usize>),
    Message(String),
    Compare(String, String),
}

pub struct Command {
    pub id: &'static str,
    pub title: &'static str,
}

pub trait Extension: Sync {
    fn name(&self) -> &'static str;
    fn commands(&self) -> &'static [Command];
    fn run(&self, command: &str, text: &str, cursor_byte: usize) -> Result<Action, String>;
}

struct Json;
struct Merge;
pub static BUILTINS: &[&dyn Extension] = &[&Json, &Merge];

pub fn execute(id: &str, text: &str, cursor_byte: usize) -> Result<Action, String> {
    let plugin = BUILTINS
        .iter()
        .find(|p| p.commands().iter().any(|c| c.id == id))
        .ok_or_else(|| format!("Unknown extension command {id}"))?;
    plugin.run(id, text, cursor_byte)
}

impl Extension for Json {
    fn name(&self) -> &'static str {
        "JSON"
    }
    fn commands(&self) -> &'static [Command] {
        &[
            Command {
                id: "json.validate",
                title: "Validate JSON syntax",
            },
            Command {
                id: "json.format",
                title: "Format JSON (Pretty)",
            },
            Command {
                id: "json.minify",
                title: "Minify JSON",
            },
        ]
    }
    fn run(&self, command: &str, text: &str, _: usize) -> Result<Action, String> {
        let value: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        match command {
            "json.format" => {
                let pretty = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
                Ok(Action::Replace(pretty))
            }
            "json.minify" => {
                let compact = serde_json::to_string(&value).map_err(|e| e.to_string())?;
                Ok(Action::Replace(compact))
            }
            _ => Ok(Action::Message("Valid JSON syntax".into())),
        }
    }
}

struct Conflict {
    whole: Range<usize>,
    current: Range<usize>,
    incoming: Range<usize>,
}

fn conflicts(text: &str) -> Vec<Conflict> {
    let mut blocks = Vec::new();
    let mut open = None;
    let mut ancestor = None;
    let mut separator = None;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let end = offset + line.len();
        if line.starts_with("<<<<<<<") {
            if open.is_some() {
                break;
            }
            open = Some((offset, end));
            ancestor = None;
            separator = None;
        } else if let Some((start, body)) = open {
            if line.starts_with("|||||||") && separator.is_none() {
                ancestor.get_or_insert(offset);
            } else if line.trim_end_matches(['\r', '\n']) == "=======" && separator.is_none() {
                separator = Some((offset, end));
            } else if line.starts_with(">>>>>>>") {
                if let Some((split, incoming)) = separator {
                    blocks.push(Conflict {
                        whole: start..end,
                        current: body..ancestor.unwrap_or(split),
                        incoming: incoming..offset,
                    });
                }
                open = None;
            }
        }
        offset = end;
    }
    blocks
}

impl Extension for Merge {
    fn name(&self) -> &'static str {
        "Merge conflicts"
    }
    fn commands(&self) -> &'static [Command] {
        &[
            Command {
                id: "merge-conflict.next",
                title: "Next conflict",
            },
            Command {
                id: "merge-conflict.previous",
                title: "Previous conflict",
            },
            Command {
                id: "merge-conflict.accept.current",
                title: "Accept current",
            },
            Command {
                id: "merge-conflict.accept.incoming",
                title: "Accept incoming",
            },
            Command {
                id: "merge-conflict.accept.selection",
                title: "Accept selected side",
            },
            Command {
                id: "merge-conflict.accept.both",
                title: "Accept both",
            },
            Command {
                id: "merge-conflict.accept.all-current",
                title: "Accept all current",
            },
            Command {
                id: "merge-conflict.accept.all-incoming",
                title: "Accept all incoming",
            },
            Command {
                id: "merge-conflict.accept.all-both",
                title: "Accept all both",
            },
            Command {
                id: "merge-conflict.compare",
                title: "Compare conflict sides",
            },
        ]
    }

    fn run(&self, command: &str, text: &str, cursor: usize) -> Result<Action, String> {
        let blocks = conflicts(text);
        let first = blocks
            .first()
            .ok_or_else(|| "No complete merge conflicts in this file".to_owned())?;
        match command {
            "merge-conflict.next" => {
                let block = blocks
                    .iter()
                    .find(|b| b.whole.start > cursor)
                    .unwrap_or(first);
                return Ok(Action::Select(block.whole.start..block.whole.start));
            }
            "merge-conflict.previous" => {
                let block = blocks
                    .iter()
                    .rev()
                    .find(|b| b.whole.start < cursor && !b.whole.contains(&cursor))
                    .unwrap_or_else(|| blocks.last().unwrap());
                return Ok(Action::Select(block.whole.start..block.whole.start));
            }
            _ => (),
        }
        let current = blocks.iter().find(|b| b.whole.contains(&cursor));
        let all = command.contains(".all-");
        if !all && current.is_none() {
            return Err("Place the cursor inside a merge conflict".into());
        }
        if command == "merge-conflict.compare" {
            let block = current.unwrap();
            return Ok(Action::Compare(
                text[block.current.clone()].into(),
                text[block.incoming.clone()].into(),
            ));
        }
        let mut output = String::with_capacity(text.len());
        let mut previous = 0;
        for block in blocks.iter().filter(|b| all || b.whole.contains(&cursor)) {
            let mut side = command
                .trim_start_matches("merge-conflict.accept.")
                .trim_start_matches("all-");
            if side == "selection" {
                side = if block.current.contains(&cursor) {
                    "current"
                } else if block.incoming.contains(&cursor) {
                    "incoming"
                } else {
                    return Err("Select text on the current or incoming side".into());
                };
            }
            output.push_str(&text[previous..block.whole.start]);
            if side == "both" || side == "current" {
                output.push_str(&text[block.current.clone()]);
            }
            if side == "both" || side == "incoming" {
                output.push_str(&text[block.incoming.clone()]);
            }
            previous = block.whole.end;
        }
        output.push_str(&text[previous..]);
        Ok(Action::Replace(output))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_dardcor_theme_accent_and_light_theme_modes() {
        let dardcor = THEMES
            .iter()
            .find(|t| t.name == "Dardcor Code Default")
            .unwrap();
        assert!(dardcor.dark);
        assert_eq!(dardcor.accent, "#7C4DFF");
        assert!(THEMES.iter().any(|t| !t.dark && t.name == "Light Modern"));
    }

    #[test]
    fn themes_include_v1_tab_inactive_and_focus_border() {
        let find = |name: &str| THEMES.iter().find(|t| t.name == name).unwrap();
        let dardcor = find("Dardcor Code Default");
        assert_eq!(dardcor.tab_inactive, "#000000");
        assert_eq!(dardcor.focus_border, "#7C4DFF");
        assert_eq!(dardcor.cursor, "#7C4DFF");
        assert_eq!(dardcor.statusbar_remote, "#7C4DFF");
        assert_eq!(dardcor.statusbar_debug, "#651FFF");
        assert_eq!(dardcor.statusbar_fg, "#FFFFFF");

        let dark_modern = find("Dark Modern");
        assert_eq!(dark_modern.tab_inactive, "#2B2B2B");
        assert_eq!(dark_modern.focus_border, "#0078D4");
        assert_eq!(dark_modern.statusbar_remote, "#0078D4");

        let light_modern = find("Light Modern");
        assert_eq!(light_modern.tab_inactive, "#E5E5E5");
        assert_eq!(light_modern.focus_border, "#005FB8");
        assert_eq!(light_modern.statusbar_remote, "#005FB8");

        let dark_classic = find("Dark (Dardcor Classic)");
        assert_eq!(dark_classic.tab_inactive, "#303031");
        assert_eq!(dark_classic.focus_border, "#7C4DFF");
        assert_eq!(dark_classic.cursor, "#D4D4D4");

        let light_classic = find("Light (Dardcor Classic)");
        assert_eq!(light_classic.tab_inactive, "#E8E8E8");
        assert_eq!(light_classic.focus_border, "#7C4DFF");
        assert_eq!(light_classic.cursor, "#000000");

        let hc_dark = find("Default High Contrast");
        assert_eq!(hc_dark.focus_border, "#F38518");
        assert_eq!(hc_dark.label, "Dark High Contrast");
        assert!(hc_dark.hc);

        let hc_light = find("Default High Contrast Light");
        assert_eq!(hc_light.focus_border, "#006BBD");
        assert_eq!(hc_light.label, "Light High Contrast");
        assert!(hc_light.hc);

        assert_eq!(find("Light 2026").tab_inactive, "#EAEAEA");
        assert_eq!(find("Light 2026").statusbar_debug, "#555555");
        assert_eq!(find("Dark 2026").tab_inactive, "#202122");
        assert_eq!(find("Dark 2026").focus_border, "#6E6E6EB3");
        assert_eq!(find("Dark 2026").statusbar_debug, "#6E6E6E");
        assert_eq!(find("Dark 2026").statusbar_remote, "#4A4A4A");
        assert_eq!(find("Dark+").tab_inactive, "#303031");
        assert_eq!(find("Light+").tab_inactive, "#E8E8E8");
        assert_eq!(find("Kimbie Dark").tab_inactive, "#131510");
        assert_eq!(find("Monokai Dimmed").tab_inactive, "#404040");
        assert_eq!(find("Quiet Light").tab_inactive, "#E4E4E4");
        assert_eq!(find("Quiet Light").cursor, "#54494B");
        assert_eq!(find("Quiet Light").statusbar_remote, "#4e3c69");
        assert_eq!(find("Red").focus_border, "#ff6666aa");
        assert_eq!(find("Red").cursor, "#970000");
        assert_eq!(find("Red").statusbar_remote, "#cc3333");
        assert_eq!(find("Solarized Dark").focus_border, "#2AA19899");
        assert_eq!(find("Solarized Dark").cursor, "#D30102");
        assert_eq!(find("Solarized Light").tab_inactive, "#D3CBB7");
        assert_eq!(find("Solarized Light").statusbar_remote, "#AC9D57");
        assert_eq!(find("Tomorrow Night Blue").tab_inactive, "#001c40");
        assert_eq!(find("Tomorrow Night Blue").statusbar_remote, "#0e639c");
        assert_eq!(find("Abyss").cursor, "#ddbb88");
        assert_eq!(find("Abyss").statusbar_remote, "#0063a5");
        assert_eq!(find("Monokai").cursor, "#f8f8f0");
        assert_eq!(find("Monokai").statusbar_remote, "#AC6218");

        assert_eq!(THEMES.len(), 20);
        for t in THEMES {
            if !t.hc {
                assert_eq!(t.label, t.name);
            }
        }
    }

    #[test]
    fn migrates_legacy_theme_ids_and_resolves_file_icon_themes() {
        assert_eq!(migrate_theme_id("Default Dark Modern"), "Dark Modern");
        assert_eq!(migrate_theme_id("Default Light Modern"), "Light Modern");
        assert_eq!(migrate_theme_id("Default Dark+"), "Dark+");
        assert_eq!(migrate_theme_id("Default Light+"), "Light+");
        assert_eq!(migrate_theme_id("Dardcor Code Dark"), "Dark 2026");
        assert_eq!(migrate_theme_id("Dardcor Code Light"), "Light 2026");
        assert_eq!(
            migrate_theme_id("Visual Studio Dark"),
            "Dark (Dardcor Classic)"
        );
        assert_eq!(
            migrate_theme_id("Visual Studio Light"),
            "Light (Dardcor Classic)"
        );
        assert_eq!(
            migrate_theme_id("Dark High Contrast"),
            "Default High Contrast"
        );
        assert_eq!(
            migrate_theme_id("Light High Contrast"),
            "Default High Contrast Light"
        );
        assert_eq!(migrate_theme_id("Monokai"), "Monokai");

        assert_eq!(FileIconTheme::ALL.len(), 3);
        assert_eq!(FileIconTheme::Seti.id(), "vs-seti");
        assert_eq!(FileIconTheme::Modern.id(), "modern");
        assert_eq!(FileIconTheme::Minimal.id(), "vs-minimal");
        assert_eq!(FileIconTheme::from_id("modern"), FileIconTheme::Modern);
        assert_eq!(FileIconTheme::from_id("vs-minimal"), FileIconTheme::Minimal);
        assert_eq!(FileIconTheme::from_id("unknown"), FileIconTheme::Seti);
    }

    #[test]
    fn builtin_language_prefers_exact_name_and_longest_suffix() {
        assert_eq!(language("Dockerfile".as_ref()).unwrap().id, "dockerfile");
        assert_eq!(language("Makefile".as_ref()).unwrap().id, "makefile");
        assert_eq!(language("app.js.map".as_ref()).unwrap().id, "json");
        assert_eq!(language("foo.rs".as_ref()).unwrap().id, "rust");
    }

    #[test]
    fn resolves_complete_diff3_conflicts_leaving_incomplete_text_alone() {
        let text = "before\n<<<<<<< HEAD\nour α\n||||||| base\nold\n=======\ntheirs\n>>>>>>> main\nafter\n<<<<<<< broken\n";
        let result = execute("merge-conflict.accept.all-both", text, 0).unwrap();
        assert_eq!(
            result,
            Action::Replace("before\nour α\ntheirs\nafter\n<<<<<<< broken\n".into())
        );
    }

    #[test]
    fn json_validation_reports_invalid_input_without_editing() {
        assert!(execute("json.validate", "{", 0).is_err());
        assert!(matches!(
            execute("json.validate", "{}", 0),
            Ok(Action::Message(_))
        ));
    }
}
