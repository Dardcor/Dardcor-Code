/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

const MAX_SNIPPET_FILE_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snippet {
    pub name: String,
    #[serde(default)]
    pub prefix: Vec<String>,
    #[serde(default)]
    pub body: Vec<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub scope: Vec<String>,
    #[serde(default)]
    pub is_file_template: bool,
}

impl Snippet {
    pub fn matches_language(&self, language: &str) -> bool {
        self.scope.is_empty()
            || self
                .scope
                .iter()
                .any(|scope| scope.trim().eq_ignore_ascii_case(language))
    }

    pub fn body_text(&self) -> String {
        self.body.join("\n")
    }

    /// Whether the completion `query` starts with one of the declared prefixes.
    pub fn matches_prefix(&self, query: &str) -> bool {
        self.prefix
            .iter()
            .any(|prefix| prefix.eq_ignore_ascii_case(query))
    }
}

#[derive(Debug, Clone, Default)]
pub struct SnippetRegistry {
    snippets: Vec<Snippet>,
}

impl SnippetRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.snippets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.snippets.is_empty()
    }

    pub fn snippets(&self) -> &[Snippet] {
        &self.snippets
    }

    /// Loads a `.code-snippets` (or VS Code style snippet) JSON object.
    pub fn add_json(&mut self, json: &str) -> Result<usize, String> {
        if json.len() > MAX_SNIPPET_FILE_BYTES {
            return Err("Snippet file exceeds 8 MiB".into());
        }
        let value: Value =
            serde_json::from_str(json).map_err(|e| format!("Invalid snippet JSON: {e}"))?;
        let object = value
            .as_object()
            .ok_or("A snippet file must be a JSON object")?;
        let mut added = 0usize;
        for (name, entry) in object {
            let Some(object) = entry.as_object() else {
                continue;
            };
            if object.contains_key("body") {
                let mut body = Vec::new();
                match object.get("body") {
                    Some(Value::String(text)) => body.push(text.clone()),
                    Some(Value::Array(lines)) => {
                        for line in lines {
                            if let Some(line) = line.as_str() {
                                body.push(line.to_string());
                            }
                        }
                    }
                    _ => continue,
                }
                if body.is_empty() {
                    continue;
                }
                let prefix = match object.get("prefix") {
                    Some(Value::String(prefix)) => vec![prefix.clone()],
                    Some(Value::Array(values)) => values
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect(),
                    _ => Vec::new(),
                };
                let scope = match object.get("scope") {
                    Some(Value::String(scope)) => scope
                        .split(',')
                        .map(str::trim)
                        .filter(|scope| !scope.is_empty())
                        .map(str::to_string)
                        .collect(),
                    Some(Value::Array(values)) => values
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect(),
                    _ => Vec::new(),
                };
                self.snippets.push(Snippet {
                    name: name.clone(),
                    prefix,
                    body,
                    description: object
                        .get("description")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    scope,
                    is_file_template: object
                        .get("isFileTemplate")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                });
                added += 1;
            } else {
                // Global snippet files can nest languages one level deep.
                for nested in object.values() {
                    let Some(nested) = nested.as_object() else {
                        continue;
                    };
                    let (Some(prefix), Some(body)) = (nested.get("prefix"), nested.get("body"))
                    else {
                        continue;
                    };
                    let prefix = match prefix {
                        Value::String(prefix) => vec![prefix.clone()],
                        Value::Array(values) => values
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect(),
                        _ => Vec::new(),
                    };
                    let body = match body {
                        Value::String(text) => vec![text.clone()],
                        Value::Array(lines) => lines
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect(),
                        _ => continue,
                    };
                    if body.is_empty() {
                        continue;
                    }
                    self.snippets.push(Snippet {
                        name: format!("{name}.{nested_name}", nested_name = prefix_first(&prefix)),
                        prefix,
                        body,
                        description: nested
                            .get("description")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        scope: vec![name.clone()],
                        is_file_template: false,
                    });
                    added += 1;
                }
            }
        }
        Ok(added)
    }

    pub fn load_file(&mut self, path: &Path) -> Result<usize, String> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
        self.add_json(&raw)
    }

    pub fn for_language(&self, language: &str) -> Vec<&Snippet> {
        self.snippets
            .iter()
            .filter(|snippet| snippet.matches_language(language))
            .collect()
    }

    /// Returns completions whose prefix matches `query`, longest prefix first.
    pub fn complete(&self, query: &str, language: &str) -> Vec<&Snippet> {
        let mut matches: Vec<&Snippet> = self
            .snippets
            .iter()
            .filter(|snippet| snippet.matches_language(language))
            .filter(|snippet| snippet.matches_prefix(query))
            .collect();
        matches.sort_by(|a, b| {
            b.prefix
                .iter()
                .map(String::len)
                .max()
                .cmp(&a.prefix.iter().map(String::len).max())
                .then(a.name.cmp(&b.name))
        });
        matches
    }
}

fn prefix_first(prefix: &[String]) -> String {
    prefix.first().cloned().unwrap_or_default()
}

#[derive(Debug, Clone, Default)]
pub struct SnippetContext {
    pub variables: BTreeMap<String, String>,
}

impl SnippetContext {
    pub fn new() -> Self {
        Self::default()
    }

    /// Seeds the standard editor variables, optionally from a file path.
    pub fn with_path(path: Option<&Path>) -> Self {
        let mut context = Self::new();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let (year, month, day) = civil_from_days((now / 86_400) as i64);
        context
            .variables
            .insert("CURRENT_YEAR".into(), format!("{year:04}"));
        context
            .variables
            .insert("CURRENT_MONTH".into(), format!("{month:02}"));
        context
            .variables
            .insert("CURRENT_DATE".into(), format!("{day:02}"));
        if let Some(path) = path {
            let file_name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let base = path
                .file_stem()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let directory = path
                .parent()
                .map(|dir| dir.to_string_lossy().into_owned())
                .unwrap_or_default();
            context.variables.insert("TM_FILENAME".into(), file_name);
            context.variables.insert("TM_FILENAME_BASE".into(), base);
            context.variables.insert("TM_DIRECTORY".into(), directory);
            context
                .variables
                .insert("TM_FILEPATH".into(), path.to_string_lossy().into_owned());
        }
        if let Some(raw) = std::env::var_os("DARDCOR_SNIPPET_CLIPBOARD") {
            context
                .variables
                .insert("CLIPBOARD".into(), raw.to_string_lossy().into_owned());
        }
        context
    }

    pub fn set(&mut self, name: &str, value: &str) {
        self.variables.insert(name.to_string(), value.to_string());
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabStop {
    pub index: usize,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpandedSnippet {
    pub text: String,
    pub tab_stops: Vec<TabStop>,
    pub final_cursor: usize,
}

/// Expands a snippet body, resolving variables, choices, escaping and tab stops.
pub fn expand(snippet: &Snippet, context: &SnippetContext) -> ExpandedSnippet {
    let mut stops: Vec<TabStop> = Vec::new();
    let text = expand_template(&snippet.body.join("\n"), &context.variables, &mut stops);
    stops.sort_by_key(|stop| stop.index);
    let final_cursor = stops
        .iter()
        .find(|stop| stop.index == 0)
        .map(|stop| stop.end)
        .unwrap_or(text.len());
    let tab_stops = stops.into_iter().filter(|stop| stop.index != 0).collect();
    ExpandedSnippet {
        text,
        tab_stops,
        final_cursor,
    }
}

fn expand_template(
    source: &str,
    variables: &BTreeMap<String, String>,
    stops: &mut Vec<TabStop>,
) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::new();
    let mut index = 0usize;
    while index < chars.len() {
        let ch = chars[index];
        if ch == '\\' && index + 1 < chars.len() {
            out.push(chars[index + 1]);
            index += 2;
            continue;
        }
        if ch != '$' {
            out.push(ch);
            index += 1;
            continue;
        }
        if index + 1 >= chars.len() {
            out.push('$');
            break;
        }
        if chars[index + 1] == '{' {
            let (content, next) = read_braced(&chars, index + 2);
            expand_placeholder(&content, variables, stops, &mut out);
            index = next;
        } else if chars[index + 1].is_ascii_digit() {
            let mut end = index + 1;
            while end < chars.len() && chars[end].is_ascii_digit() {
                end += 1;
            }
            let number: usize = chars[index + 1..end]
                .iter()
                .collect::<String>()
                .parse()
                .unwrap_or(0);
            record_stop(stops, number, out.len(), out.len());
            index = end;
        } else if is_variable_start(chars[index + 1]) {
            let mut end = index + 1;
            while end < chars.len() && is_variable_char(chars[end]) {
                end += 1;
            }
            let name: String = chars[index + 1..end].iter().collect();
            if let Some(value) = variables.get(&name) {
                out.push_str(value);
            }
            index = end;
        } else {
            out.push('$');
            index += 1;
        }
    }
    out
}

fn expand_placeholder(
    content: &str,
    variables: &BTreeMap<String, String>,
    stops: &mut Vec<TabStop>,
    out: &mut String,
) {
    let Some(first) = content.chars().next() else {
        return;
    };
    if first.is_ascii_digit() {
        let digits_end = content
            .char_indices()
            .find(|(_, ch)| !ch.is_ascii_digit())
            .map(|(index, _)| index)
            .unwrap_or(content.len());
        let number: usize = content[..digits_end].parse().unwrap_or(0);
        let rest = &content[digits_end..];
        let start = out.len();
        if let Some(default) = rest.strip_prefix(':') {
            out.push_str(&expand_template(default, variables, stops));
        } else if let Some(choices) = rest
            .strip_prefix('|')
            .and_then(|rest| rest.strip_suffix('|'))
        {
            if let Some(first_choice) = split_choices(choices).first() {
                out.push_str(first_choice);
            }
        }
        record_stop(stops, number, start, out.len());
        return;
    }
    let name_end = content
        .char_indices()
        .find(|(_, ch)| !is_variable_char(*ch))
        .map(|(index, _)| index)
        .unwrap_or(content.len());
    let name = &content[..name_end];
    let rest = &content[name_end..];
    if let Some(value) = variables.get(name) {
        out.push_str(value);
    } else if let Some(default) = rest.strip_prefix(':') {
        out.push_str(&expand_template(default, variables, stops));
    }
}

fn record_stop(stops: &mut Vec<TabStop>, index: usize, start: usize, end: usize) {
    if stops.iter().any(|stop| stop.index == index) {
        return;
    }
    stops.push(TabStop { index, start, end });
}

fn split_choices(raw: &str) -> Vec<String> {
    let mut choices = Vec::new();
    let mut current = String::new();
    let mut escaped = false;
    for ch in raw.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == ',' {
            choices.push(std::mem::take(&mut current));
        } else {
            current.push(ch);
        }
    }
    choices.push(current);
    choices
}

/// Reads a `${...}` body, allowing nested `${...}` and escaped braces.
fn read_braced(chars: &[char], start: usize) -> (String, usize) {
    let mut depth = 1usize;
    let mut index = start;
    let mut content = String::new();
    while index < chars.len() {
        let ch = chars[index];
        if ch == '\\' && index + 1 < chars.len() {
            content.push(ch);
            content.push(chars[index + 1]);
            index += 2;
            continue;
        }
        if ch == '$' && chars.get(index + 1) == Some(&'{') {
            depth += 1;
            content.push(ch);
            content.push('{');
            index += 2;
            continue;
        }
        if ch == '}' {
            depth -= 1;
            if depth == 0 {
                return (content, index + 1);
            }
        }
        content.push(ch);
        index += 1;
    }
    (content, chars.len())
}

fn is_variable_start(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch == '_'
}

fn is_variable_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

/// Converts Unix days to a proleptic Gregorian date (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"{
        "Print to console": {
            "prefix": ["log", "clog"],
            "body": ["console.log('$1');", "$0"],
            "description": "Log to console",
            "scope": "javascript,typescript"
        },
        "Function": {
            "prefix": "fn",
            "body": ["fn ${1:name}(${2:arg}: ${3:Type}) {", "\t$0", "}"],
            "scope": "rust"
        },
        "Template": {
            "prefix": "header",
            "isFileTemplate": true,
            "body": ["// ${TM_FILENAME}", "// ${CURRENT_YEAR}"]
        }
    }"#;

    #[test]
    fn parses_registry_and_completes_by_prefix() {
        let mut registry = SnippetRegistry::new();
        assert_eq!(registry.add_json(FILE).unwrap(), 3);
        assert_eq!(registry.len(), 3);

        let js = registry.complete("log", "javascript");
        assert_eq!(js.len(), 1);
        assert_eq!(js[0].name, "Print to console");
        assert!(registry.complete("log", "rust").is_empty());
        assert_eq!(registry.complete("fn", "rust")[0].name, "Function");
        assert!(registry.complete("nope", "rust").is_empty());
        assert_eq!(registry.for_language("typescript").len(), 2);
    }

    #[test]
    fn expands_variables_choices_and_tab_stops() {
        let mut registry = SnippetRegistry::new();
        registry.add_json(FILE).unwrap();
        let function = registry
            .snippets()
            .iter()
            .find(|snippet| snippet.name == "Function")
            .unwrap();
        let mut context = SnippetContext::new();
        context.set("CURRENT_YEAR", "2026");
        let expanded = expand(function, &context);
        assert_eq!(expanded.text, "fn name(arg: Type) {\n\t\n}");
        assert_eq!(expanded.tab_stops.len(), 3);
        assert_eq!(expanded.tab_stops[0].index, 1);
        assert_eq!(
            &expanded.text[expanded.tab_stops[0].start..expanded.tab_stops[0].end],
            "name"
        );
        assert_eq!(
            &expanded.text[expanded.tab_stops[1].start..expanded.tab_stops[1].end],
            "arg"
        );
        assert_eq!(expanded.final_cursor, expanded.text.len() - 2);
    }

    #[test]
    fn expands_escapes_and_choice_syntax() {
        let snippet = Snippet {
            name: "choice".into(),
            prefix: vec!["c".into()],
            body: vec!["let x = ${1|one,two,three|}; \\$notvar \\\\ done".into()],
            description: None,
            scope: vec![],
            is_file_template: false,
        };
        let context = SnippetContext::new();
        let expanded = expand(&snippet, &context);
        assert_eq!(expanded.text, "let x = one; $notvar \\ done");
        assert_eq!(expanded.tab_stops[0].index, 1);
        assert_eq!(
            &expanded.text[expanded.tab_stops[0].start..expanded.tab_stops[0].end],
            "one"
        );
    }

    #[test]
    fn resolves_path_variables_and_unknown_variables() {
        let context = SnippetContext::with_path(Some(Path::new("/tmp/project/main.rs")));
        assert_eq!(context.variables.get("TM_FILENAME_BASE").unwrap(), "main");
        assert_eq!(context.variables.get("TM_FILENAME").unwrap(), "main.rs");
        let snippet = Snippet {
            name: "path".into(),
            prefix: vec!["p".into()],
            body: vec!["${TM_FILENAME} ${UNKNOWN_VAR} end".into()],
            description: None,
            scope: vec![],
            is_file_template: false,
        };
        assert_eq!(expand(&snippet, &context).text, "main.rs  end");
    }

    #[test]
    fn rejects_invalid_snippet_documents() {
        let mut registry = SnippetRegistry::new();
        assert!(registry.add_json("[]").is_err());
        assert!(registry.add_json("{not json}").is_err());
        assert_eq!(
            registry
                .add_json(r#"{"no body": {"prefix": "x"}}"#)
                .unwrap(),
            0
        );
    }
}
