//! What a script names that the match may not hold (docs/scripting.md "Debugging"): text
//! keys the text library lacks, layouts the map does not have and nodes its layouts do
//! not hold. A run warns once per key or path ([`super::log`]); the mission check finds
//! the literal ones before anything plays ([`literal_calls`]).
//!
//! A warning, never a refusal: the script plays on as it would have (a missing key shows
//! as itself), and nothing here changes the match.

use super::{
    log::Note,
    sandbox::Scalar,
    spec::{self, Field, Text, Type},
    ui::{BUILT_IN, STOCK},
};
use canopy_content::text::{Text as Library, looks_like_key};
use std::collections::{BTreeMap, BTreeSet};

/// The node paths of the map's own layouts, by layout: `<layout>/<id>/<id>`, a list's
/// entries as `#` (`stats/board/west/#/name`).
#[derive(Debug, Clone, Default)]
pub struct Layouts {
    paths: BTreeMap<String, BTreeSet<String>>,
}

impl Layouts {
    /// The layouts of `interface` (name → document); a document that is not JSON has no
    /// paths (the game says why when it builds it).
    pub fn new(interface: &BTreeMap<String, String>) -> Self {
        let paths = interface
            .iter()
            .map(|(name, text)| {
                let mut paths = BTreeSet::new();
                if let Ok(document) = serde_json::from_str::<serde_json::Value>(text) {
                    let templates = document.get("templates").and_then(|t| t.as_object());
                    if let Some(root) = document.get("root") {
                        node_paths(root, name, templates, &mut paths, 0);
                    }
                }
                paths.insert(name.clone());
                (name.clone(), paths)
            })
            .collect();
        Self { paths }
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.paths.keys().map(String::as_str)
    }

    /// Why `layout` is none a script can show.
    fn layout_problem(&self, layout: &str) -> Option<String> {
        if self.paths.contains_key(layout) || BUILT_IN.contains(&layout) {
            return None;
        }
        let own: Vec<&str> = self.names().collect();
        Some(format!(
            "no layout {layout} (the map's: {}; built-in: {})",
            if own.is_empty() {
                "none".to_string()
            } else {
                own.join(", ")
            },
            BUILT_IN.join(", ")
        ))
    }

    /// Why `path` names no node: its layout is unknown, or one of the map's that lacks it.
    /// Nodes of the built-in layouts and the stock interface are the game's to know.
    fn path_problem(&self, path: &str) -> Option<String> {
        let layout = path.split('/').next().unwrap_or(path);
        let Some(paths) = self.paths.get(layout) else {
            return (!BUILT_IN.contains(&layout) && layout != STOCK)
                .then(|| self.layout_problem(layout))
                .flatten();
        };
        let wanted: Vec<&str> = path
            .split('/')
            .map(|s| if s.parse::<usize>().is_ok() { "#" } else { s })
            .collect();
        (!paths.contains(&wanted.join("/"))).then(|| format!("layout {layout} has no node {path}"))
    }
}

/// Lists nest no deeper than this in a layout (a template repeating itself stops here).
const DEPTH: usize = 16;

fn node_paths(
    node: &serde_json::Value,
    path: &str,
    templates: Option<&serde_json::Map<String, serde_json::Value>>,
    out: &mut BTreeSet<String>,
    depth: usize,
) {
    if depth > DEPTH {
        return;
    }
    out.insert(path.to_string());
    for child in node
        .get("children")
        .and_then(|c| c.as_array())
        .into_iter()
        .flatten()
    {
        let child_path = match child.get("id").and_then(|id| id.as_str()) {
            Some(id) => format!("{path}/{id}"),
            None => path.to_string(),
        };
        node_paths(child, &child_path, templates, out, depth + 1);
    }
    let template = node
        .get("repeat")
        .and_then(|t| t.as_str())
        .and_then(|t| templates?.get(t));
    if let Some(template) = template {
        node_paths(template, &format!("{path}/#"), templates, out, depth + 1);
    }
}

/// The warnings one call's arguments raise (`values` as the signature `params` lists
/// them; nil where unknown).
pub fn problems(
    function: &str,
    params: &[Field],
    values: &[Scalar],
    text: &Library,
    layouts: &Layouts,
) -> Vec<Note> {
    let mut notes = Vec::new();
    let ui = function.starts_with("UI.");
    for (param, value) in params.iter().zip(values) {
        let Scalar::String(name) = value else {
            keys(&param.ty, value, function, text, &mut notes);
            continue;
        };
        let problem = match param.name {
            "layout" if ui => layouts.layout_problem(name),
            "path" if ui => layouts.path_problem(name),
            _ => {
                keys(&param.ty, value, function, text, &mut notes);
                None
            }
        };
        if let Some(problem) = problem {
            notes.push(Note::Warning {
                subject: format!("path {name}"),
                text: format!("{function}: {problem}"),
            });
        }
    }
    notes
}

/// Warnings for text keys in `value`, typed `ty`, that the library lacks.
fn keys(ty: &Type, value: &Scalar, function: &str, text: &Library, notes: &mut Vec<Note>) {
    match (ty, value) {
        // Words with spaces are shown as they are; only what reads as a key is looked up.
        (Type::Text(Text::Key, _), Scalar::String(key))
            if looks_like_key(key) && text.get(key).is_none() =>
        {
            notes.push(Note::Warning {
                subject: format!("key {key}"),
                text: format!("{function}: no text has the key {key}"),
            });
        }
        (Type::Union(options), _) => {
            if let Some(key) = options
                .iter()
                .find(|t| matches!(t, Type::Text(Text::Key, _)))
            {
                keys(key, value, function, text, notes);
            }
        }
        (Type::Record(fields), Scalar::Table(_)) => {
            for field in fields {
                keys(&field.ty, value.field(field.name), function, text, notes);
            }
        }
        _ => {}
    }
}

/// A call the source spells out: its function, the line it is on, and its arguments as
/// the signature lists them, each a text literal or nil (anything else).
#[derive(Debug, Clone, PartialEq)]
pub struct LiteralCall {
    pub function: &'static str,
    pub line: usize,
    pub args: Vec<Scalar>,
}

/// Every call of an API function in `source` with an argument the signature checks here
/// (a text key, a layout, a node path) written as a text literal: `Unit.Say(q,
/// "line.x")` and `q:Say("line.x")` alike. A method is the first handle namespace's that
/// has it.
pub fn literal_calls(source: &str) -> Vec<LiteralCall> {
    let code = code_only(source);
    let bytes = code.as_bytes();
    let mut calls = Vec::new();
    let mut at = 0;
    while let Some(open) = code[at..].find('(').map(|i| at + i) {
        at = open + 1;
        let before = code[..open].trim_end();
        let name_start = before
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == ':'))
            .map_or(0, |i| i + 1);
        let callee = &before[name_start..];
        let (function, method) = match callee.rsplit_once(':') {
            Some((_, method)) => (method_function(method), true),
            None => (spec::entry(callee).map(|e| e.function.name), false),
        };
        let Some(function) = function else {
            continue;
        };
        let Some(close) = closing(bytes, open) else {
            continue;
        };
        let mut args: Vec<Scalar> = method.then_some(Scalar::Nil).into_iter().collect();
        args.extend(
            split_args(&source[open + 1..close])
                .into_iter()
                .map(literal),
        );
        calls.push(LiteralCall {
            function,
            line: source[..open].matches('\n').count() + 1,
            args,
        });
    }
    calls
}

/// The function a method call names: the first handle namespace's of that name.
fn method_function(method: &str) -> Option<&'static str> {
    spec::FUNCTIONS
        .iter()
        .find(|f| {
            f.name.split_once('.').is_some_and(|(ns, name)| {
                name == method
                    && super::sandbox::Kind::ALL
                        .iter()
                        .any(|kind| kind.name() == ns)
            })
        })
        .map(|f| f.name)
}

/// `source` with its comments and the insides of its strings blanked (same length, line
/// breaks kept), so brackets and commas found in it are code.
fn code_only(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = bytes.to_vec();
    let blank = |out: &mut Vec<u8>, from: usize, to: usize| {
        for b in &mut out[from..to.min(bytes.len())] {
            if *b != b'\n' {
                *b = b' ';
            }
        }
    };
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'-' if bytes.get(at + 1) == Some(&b'-') => {
                let end = match long_bracket(bytes, at + 2) {
                    Some(level) => long_end(bytes, at + 4 + level, level),
                    None => source[at..].find('\n').map_or(bytes.len(), |i| at + i),
                };
                blank(&mut out, at, end);
                at = end;
            }
            b'[' if long_bracket(bytes, at).is_some() => {
                let level = long_bracket(bytes, at).unwrap_or(0);
                let end = long_end(bytes, at + 2 + level, level);
                blank(&mut out, at + 1, end.saturating_sub(1));
                at = end;
            }
            quote @ (b'"' | b'\'') => {
                let mut end = at + 1;
                while end < bytes.len() && bytes[end] != quote && bytes[end] != b'\n' {
                    end += if bytes[end] == b'\\' { 2 } else { 1 };
                }
                blank(&mut out, at + 1, end);
                at = end + 1;
            }
            _ => at += 1,
        }
    }
    String::from_utf8(out).unwrap_or_default()
}

/// The level of a long bracket opening at `at` (`[[` 0, `[==[` 2).
fn long_bracket(bytes: &[u8], at: usize) -> Option<usize> {
    let level = bytes
        .get(at + 1..)?
        .iter()
        .take_while(|&&b| b == b'=')
        .count();
    (bytes.get(at) == Some(&b'[') && bytes.get(at + 1 + level) == Some(&b'[')).then_some(level)
}

/// Just past the long bracket of `level` closing at or after `at`.
fn long_end(bytes: &[u8], mut at: usize, level: usize) -> usize {
    while at < bytes.len() {
        let close = bytes[at] == b']'
            && bytes
                .get(at + 1..at + 1 + level)
                .is_some_and(|e| e.iter().all(|&b| b == b'='))
            && bytes.get(at + 1 + level) == Some(&b']');
        if close {
            return at + 2 + level;
        }
        at += 1;
    }
    bytes.len()
}

/// The bracket closing the one at `open`, in code with strings and comments blanked.
fn closing(code: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, &b) in code.iter().enumerate().skip(open) {
        match b {
            b'(' | b'{' | b'[' => depth += 1,
            b')' | b'}' | b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// A call's argument texts, split at its top-level commas (quoted commas are text).
fn split_args(args: &str) -> Vec<&str> {
    let code = code_only(args);
    let mut out = Vec::new();
    let (mut depth, mut start) = (0usize, 0);
    for (i, b) in code.bytes().enumerate() {
        match b {
            b'(' | b'{' | b'[' => depth += 1,
            b')' | b'}' | b']' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                out.push(args[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    let last = args[start..].trim();
    if !last.is_empty() || !out.is_empty() {
        out.push(last);
    }
    out
}

/// An argument that is one plain text literal, as text; anything else nil.
fn literal(arg: &str) -> Scalar {
    let quoted = arg.len() >= 2
        && (arg.starts_with('"') && arg.ends_with('"')
            || arg.starts_with('\'') && arg.ends_with('\''));
    if !quoted {
        return Scalar::Nil;
    }
    let inner = &arg[1..arg.len() - 1];
    if !inner.contains(['"', '\'', '\\']) {
        Scalar::String(inner.to_string())
    } else {
        Scalar::Nil
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layouts() -> Layouts {
        let siege = r#"{"templates": {"row": {"children": [{"id": "name"}]}},
            "root": {"children": [{"id": "panel", "children": [{"id": "lives"},
              {"children": [{"id": "rows", "repeat": "row"}]}]}]}}"#;
        Layouts::new(&BTreeMap::from([("siege".to_string(), siege.to_string())]))
    }

    #[test]
    fn paths_follow_ids_through_unnamed_nodes_and_lists() {
        let layouts = layouts();
        for path in [
            "siege",
            "siege/panel/lives",
            "siege/panel/rows/3/name",
            "hud/minimap",
            "boss-bar/panel/name",
        ] {
            assert_eq!(layouts.path_problem(path), None, "{path}");
        }
        assert_eq!(
            layouts.path_problem("siege/panel/lifes").as_deref(),
            Some("layout siege has no node siege/panel/lifes")
        );
        assert_eq!(
            layouts.path_problem("sige/panel").as_deref(),
            Some(
                "no layout sige (the map's: siege; built-in: boss-bar, banner, countdown, scoreboard, hero-pick)"
            )
        );
    }

    #[test]
    fn literal_keys_and_paths_are_found_in_calls() {
        let source = "-- UI.Show(P, \"gone\")\nlocal q = Unit.Get(\"queen\")\n\
                      q:Say(\"line.a\", {speaker = \"speaker.b\"})\n\
                      UI.SetText(P1, \"siege/panel/lives\", 'line.c', {n = f(1, 2)})\n\
                      Unit.Say(q, k .. \"x\")";
        let calls = literal_calls(source);
        let found: Vec<(&str, usize, Vec<Scalar>)> = calls
            .into_iter()
            .map(|c| (c.function, c.line, c.args))
            .collect();
        let s = |t: &str| Scalar::String(t.into());
        assert_eq!(
            found,
            [
                ("Unit.Get", 2, vec![s("queen")]),
                ("Unit.Say", 3, vec![Scalar::Nil, s("line.a"), Scalar::Nil]),
                (
                    "UI.SetText",
                    4,
                    vec![
                        Scalar::Nil,
                        s("siege/panel/lives"),
                        s("line.c"),
                        Scalar::Nil
                    ]
                ),
                ("Unit.Say", 5, vec![Scalar::Nil, Scalar::Nil]),
            ]
        );
    }
}
