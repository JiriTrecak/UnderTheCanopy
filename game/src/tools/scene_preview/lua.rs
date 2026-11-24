//! What a scene preview reads from a mission's Lua (the v1 map script API, docs/scripting.md)
//! without running it: the scenes, a scene's body, the scenes `MatchStart` plays, the calls
//! a text makes with literal arguments, the units it names, what the script does just
//! before it plays a scene, and which store keys hold a unit's position.
//!
//! It reads lines, not Lua. Missions write their scenes and handlers at the top level
//! (`function Scenes.name()`, `Scenes.name = function()`, entries of a top-level
//! `Scenes = {…}` table, `Event.On(Enum.Event.<Event>, function(…)`), each closed by an
//! `end` (`end)`, `end, {filter})`) at its header's indent, and name their units through
//! handles bound at the top level (`local LEADER, SCOUT = Unit.Get("leader"), Unit.Get("scout")`)
//! or `Unit.Get("<placement>")` inline; that is all this reading relies on.

/// A value a script stores with a literal expression (or one a preview can answer).
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Nil,
    Boolean(bool),
    Integer(i64),
    Number(f64),
    Text(String),
    /// `UNIT:IsAlive()` of that placement.
    Alive(String),
    /// A condition a preview takes as met (`UNIT:IsInRegion(…)`).
    Met,
    /// `Match.GetTick()`.
    Tick,
}

/// What a script does in the lines that lead to playing a scene, and the units the
/// condition of their block (or the `UnitDied` handler they are in) needs gone.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Lead {
    pub sets: Vec<(String, Value)>,
    pub spawns: Vec<String>,
    pub gone: Vec<String>,
}

impl Lead {
    fn gone(&mut self, unit: &str) {
        if !self.gone.iter().any(|g| g == unit) {
            self.gone.push(unit.to_owned());
        }
    }
}

/// A store key the script sets from a unit's position (`local x, y = LEADER:GetPosition()`
/// then `Store.Set("qx", x)`).
#[derive(Debug, Clone, PartialEq)]
pub struct PositionVariable {
    pub variable: String,
    pub unit: String,
    /// 0: x, 1: y.
    pub axis: usize,
}

/// The unit handles the script binds at its top level: name → placement.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Handles(Vec<(String, String)>);

impl Handles {
    fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .map(|(_, id)| id.as_str())
    }
}

/// The handles of `local NAME = Unit.Get("<placement>")` (several on one line too) at the
/// script's top level.
pub fn handles(source: &str) -> Handles {
    let mut handles = Handles::default();
    for line in source.lines().map(code) {
        if indent(line) > 0 {
            continue;
        }
        let line = line.trim();
        let line = line.strip_prefix("local ").unwrap_or(line);
        let Some((names, values)) = line.split_once('=') else {
            continue;
        };
        let names: Vec<&str> = names.split(',').map(str::trim).collect();
        if !names
            .iter()
            .all(|n| identifier(n).len() == n.len() && !n.is_empty())
        {
            continue;
        }
        if values.starts_with('=') {
            continue;
        }
        for (name, value) in names.iter().zip(split(values)) {
            if let Some((id, rest)) = get_call(value.trim())
                && rest.trim().is_empty()
            {
                handles.0.push(((*name).to_owned(), id.to_owned()));
            }
        }
    }
    handles
}

/// `text` split at its commas outside brackets and strings.
fn split(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut depth, mut quote, mut from) = (0i32, None, 0);
    for (i, c) in text.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None => match c {
                '"' | '\'' => quote = Some(c),
                '(' | '{' | '[' => depth += 1,
                ')' | '}' | ']' => depth -= 1,
                ',' if depth == 0 => {
                    parts.push(&text[from..i]);
                    from = i + 1;
                }
                _ => {}
            },
        }
    }
    parts.push(&text[from..]);
    parts
}

/// The line without its comment.
fn code(line: &str) -> &str {
    let mut quote = None;
    let bytes = line.as_bytes();
    for (i, &c) in bytes.iter().enumerate() {
        match quote {
            Some(q) if c == q && (i == 0 || bytes[i - 1] != b'\\') => quote = None,
            Some(_) => {}
            None if c == b'"' || c == b'\'' => quote = Some(c),
            None if c == b'-' && bytes.get(i + 1) == Some(&b'-') => return &line[..i],
            None => {}
        }
    }
    line
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The identifier `text` starts with (empty when none).
fn identifier(text: &str) -> &str {
    if text.starts_with(|c: char| c.is_ascii_digit()) {
        return "";
    }
    let end = text.find(|c: char| !is_word(c)).unwrap_or(text.len());
    &text[..end]
}

/// Whether `text` starts with the word `word` (`end`, not `ending`).
fn starts_with_word(text: &str, word: &str) -> bool {
    text.strip_prefix(word)
        .is_some_and(|rest| !rest.starts_with(is_word))
}

/// Each line with its byte offset.
fn lines(text: &str) -> Vec<(usize, &str)> {
    let mut at = 0;
    text.split_inclusive('\n')
        .map(|line| {
            let start = at;
            at += line.len();
            (start, line.trim_end_matches(['\n', '\r']))
        })
        .collect()
}

/// What follows `function(…)` on a line.
fn after_function(line: &str) -> Option<&str> {
    let mut rest = line;
    loop {
        let at = rest.find("function")?;
        let before = rest[..at].chars().next_back();
        let after = &rest[at + "function".len()..];
        rest = after;
        if before.is_some_and(is_word) || after.starts_with(is_word) {
            continue;
        }
        let open = after.find('(')?;
        let close = after[open..].find(')')?;
        return Some(&after[open + close + 1..]);
    }
}

/// The block whose header is line `header`: its body and its closing line (`end`,
/// `end)`, `end, {filter})`). A header that closes on its own line
/// (`function() Scene.Play("x") end)`) is a block of that line.
fn block<'a>(source: &'a str, lines: &[(usize, &'a str)], header: usize) -> (&'a str, &'a str) {
    let line = code(lines[header].1);
    if let Some(after) = after_function(line) {
        let ends: Vec<usize> = after
            .match_indices("end")
            .filter(|&(at, _)| {
                !after[..at].ends_with(is_word) && !after[at + 3..].starts_with(is_word)
            })
            .map(|(at, _)| at)
            .collect();
        if let Some(&last) = ends.last() {
            return (&after[..last], &after[last + 3..]);
        }
    }
    let start = lines.get(header + 1).map_or(source.len(), |(at, _)| *at);
    match close(lines, header) {
        Some(end) => (&source[start..lines[end].0], code(lines[end].1)),
        None => (&source[start..], ""),
    }
}

/// The line that closes the block headed by line `header`.
fn close(lines: &[(usize, &str)], header: usize) -> Option<usize> {
    let depth = indent(lines[header].1);
    lines
        .iter()
        .enumerate()
        .skip(header + 1)
        .find(|(_, (_, line))| {
            let line = code(line);
            !line.trim().is_empty()
                && indent(line) <= depth
                && starts_with_word(line.trim_start(), "end")
        })
        .map(|(i, _)| i)
}

/// The scenes and their header lines, in the order the script defines them.
fn scene_headers(lines: &[(usize, &str)]) -> Vec<(String, usize)> {
    let mut found = Vec::new();
    // Inside a top-level `Scenes = {`: the indent of its entries.
    let mut table: Option<Option<usize>> = None;
    for (i, (_, line)) in lines.iter().enumerate() {
        let line = code(line);
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(entries) = table.as_mut() {
            if indent(line) == 0 {
                table = None;
                if trimmed.starts_with('}') {
                    continue;
                }
            } else {
                let depth = *entries.get_or_insert(indent(line));
                let name = identifier(trimmed);
                if depth == indent(line)
                    && !name.is_empty()
                    && trimmed[name.len()..]
                        .trim_start()
                        .strip_prefix('=')
                        .is_some_and(|v| starts_with_word(v.trim_start(), "function"))
                {
                    found.push((name.to_owned(), i));
                }
                continue;
            }
        }
        if indent(line) > 0 {
            continue;
        }
        let bare = trimmed.strip_prefix("local ").unwrap_or(trimmed);
        if let Some(rest) = bare.strip_prefix("Scenes")
            && rest.trim_start().strip_prefix('=').map(str::trim) == Some("{")
        {
            table = Some(None);
            continue;
        }
        let name = trimmed
            .strip_prefix("function Scenes.")
            .map(identifier)
            .filter(|name| {
                trimmed["function Scenes.".len() + name.len()..]
                    .trim_start()
                    .starts_with('(')
            })
            .or_else(|| {
                let name = identifier(trimmed.strip_prefix("Scenes.")?);
                trimmed["Scenes.".len() + name.len()..]
                    .trim_start()
                    .strip_prefix('=')
                    .is_some_and(|v| starts_with_word(v.trim_start(), "function"))
                    .then_some(name)
            });
        if let Some(name) = name.filter(|n| !n.is_empty()) {
            found.push((name.to_owned(), i));
        }
    }
    found
}

/// The scenes, in the order the script defines them.
pub fn scenes(source: &str) -> Vec<String> {
    scene_headers(&lines(source))
        .into_iter()
        .map(|(name, _)| name)
        .collect()
}

/// The body of `Scenes.<name>`.
pub fn scene<'a>(source: &'a str, name: &str) -> Option<&'a str> {
    let lines = lines(source);
    let (_, header) = scene_headers(&lines).into_iter().find(|(n, _)| n == name)?;
    Some(block(source, &lines, header).0)
}

/// Whether a line opens a handler of `event` (`Event.On(Enum.Event.<event>, function…`).
fn handles_event(line: &str, event: &str) -> bool {
    line.trim()
        .strip_prefix("Event.On(")
        .and_then(|rest| rest.trim_start().strip_prefix("Enum.Event."))
        .and_then(|rest| rest.strip_prefix(event))
        .is_some_and(|rest| !rest.starts_with(is_word))
}

/// The bodies of the top-level handlers of `event` (`"MatchStart"`), in order.
pub fn handlers<'a>(source: &'a str, event: &str) -> Vec<&'a str> {
    let lines = lines(source);
    (0..lines.len())
        .filter(|&i| indent(lines[i].1) == 0 && handles_event(code(lines[i].1), event))
        .map(|i| block(source, &lines, i).0)
        .collect()
}

/// What plays a scene by name: `Scene.Play` and the script's own top-level functions that
/// pass it a name of theirs (`local function play(name) … Scene.Play(name) end`).
fn players(source: &str) -> Vec<String> {
    let lines = lines(source);
    let mut players = vec!["Scene.Play".to_owned()];
    for (i, (_, line)) in lines.iter().enumerate() {
        let line = code(line);
        if indent(line) > 0 {
            continue;
        }
        let trimmed = line.trim();
        let Some(rest) = trimmed
            .strip_prefix("local function ")
            .or_else(|| trimmed.strip_prefix("function "))
        else {
            continue;
        };
        let name = identifier(rest);
        let body = block(source, &lines, i).0;
        if !name.is_empty()
            && rest[name.len()..].trim_start().starts_with('(')
            && body.matches("Scene.Play(").count() > calls(body, "Scene.Play").len()
        {
            players.push(name.to_owned());
        }
    }
    players
}

/// The scenes `text` plays by name, through any of `players`.
fn plays(text: &str, players: &[String]) -> Vec<String> {
    players.iter().flat_map(|p| calls(text, p)).collect()
}

/// The scenes the `MatchStart` handlers play.
pub fn opening(source: &str) -> Vec<String> {
    let players = players(source);
    handlers(source, "MatchStart")
        .into_iter()
        .flat_map(|body| plays(body, &players))
        .collect()
}

/// The first argument of every call to `function` in `text` that is a string literal, in
/// order (`calls(body, "Store.Get")`).
pub fn calls(text: &str, function: &str) -> Vec<String> {
    // A bare name (`play`) is not a field or method of something else (`x.play`).
    let bare = !function.contains('.');
    let mut found = Vec::new();
    for line in text.lines().map(code) {
        let mut rest = line;
        while let Some(at) = rest.find(function) {
            let before = rest[..at].chars().next_back();
            let after = &rest[at + function.len()..];
            rest = after;
            // `Get` is not the end of `GetAll`, nor `Store.Get` of `MyStore.Get`.
            if before.is_some_and(|c| is_word(c) || bare && (c == '.' || c == ':')) {
                continue;
            }
            let Some(args) = after.trim_start().strip_prefix('(') else {
                continue;
            };
            if let Some(text) = literal(args.trim_start()) {
                found.push(text.to_owned());
            }
        }
    }
    found
}

/// The string literal `text` starts with.
fn literal(text: &str) -> Option<&str> {
    let quote = text.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let inner = &text[1..];
    inner.find(quote).map(|end| &inner[..end])
}

/// `Unit.Get("<placement>")` at the start of `text`: the placement and what follows.
fn get_call(text: &str) -> Option<(&str, &str)> {
    let args = text.strip_prefix("Unit.Get(")?.trim_start();
    let id = literal(args)?;
    let rest = args[id.len() + 2..].trim_start().strip_prefix(')')?;
    Some((id, rest))
}

/// The unit `text` starts with, a handle's name or `Unit.Get("…")`: its placement and what
/// follows.
fn unit_at<'a>(text: &'a str, handles: &'a Handles) -> Option<(&'a str, &'a str)> {
    if let Some(found) = get_call(text) {
        return Some(found);
    }
    let name = identifier(text);
    let rest = &text[name.len()..];
    if name.is_empty() || rest.starts_with(['.', '[']) {
        return None;
    }
    handles.get(name).map(|id| (id, rest))
}

/// The unit `text` ends with, a handle's name or `Unit.Get("…")`.
fn unit_before(text: &str, handles: &Handles) -> Option<String> {
    let text = text.trim_end();
    if text.ends_with(')') {
        let at = text.rfind("Unit.Get(")?;
        let (id, rest) = get_call(&text[at..])?;
        return rest.is_empty().then(|| id.to_owned());
    }
    let start = text
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map(|(i, _)| i)?;
    // A field (`side.hero`) is no handle.
    if text[..start].ends_with(['.', ':']) {
        return None;
    }
    handles.get(&text[start..]).map(str::to_owned)
}

/// The unit a call of `Unit.<method>` that `text` starts with is about, by either
/// spelling: `UNIT:<method>(…` or `Unit.<method>(UNIT…`.
fn unit_call<'a>(text: &'a str, method: &str, handles: &'a Handles) -> Option<&'a str> {
    let text = text.trim_start();
    if let Some(args) = text
        .strip_prefix("Unit.")
        .and_then(|rest| rest.strip_prefix(method))
        .and_then(|rest| rest.strip_prefix('('))
    {
        return unit_at(args.trim_start(), handles).map(|(id, _)| id);
    }
    let (id, rest) = unit_at(text, handles)?;
    rest.strip_prefix(':')?
        .strip_prefix(method)?
        .starts_with('(')
        .then_some(id)
}

/// The placements of every call of `Unit.<method>` in `text`, by either spelling, in order
/// (`unit_calls(body, "Activate", &handles)`).
pub fn unit_calls(text: &str, method: &str, handles: &Handles) -> Vec<String> {
    let mut found = Vec::new();
    let method_call = format!(":{method}(");
    let function_call = format!("Unit.{method}(");
    for line in text.lines().map(code) {
        let mut on_line: Vec<(usize, String)> = Vec::new();
        for (at, _) in line.match_indices(&method_call) {
            if let Some(id) = unit_before(&line[..at], handles) {
                on_line.push((at, id));
            }
        }
        for (at, _) in line.match_indices(&function_call) {
            if line[..at].ends_with(|c: char| is_word(c) || c == '.') {
                continue;
            }
            let args = line[at + function_call.len()..].trim_start();
            if let Some((id, _)) = unit_at(args, handles) {
                on_line.push((at, id.to_owned()));
            }
        }
        on_line.sort_by_key(|(at, _)| *at);
        found.extend(on_line.into_iter().map(|(_, id)| id));
    }
    found
}

/// The placements `text` names, in order: its string literals and the handles it uses.
pub fn mentions(text: &str, handles: &Handles) -> Vec<String> {
    let mut found = Vec::new();
    for line in text.lines().map(code) {
        let mut rest = line;
        let mut before: Option<char> = None;
        while let Some(c) = rest.chars().next() {
            if c == '"' || c == '\'' {
                let Some(text) = literal(rest) else {
                    break;
                };
                found.push(text.to_owned());
                rest = &rest[text.len() + 2..];
                before = Some(c);
                continue;
            }
            let name = identifier(rest);
            if name.is_empty() {
                rest = &rest[c.len_utf8()..];
                before = Some(c);
                continue;
            }
            if !before.is_some_and(|b| b == '.' || b == ':')
                && let Some(id) = handles.get(name)
            {
                found.push(id.to_owned());
            }
            rest = &rest[name.len()..];
            before = name.chars().next_back();
        }
    }
    found
}

/// What the script stores and spawns in the lines that lead to each play of `scene`: the
/// lines before it in its block, nested ones included.
pub fn lead(source: &str, scene: &str) -> Lead {
    let handles = handles(source);
    let players = players(source);
    let all = lines(source);
    let lines: Vec<&str> = all.iter().map(|(_, line)| code(line)).collect();
    let mut lead = Lead::default();
    for (at, line) in lines.iter().enumerate() {
        if !plays(line, &players).iter().any(|s| s == scene) {
            continue;
        }
        let depth = indent(line);
        // A handler on one top-level line has no lines that lead to it.
        let leading = if depth == 0 { &[][..] } else { &lines[..at] };
        for before in leading.iter().rev() {
            if before.trim().is_empty() {
                continue;
            }
            if indent(before) < depth {
                // The block's condition: units it needs gone (`not UNIT:IsAlive()`), when
                // nothing else (`or`) could have met it.
                let condition = before.trim();
                if (condition.starts_with("if ") || condition.starts_with("elseif "))
                    && !condition.contains(" or ")
                {
                    for not in condition.split("not ").skip(1) {
                        if let Some(unit) = unit_call(not, "IsAlive", &handles) {
                            lead.gone(unit);
                        }
                    }
                }
                break;
            }
            let call = before.trim();
            if let Some(args) = call.strip_prefix("Store.Set(")
                && let Some(variable) = literal(args)
            {
                let value = args[variable.len() + 2..]
                    .trim_start()
                    .strip_prefix(',')
                    .and_then(|v| v.trim().strip_suffix(')'))
                    .and_then(|v| value(v, &handles));
                if let Some(value) = value {
                    lead.sets.insert(0, (variable.to_owned(), value));
                }
            }
            lead.spawns
                .splice(0..0, unit_calls(call, "Activate", &handles));
        }
        // A `UnitDied` handler for one unit plays it once that unit is gone.
        if let Some(header) = (0..=at)
            .rev()
            .find(|&i| indent(lines[i]) == 0 && !lines[i].trim().is_empty())
            && let Some(unit) = died(source, &all, header, &handles)
        {
            lead.gone(&unit);
        }
    }
    lead
}

/// The one unit whose death the handler headed by line `header` hears, when it is a
/// `UnitDied` handler filtered to one (`end, {units = {ASHKA}})`).
fn died(source: &str, lines: &[(usize, &str)], header: usize, handles: &Handles) -> Option<String> {
    if !handles_event(code(lines[header].1), "UnitDied") {
        return None;
    }
    let (_, closing) = block(source, lines, header);
    let (_, rest) = closing.split_once("units")?;
    let list = rest
        .trim_start()
        .strip_prefix('=')?
        .trim_start()
        .strip_prefix('{')?;
    let (list, _) = list.split_once('}')?;
    let [unit] = split(list)[..] else {
        return None;
    };
    let (id, rest) = unit_at(unit.trim(), handles)?;
    rest.trim().is_empty().then(|| id.to_owned())
}

/// A value written in Lua, when a preview can answer it.
fn value(text: &str, handles: &Handles) -> Option<Value> {
    let text = text.trim();
    Some(match text {
        "nil" => Value::Nil,
        "true" => Value::Boolean(true),
        "false" => Value::Boolean(false),
        "Match.GetTick()" => Value::Tick,
        _ if text.ends_with(')')
            && (text.starts_with("Unit.IsInRegion(") || text.contains(":IsInRegion(")) =>
        {
            Value::Met
        }
        _ => {
            if text.ends_with(')')
                && let Some(unit) = unit_call(text, "IsAlive", handles)
            {
                return Some(Value::Alive(unit.to_owned()));
            }
            if let Some(text) = literal(text) {
                return Some(Value::Text(text.to_owned()));
            }
            if let Ok(n) = text.parse::<i64>() {
                return Some(Value::Integer(n));
            }
            return text.parse::<f64>().ok().map(Value::Number);
        }
    })
}

/// The store keys the script sets from a unit's position: from locals it fills with
/// `UNIT:GetPosition()`, or with the payload's `e.x, e.y` in a `UnitDied` handler for one
/// unit. A later plain assignment (`x, y = …`, often a fallback in a branch) only binds a
/// local that holds no position yet.
pub fn position_variables(source: &str) -> Vec<PositionVariable> {
    let handles = handles(source);
    let all = lines(source);
    let mut locals: Vec<(String, String, usize)> = Vec::new();
    let mut found: Vec<PositionVariable> = Vec::new();
    // The unit the enclosing top-level `UnitDied` handler hears.
    let mut dead: Option<String> = None;
    for (i, (_, line)) in all.iter().enumerate() {
        let line = code(line);
        if indent(line) == 0 && !line.trim().is_empty() {
            dead = died(source, &all, i, &handles);
        }
        let line = line.trim();
        let declared = line.strip_prefix("local ");
        if let Some((names, values)) = declared.unwrap_or(line).split_once('=')
            && !values.starts_with('=')
        {
            let names: Vec<&str> = names.split(',').map(str::trim).collect();
            if names
                .iter()
                .all(|n| !n.is_empty() && identifier(n).len() == n.len())
            {
                let values = values.trim();
                let unit = (values.ends_with(')'))
                    .then(|| unit_call(values, "GetPosition", &handles))
                    .flatten();
                let parts = split(values);
                for (axis, name) in names.iter().enumerate() {
                    let bound = locals.iter().any(|(n, ..)| n == name);
                    let at = match unit {
                        Some(unit) => (axis < 2).then(|| (unit.to_owned(), axis)),
                        // `local x, y = e.x, e.y`.
                        None => dead.as_ref().and_then(|unit| {
                            let part = parts.get(axis)?.trim();
                            let field = part.strip_prefix(identifier(part))?;
                            let axis = [".x", ".y"].iter().position(|f| *f == field)?;
                            Some((unit.clone(), axis))
                        }),
                    };
                    if declared.is_none() && bound {
                        continue;
                    }
                    locals.retain(|(n, ..)| n != name);
                    if let Some((unit, axis)) = at {
                        locals.push(((*name).to_owned(), unit, axis));
                    }
                }
                continue;
            }
        }
        if let Some(args) = line.strip_prefix("Store.Set(")
            && let Some(variable) = literal(args)
            && let Some(name) = args[variable.len() + 2..]
                .trim_start()
                .strip_prefix(',')
                .and_then(|v| v.trim().strip_suffix(')'))
            && let Some((_, unit, axis)) = locals.iter().rev().find(|(n, ..)| n == name.trim())
            && !found
                .iter()
                .any(|p| p.variable == variable && p.unit == *unit)
        {
            found.push(PositionVariable {
                variable: variable.to_owned(),
                unit: unit.clone(),
                axis: *axis,
            });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCRIPT: &str = r#"
local GUIDE, HERO = Unit.Get("guide"), Unit.Get("hero")
local GATE = Unit.Get("gate") -- shut until the camp falls
local DOOR, WALL = Unit.Get("door"), Unit.Get("wall")
local CAMP, FIRE = Region.Get("camp"), Region.Get("fire")

local function play(name)
  Store.Set("ok", GUIDE:IsAlive())
  local x, y = HERO:GetPosition()
  Store.Set("hx", x)
  Store.Set("hy", y)
  Scene.Play(name)
end

Event.On(Enum.Event.MatchStart, function()
  Camera.FadeOut(0) -- black first
  play("opening")
end)

Event.On(Enum.Event.Tick, function()
  if not Store.Get("met") and HERO:IsInRegion(CAMP) and not GATE:IsAlive() then
    Store.Set("met", true)
    Store.Set("near", HERO:IsInRegion(FIRE))
    Store.Set("talk", nil)
    Store.Set("since", Match.GetTick())
    Store.Set("guide up", Unit.Get("guide"):IsAlive())
    DOOR:Activate()
    Unit.Activate(Unit.Get("lamp"))
    if Unit.IsAlive(GUIDE) then
      Store.Set("count", 2)
    end
    Scene.Play("meeting", {skippable = false})
  end
end)

Event.On(Enum.Event.UnitDied, function(e)
  local x, y = e.x, e.y
  if not Store.Get("seen") then
    x, y = HERO:GetPosition()
  end
  Store.Set("wx", x)
  Store.Set("wy", y)
  Store.Set("breached", true)
  Unit.Get("ram"):Activate()
  Scene.Play("breach")
end, {units = {WALL}})

function Scenes.opening()
  Unit.Say(HERO, "Here -- at last.", {speaker = "Hero"})
end

function Scenes.meeting()
  Scene.SetCinematic(true)
  if Store.Get("ok") then
    GUIDE:IssueMove(Store.Get("hx") + 2, 10)
  end
  Unit.Get("stranger"):Activate()
  Unit.Say(Unit.Get("stranger"), "Who goes there?", {speaker = "Stranger"})
  Objective.Complete("reach")
end

Scenes.breach = function()
  Unit.Say(GUIDE, "The wall is down.")
end
"#;

    #[test]
    fn reads_scenes_and_bodies() {
        let handles = handles(SCRIPT);
        assert_eq!(scenes(SCRIPT), ["opening", "meeting", "breach"]);
        assert_eq!(opening(SCRIPT), ["opening"]);
        let meeting = scene(SCRIPT, "meeting").unwrap();
        assert!(meeting.contains("Who goes there?"));
        assert!(!meeting.contains("function"));
        assert_eq!(calls(meeting, "Store.Get"), ["ok", "hx"]);
        assert_eq!(calls(meeting, "Objective.Complete"), ["reach"]);
        assert_eq!(unit_calls(meeting, "Activate", &handles), ["stranger"]);
        assert!(mentions(meeting, &handles).iter().any(|l| l == "guide"));
        // A comment marker inside a string is text; a handle names its placement.
        let opening = scene(SCRIPT, "opening").unwrap();
        assert_eq!(
            mentions(opening, &handles),
            ["hero", "Here -- at last.", "Hero"]
        );
        assert!(
            scene(SCRIPT, "breach")
                .unwrap()
                .contains("The wall is down.")
        );
    }

    #[test]
    fn reads_what_leads_to_a_scene() {
        let lead = lead(SCRIPT, "meeting");
        assert_eq!(
            lead.sets,
            [
                ("met".to_owned(), Value::Boolean(true)),
                ("near".to_owned(), Value::Met),
                ("talk".to_owned(), Value::Nil),
                ("since".to_owned(), Value::Tick),
                ("guide up".to_owned(), Value::Alive("guide".into())),
                ("count".to_owned(), Value::Integer(2)),
            ]
        );
        assert_eq!(lead.spawns, ["door", "lamp"]);
        assert_eq!(lead.gone, ["gate"]);
        let breach = super::lead(SCRIPT, "breach");
        assert_eq!(breach.sets, [("breached".to_owned(), Value::Boolean(true))]);
        assert_eq!(breach.spawns, ["ram"]);
        assert_eq!(breach.gone, ["wall"]);
        assert_eq!(
            position_variables(SCRIPT),
            [
                PositionVariable {
                    variable: "hx".into(),
                    unit: "hero".into(),
                    axis: 0
                },
                PositionVariable {
                    variable: "hy".into(),
                    unit: "hero".into(),
                    axis: 1
                },
                PositionVariable {
                    variable: "wx".into(),
                    unit: "wall".into(),
                    axis: 0
                },
                PositionVariable {
                    variable: "wy".into(),
                    unit: "wall".into(),
                    axis: 1
                },
            ]
        );
    }

    #[test]
    fn binds_handles_at_the_top_level() {
        let script = r#"
local A, B = Unit.Get("a"), Unit.Get('b') -- two at once
local P1, LEADER, CAMP = Player.Get(1), Unit.Get("leader"), Region.Get("camp")
SCOUT = Unit.Get("scout")
local SIDES = {{hero = Unit.Get("west.hero")}}
local function f()
  local INNER = Unit.Get("inner")
  A:Activate() Unit.Activate(B) SIDES[1].hero:Activate() INNER:Activate() P1:Activate()
  Unit.Activate(LEADER) SCOUT:Activate() Unit.Get("c"):Activate()
end
"#;
        let handles = handles(script);
        assert_eq!(
            unit_calls(script, "Activate", &handles),
            ["a", "b", "leader", "scout", "c"]
        );
        assert_eq!(handles.get("CAMP"), None);
        assert_eq!(handles.get("INNER"), None);
        assert_eq!(handles.get("SIDES"), None);
    }

    #[test]
    fn reads_scene_tables_and_one_line_handlers() {
        let script = r#"
Event.On(Enum.Event.MatchStart, function() Scene.Play("walk") end)
Event.On(Enum.Event.MatchStartLater, function() Scene.Play("never") end)

Scenes = {
  walk = function()
    Scene.Wait(1)
  end,
  talk = function()
    Unit.Say(Unit.Get("hero"), "Hello.")
  end,
}
"#;
        assert_eq!(scenes(script), ["walk", "talk"]);
        assert_eq!(opening(script), ["walk"]);
        let talk = scene(script, "talk").unwrap();
        assert!(talk.contains("Hello.") && !talk.contains("Wait"));
    }
}
