//! The Lua sandbox of map scripts (docs/scripting.md, D202): vendored Lua 5.4 through mlua,
//! a fresh state per run.
//!
//! Scripts reach the core language, `ipairs`, `select`, `type`, `tostring`, `tonumber`,
//! `error`, `assert`, `rawequal`, `string`, `table` and `math` without its random numbers,
//! the API's namespaces (`Unit`, `Player`, `Timer`, …, from [`super::spec`]), `Enum` and
//! the `Scenes` table they fill: no filesystem, clock, randomness, metatables, coroutines,
//! `pcall` or `pairs`/`next`. Tables crossing to the API arrive with their named entries
//! sorted, so the order they were built in never shows; Lua's string-hash seed only
//! affects iteration order, which is therefore unobservable. Every run is bounded by an
//! instruction count (deterministic: it counts VM instructions, never time) and a string
//! size.
//!
//! `require("name")` loads a script library (D205): `scripts/<name>.lua` of a package,
//! folders joined with `.`, run once per run in the script's environment.
//!
//! A run: the script's top level (where it registers its handlers with `Event.On`), then
//! the run's events dispatched to their handlers in order, then the scene in play.

use super::hook;
use mlua::{
    AnyUserData, Lua, LuaOptions, MetaMethod, MultiValue, StdLib, Table, UserData, UserDataMethods,
    Value, chunk::ChunkMode,
};
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};

/// VM instructions per run, top-level chunk included.
/// The limit is spelled out in `hook.rs`'s message too.
pub const INSTRUCTION_LIMIT: u32 = 1_000_000;
/// Bytes in any string held by the running function.
pub const STRING_LIMIT: usize = 65_536;
/// Script length in UTF-16 code units, as maps measure it.
pub const SCRIPT_LIMIT: usize = 64_000;
/// The chunk name: errors read `[string "mission.lua"]:3: …`.
const CHUNK: &str = "mission.lua";
/// Entries a table crossing to the API may hold, nested ones included.
pub const TABLE_LIMIT: usize = 256;
/// How deep tables crossing to the API may nest.
pub const DEPTH_LIMIT: usize = 4;
/// Handlers a script may register.
pub const HANDLER_LIMIT: usize = 64;

/// What a handle names (docs/scripting.md "Handles").
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Kind {
    Unit,
    Player,
    Team,
    Region,
    Timer,
    Node,
    Doodad,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Unit => "Unit",
            Kind::Player => "Player",
            Kind::Team => "Team",
            Kind::Region => "Region",
            Kind::Timer => "Timer",
            Kind::Node => "Node",
            Kind::Doodad => "Doodad",
        }
    }

    /// The namespace whose functions are a handle's methods.
    pub fn namespace(self) -> &'static str {
        match self {
            Kind::Node => "UI",
            other => other.name(),
        }
    }

    pub const ALL: [Kind; 7] = [
        Kind::Unit,
        Kind::Player,
        Kind::Team,
        Kind::Region,
        Kind::Timer,
        Kind::Node,
        Kind::Doodad,
    ];
}

/// A typed handle: a kind and the key that names it (a unit's script name, a player's
/// number, a region's id, a timer's name, `<player>:<path>` for a node).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Handle {
    pub kind: Kind,
    pub key: String,
}

impl Handle {
    pub fn new(kind: Kind, key: impl Into<String>) -> Self {
        Self {
            kind,
            key: key.into(),
        }
    }
}

/// A value crossing the sandbox boundary. Scripts and the API exchange only these.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Scalar {
    Nil,
    Boolean(bool),
    Integer(i64),
    Number(f64),
    String(String),
    Handle(Handle),
    /// A sequence (`{a, b, c}`).
    List(Vec<Scalar>),
    /// Named fields (`{side = "left"}`), sorted by name.
    Table(Vec<(String, Scalar)>),
}

impl Scalar {
    /// A number for a script: integral values become Lua integers, so `"x" .. n` reads
    /// `x3`, not `x3.0`.
    pub fn number(value: f64) -> Self {
        if value.fract() == 0.0 && value.abs() < 9.007_199_254_740_992e15 {
            Self::Integer(value as i64)
        } else {
            Self::Number(value)
        }
    }

    pub fn is_nil(&self) -> bool {
        matches!(self, Self::Nil)
    }

    /// A named field of a table (nil when absent or not a table).
    pub fn field(&self, name: &str) -> &Scalar {
        match self {
            Scalar::Table(entries) => entries
                .iter()
                .find(|(k, _)| k == name)
                .map_or(&Scalar::Nil, |(_, v)| v),
            _ => &Scalar::Nil,
        }
    }

    /// A table of named fields, sorted.
    pub fn table(mut entries: Vec<(String, Scalar)>) -> Self {
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        Scalar::Table(entries)
    }
}

/// The result of a successful run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ran {
    /// VM instructions executed, top-level chunk included.
    pub instructions: u32,
    /// The scene the host asked for: `Some(true)` when its function returned, `Some(false)`
    /// when a wait ended the run first.
    pub scene: Option<bool>,
}

/// What a host error must read for the sandbox to treat it as a scene's wait, not a
/// failure: the scene's function stops there and the run succeeds.
pub const SUSPEND: &str = "\u{1}scene waits";

/// The API's side of the sandbox.
pub trait Host {
    /// A call of `Namespace.Function` with its arguments.
    fn call(&mut self, name: &'static str, args: Vec<Scalar>) -> Result<Vec<Scalar>, String>;

    /// Whether a function only reads (allowed at the top level).
    fn query(&self, name: &str) -> bool;

    /// The handlers the script's top level registered, each its event and filter, told
    /// before [`Host::events`] (so the host makes only the events someone hears).
    fn listening(&mut self, _handlers: &[(String, Scalar)]) {}

    /// The run's events, in order: each its name (`UnitDied`) and payload table.
    fn events(&mut self) -> Vec<(String, Scalar)> {
        Vec::new()
    }

    /// The function of the script's `Scenes` table to call after the events.
    fn scene(&mut self) -> Option<String> {
        None
    }
}

/// The API's shape: its namespaces' functions (qualified `Namespace.Function`) and the
/// `Enum` table's values.
pub struct Shape<'a> {
    pub functions: &'a [&'static str],
    pub enums: &'a [(&'static str, &'static [&'static str])],
}

/// A handle in Lua: userdata, one object per handle within a run (so `==` and table keys
/// work), with its namespace's functions as methods.
#[derive(Debug)]
struct HandleData(Handle);

impl UserData for HandleData {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| {
            Ok(match other {
                Value::UserData(ud) => ud
                    .borrow::<HandleData>()
                    .map(|o| o.0 == this.0)
                    .unwrap_or(false),
                _ => false,
            })
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| {
            Ok(format!("{}({})", this.0.kind.name(), this.0.key))
        });
        methods.add_meta_method(MetaMethod::Index, |lua, this, key: String| {
            let table: Table =
                lua.named_registry_value(&format!("methods.{}", this.0.kind.name()))?;
            match table.raw_get::<Value>(key.as_str())? {
                Value::Nil => Err(mlua::Error::runtime(format!(
                    "{} has no method {key}",
                    this.0.kind.name()
                ))),
                found => Ok(found),
            }
        });
    }
}

/// A handler registered with `Event.On`.
struct Handler {
    event: String,
    function: mlua::Function,
    filter: Scalar,
}

/// Script libraries by module name (D205): what `require` loads.
pub type Libraries = std::collections::BTreeMap<String, String>;

/// Runs a map script once: its top level, the run's events and the scene the host names.
/// `require` loads from `libraries`.
pub fn execute(
    source: &str,
    libraries: &Libraries,
    shape: &Shape,
    host: &mut dyn Host,
) -> Result<Ran, String> {
    let lua = state().map_err(|e| message(&e))?;
    hook::install(&lua).map_err(|e| message(&e))?;
    let active = Cell::new(false);
    let suspended = Cell::new(false);
    let failure = RefCell::new(None::<String>);
    let host = RefCell::new(host);
    let handlers = RefCell::new(Vec::<Handler>::new());
    let mut scene = None;
    let result = lua.scope(|scope| {
        let globals = environment(&lua)?;
        lua.set_named_registry_value("handles", lua.create_table()?)?;
        // Namespaces, and each handle kind's methods (its namespace's functions).
        let mut namespaces: Vec<(&str, Table)> = Vec::new();
        for &qualified in shape.functions {
            let (ns, name) = qualified.split_once('.').expect("Namespace.Function");
            let (active, suspended, failure, host) = (&active, &suspended, &failure, &host);
            let function = scope.create_function(move |lua, args: MultiValue| {
                let outcome = if active.get() || host.borrow().query(qualified) {
                    args.into_iter()
                        .map(|v| scalar(v, 0))
                        .collect::<Result<Vec<_>, _>>()
                        .and_then(|args| host.borrow_mut().call(qualified, args))
                } else {
                    Err(format!(
                        "{qualified} changes the match: call it from a handler or a scene, not the script's top level"
                    ))
                };
                match outcome {
                    Ok(values) => values
                        .into_iter()
                        .map(|v| value(lua, v))
                        .collect::<mlua::Result<MultiValue>>(),
                    // Nothing in the sandbox can catch an error, so this one unwinds the
                    // scene's function straight back to the host.
                    Err(reason) if reason == SUSPEND => {
                        suspended.set(true);
                        Err(mlua::Error::runtime("scene waits"))
                    }
                    Err(reason) => {
                        let reason = format!("{}{reason}", location(lua));
                        *failure.borrow_mut() = Some(reason.clone());
                        Err(mlua::Error::runtime(reason))
                    }
                }
            })?;
            let table = match namespaces.iter().find(|(n, _)| *n == ns) {
                Some((_, t)) => t.clone(),
                None => {
                    let t = lua.create_table()?;
                    namespaces.push((ns, t.clone()));
                    t
                }
            };
            table.raw_set(name, function)?;
        }
        // `Event.On` and `Event.Off` live here: handlers are Lua functions.
        let event = match namespaces.iter().find(|(n, _)| *n == "Event") {
            Some((_, t)) => t.clone(),
            None => {
                let t = lua.create_table()?;
                namespaces.push(("Event", t.clone()));
                t
            }
        };
        {
            let handlers = &handlers;
            let active = &active;
            let declared: Vec<&str> = shape
                .enums
                .iter()
                .find(|(n, _)| *n == "Event")
                .map(|(_, v)| v.to_vec())
                .unwrap_or_default();
            let on = scope.create_function(
                move |lua, (name, function, filter): (Value, Value, Value)| {
                    let Value::Function(function) = function else {
                        return Err(mlua::Error::runtime(format!(
                            "{}Event.On takes the handler function second",
                            location(lua)
                        )));
                    };
                    if active.get() {
                        return Err(mlua::Error::runtime(format!(
                            "{}Event.On belongs at the script's top level",
                            location(lua)
                        )));
                    }
                    let known = match &name {
                        Value::String(n) => n.to_str().is_ok_and(|n| declared.contains(&&*n)),
                        _ => false,
                    };
                    let Value::String(name) = name.clone() else {
                        return Err(mlua::Error::runtime(format!(
                            "{}Event.On takes an event (Enum.Event.*)",
                            location(lua)
                        )));
                    };
                    if !known {
                        return Err(mlua::Error::runtime(format!(
                            "{}Event.On: no event {} (Enum.Event lists them)",
                            location(lua),
                            name.to_string_lossy()
                        )));
                    }
                    let filter = scalar(filter, 0).map_err(mlua::Error::runtime)?;
                    if !matches!(filter, Scalar::Nil | Scalar::Table(_)) {
                        return Err(mlua::Error::runtime(format!(
                            "{}Event.On's filter is a table of named fields",
                            location(lua)
                        )));
                    }
                    let mut list = handlers.borrow_mut();
                    if list.len() >= HANDLER_LIMIT {
                        return Err(mlua::Error::runtime(format!(
                            "A script registers at most {HANDLER_LIMIT} handlers"
                        )));
                    }
                    list.push(Handler {
                        event: name.to_str()?.to_string(),
                        function,
                        filter,
                    });
                    Ok(())
                },
            )?;
            event.raw_set("On", on)?;
        }
        for (ns, table) in &namespaces {
            globals.raw_set(*ns, table.clone())?;
        }
        for kind in Kind::ALL {
            let methods = namespaces
                .iter()
                .find(|(n, _)| *n == kind.namespace())
                .map(|(_, t)| t.clone())
                .unwrap_or(lua.create_table()?);
            lua.set_named_registry_value(&format!("methods.{}", kind.name()), methods)?;
        }
        // `Enum.<Name>.<Value>` is the value's own name.
        let enums = lua.create_table()?;
        for (name, values) in shape.enums {
            let table = lua.create_table()?;
            for &v in *values {
                table.raw_set(v, v)?;
            }
            enums.raw_set(*name, table)?;
        }
        globals.raw_set("Enum", enums)?;
        globals.raw_set("Scenes", lua.create_table()?)?;
        let loaded = lua.create_table()?;
        let env = globals.clone();
        let require = scope.create_function(move |lua, name: Value| {
            required(lua, &env, &loaded, libraries, name)
        })?;
        globals.raw_set("require", require)?;
        load(&lua, source, globals.clone())?.call::<()>(())?;
        // The run's events, each to its handlers in the order they were registered.
        let heard: Vec<(String, Scalar)> = handlers
            .borrow()
            .iter()
            .map(|h| (h.event.clone(), h.filter.clone()))
            .collect();
        host.borrow_mut().listening(&heard);
        let events = host.borrow_mut().events();
        active.set(true);
        for (name, payload) in events {
            for handler in handlers.borrow().iter().filter(|h| h.event == name) {
                if !matches(&handler.filter, &payload).map_err(mlua::Error::runtime)? {
                    continue;
                }
                let arg = value(&lua, payload.clone())?;
                handler.function.call::<()>(arg)?;
            }
        }
        let Some(name) = host.borrow_mut().scene() else {
            return Ok(());
        };
        let function = match globals.raw_get::<Value>("Scenes")? {
            Value::Table(scenes) => scenes.raw_get::<Value>(name.as_str())?,
            _ => Value::Nil,
        };
        let Value::Function(function) = function else {
            return Err(mlua::Error::runtime(format!(
                "Scenes.{name} must be a function"
            )));
        };
        match function.call::<()>(()) {
            Ok(()) => scene = Some(true),
            Err(_) if suspended.get() => scene = Some(false),
            Err(error) => return Err(error),
        }
        Ok(())
    });
    match result {
        Ok(()) => Ok(Ran {
            instructions: hook::instructions(&lua),
            scene,
        }),
        // An API refusal is reported as the API phrased it, not as mlua wrapped it.
        Err(error) => Err(failure.into_inner().unwrap_or_else(|| message(&error))),
    }
}

/// Whether an event's payload passes a handler's filter: each named field of the filter
/// matches the payload's field of the singular name (`owners` → `owner`, `heroes` →
/// `hero`): one of a list, or equal to a value.
pub fn matches(filter: &Scalar, payload: &Scalar) -> Result<bool, String> {
    let Scalar::Table(entries) = filter else {
        return Ok(true);
    };
    for (key, wanted) in entries {
        let field = singular(key);
        let Scalar::Table(fields) = payload else {
            return Ok(false);
        };
        let Some((_, got)) = fields.iter().find(|(k, _)| k == &field) else {
            return Err(format!("This event has no {field} to filter by ({key})"));
        };
        let ok = match wanted {
            Scalar::List(items) => items.iter().any(|w| w == got),
            other => other == got,
        };
        if !ok {
            return Ok(false);
        }
    }
    Ok(true)
}

fn singular(key: &str) -> String {
    match key {
        "heroes" => "hero".into(),
        _ => key.strip_suffix('s').unwrap_or(key).to_string(),
    }
}

/// Compiles `source` without running it: syntax errors and size limits, as map loading
/// checks them.
pub fn validate(source: &str) -> Result<(), String> {
    let length = source.encode_utf16().count();
    if length == 0 || length > SCRIPT_LIMIT {
        return Err(format!("Map script must be 1 to {SCRIPT_LIMIT} characters"));
    }
    let lua = state().map_err(|e| message(&e))?;
    let globals = environment(&lua).map_err(|e| message(&e))?;
    load(&lua, source, globals)
        .map(drop)
        .map_err(|e| message(&e))
}

/// The names of the functions the script's top level puts in its `Scenes` table, sorted:
/// what `Scene.Play` can start (the mission check plays each one). Nothing of the match is
/// here: every function answers a stand-in, so a top level that keeps handles and
/// registers handlers still loads.
pub fn scene_names(
    source: &str,
    libraries: &Libraries,
    shape: &Shape,
) -> Result<Vec<String>, String> {
    let lua = state().map_err(|e| message(&e))?;
    hook::install(&lua).map_err(|e| message(&e))?;
    let mut names = (|| -> mlua::Result<Vec<String>> {
        let globals = environment(&lua)?;
        let mut namespaces: Vec<&str> = shape
            .functions
            .iter()
            .filter_map(|f| f.split_once('.').map(|(n, _)| n))
            .collect();
        namespaces.push("Event");
        namespaces.sort_unstable();
        namespaces.dedup();
        // Every function answers a stand-in whose methods answer it again, so a top level
        // that keeps handles (`local Q = Unit.Get("queen")`, `R:GetCenter()`) loads.
        let stand_in = lua.create_table()?;
        let meta = lua.create_table()?;
        stand_in.set_metatable(Some(meta.clone()))?;
        let answer = stand_in.clone();
        let noop = lua.create_function(move |_, _: MultiValue| Ok(answer.clone()))?;
        let index = lua.create_function({
            let noop = noop.clone();
            move |_, _: MultiValue| Ok(noop.clone())
        })?;
        meta.raw_set("__index", index)?;
        meta.raw_set("__call", noop.clone())?;
        let mut tables: Vec<(&str, Table)> = Vec::new();
        for ns in namespaces {
            let t = lua.create_table()?;
            globals.raw_set(ns, t.clone())?;
            tables.push((ns, t));
        }
        for &qualified in shape.functions {
            let (ns, name) = qualified.split_once('.').expect("Namespace.Function");
            if let Some((_, t)) = tables.iter().find(|(n, _)| *n == ns) {
                t.raw_set(name, noop.clone())?;
            }
        }
        if let Some((_, t)) = tables.iter().find(|(n, _)| *n == "Event") {
            t.raw_set("On", noop.clone())?;
        }
        let enums = lua.create_table()?;
        for (name, values) in shape.enums {
            let table = lua.create_table()?;
            for &v in *values {
                table.raw_set(v, v)?;
            }
            enums.raw_set(*name, table)?;
        }
        globals.raw_set("Enum", enums)?;
        let scenes = lua.create_table()?;
        globals.raw_set("Scenes", scenes.clone())?;
        let loaded = lua.create_table()?;
        let env = globals.clone();
        let libraries = libraries.clone();
        let require = lua.create_function(move |lua, name: Value| {
            required(lua, &env, &loaded, &libraries, name)
        })?;
        globals.raw_set("require", require)?;
        load(&lua, source, globals)?.call::<()>(())?;
        let mut names = Vec::new();
        for pair in scenes.pairs::<Value, Value>() {
            if let (Value::String(name), Value::Function(_)) = pair? {
                names.push(name.to_str()?.to_string());
            }
        }
        Ok(names)
    })()
    .map_err(|e| message(&e))?;
    names.sort();
    Ok(names)
}

fn state() -> mlua::Result<Lua> {
    Lua::new_with(
        StdLib::MATH | StdLib::STRING | StdLib::TABLE,
        LuaOptions::default(),
    )
}

/// The functions of the base library a script may call, all deterministic.
const BASE: [&str; 8] = [
    "assert", "error", "ipairs", "select", "tonumber", "tostring", "type", "rawequal",
];

/// A script's global environment: [`BASE`] and copies of `string`, `table` and `math`
/// without `random` and `randomseed`; nothing else of the real globals.
fn environment(lua: &Lua) -> mlua::Result<Table> {
    let real = lua.globals();
    let env = lua.create_table()?;
    for name in BASE {
        env.raw_set(name, real.raw_get::<Value>(name)?)?;
    }
    for library in ["string", "table", "math"] {
        let source: Table = real.raw_get(library)?;
        let copy = lua.create_table()?;
        for pair in source.pairs::<Value, Value>() {
            let (key, value) = pair?;
            copy.raw_set(key, value)?;
        }
        if library == "math" {
            copy.raw_set("random", Value::Nil)?;
            copy.raw_set("randomseed", Value::Nil)?;
        }
        env.raw_set(library, copy)?;
    }
    Ok(env)
}

/// `require(name)` (D205): library `name` runs once per run, in the script's environment,
/// and what it returns (true when nothing) is kept for every later `require` of it.
fn required(
    lua: &Lua,
    globals: &Table,
    loaded: &Table,
    libraries: &Libraries,
    name: Value,
) -> mlua::Result<Value> {
    let Value::String(name) = name else {
        return Err(mlua::Error::runtime(format!(
            "{}require takes a library's name",
            location(lua)
        )));
    };
    let name = name.to_str()?.to_string();
    match loaded.raw_get::<Value>(name.as_str())? {
        Value::Nil => {}
        // Still running its own top level: it requires itself through another library.
        Value::LightUserData(_) => {
            return Err(mlua::Error::runtime(format!(
                "{}require: library {name} requires itself",
                location(lua)
            )));
        }
        value => return Ok(value),
    }
    let Some(source) = libraries.get(&name) else {
        return Err(mlua::Error::runtime(format!(
            "{}require: no library {name} (scripts/{}.lua in a package)",
            location(lua),
            name.replace('.', "/")
        )));
    };
    loaded.raw_set(
        name.as_str(),
        Value::LightUserData(mlua::LightUserData(std::ptr::null_mut())),
    )?;
    let chunk = library_chunk(&name);
    let value = load_named(lua, source, &chunk, globals.clone())?.call::<Value>(())?;
    let value = if value.is_nil() {
        Value::Boolean(true)
    } else {
        value
    };
    loaded.raw_set(name.as_str(), value.clone())?;
    Ok(value)
}

/// A library's chunk name: errors read `[string "scripts/lanes/waves.lua"]:3: …`.
fn library_chunk(name: &str) -> String {
    format!("scripts/{}.lua", name.replace('.', "/"))
}

/// Compiles library `name` without running it, as [`validate`] does a map's script.
pub fn validate_library(name: &str, source: &str) -> Result<(), String> {
    let length = source.encode_utf16().count();
    if length == 0 || length > SCRIPT_LIMIT {
        return Err(format!(
            "Script library must be 1 to {SCRIPT_LIMIT} characters"
        ));
    }
    let lua = state().map_err(|e| message(&e))?;
    let globals = environment(&lua).map_err(|e| message(&e))?;
    load_named(&lua, source, &library_chunk(name), globals)
        .map(drop)
        .map_err(|e| message(&e))
}

/// Text chunks only: precompiled bytecode is refused.
fn load(lua: &Lua, source: &str, globals: Table) -> mlua::Result<mlua::Function> {
    load_named(lua, source, CHUNK, globals)
}

fn load_named(
    lua: &Lua,
    source: &str,
    chunk: &str,
    globals: Table,
) -> mlua::Result<mlua::Function> {
    lua.load(source)
        .set_name(chunk)
        .set_mode(ChunkMode::Text)
        .set_environment(globals)
        .into_function()
}

fn utf8(s: &mlua::LuaString) -> Result<String, String> {
    s.to_str()
        .map(|s| s.to_string())
        .map_err(|_| "Script strings must be valid UTF-8".to_string())
}

/// A Lua value as the API takes it: tables become lists (keys 1..n) or named fields
/// (sorted), nested at most [`DEPTH_LIMIT`] deep.
fn scalar(value: Value, depth: usize) -> Result<Scalar, String> {
    Ok(match value {
        Value::Table(table) => {
            if depth >= DEPTH_LIMIT {
                return Err(format!("Tables nest at most {DEPTH_LIMIT} deep"));
            }
            let mut named = Vec::new();
            let mut indexed: Vec<(i64, Scalar)> = Vec::new();
            for pair in table.pairs::<Value, Value>() {
                let (key, entry) = pair.map_err(|e| message(&e))?;
                let entry = scalar(entry, depth + 1)?;
                match key {
                    Value::String(key) => named.push((utf8(&key)?, entry)),
                    Value::Integer(i) => indexed.push((i, entry)),
                    _ => return Err("Table keys are names or positions 1, 2, 3, …".into()),
                }
                if named.len() + indexed.len() > TABLE_LIMIT {
                    return Err(format!("Tables hold at most {TABLE_LIMIT} entries"));
                }
            }
            match (named.is_empty(), indexed.is_empty()) {
                (true, false) => {
                    indexed.sort_by_key(|(i, _)| *i);
                    if indexed
                        .iter()
                        .enumerate()
                        .any(|(n, (i, _))| *i != n as i64 + 1)
                    {
                        return Err("A list's positions run 1, 2, 3, … without gaps".into());
                    }
                    Scalar::List(indexed.into_iter().map(|(_, v)| v).collect())
                }
                (false, true) | (true, true) => Scalar::table(named),
                (false, false) => {
                    return Err("A table is either a list or named fields, not both".into());
                }
            }
        }
        Value::Nil => Scalar::Nil,
        Value::Boolean(b) => Scalar::Boolean(b),
        Value::Integer(i) => Scalar::Integer(i),
        Value::Number(n) => Scalar::Number(n),
        Value::String(s) => Scalar::String(utf8(&s)?),
        Value::UserData(ud) => match ud.borrow::<HandleData>() {
            Ok(h) => Scalar::Handle(h.0.clone()),
            Err(_) => return Err("Unknown value".into()),
        },
        _ => {
            return Err(
                "The API takes nil, booleans, numbers, strings, handles and tables of them".into(),
            );
        }
    })
}

/// A value for the script: handles are interned per run, so the same handle is the same
/// object.
fn value(lua: &Lua, scalar: Scalar) -> mlua::Result<Value> {
    Ok(match scalar {
        Scalar::Nil => Value::Nil,
        Scalar::Boolean(b) => Value::Boolean(b),
        Scalar::Integer(i) => Value::Integer(i),
        Scalar::Number(n) => Value::Number(n),
        Scalar::String(s) => Value::String(lua.create_string(s)?),
        Scalar::Handle(h) => {
            let handles: Table = lua.named_registry_value("handles")?;
            let key = format!("{}:{}", h.kind.name(), h.key);
            match handles.raw_get::<Value>(key.as_str())? {
                Value::UserData(ud) => Value::UserData(ud),
                _ => {
                    let ud: AnyUserData = lua.create_userdata(HandleData(h))?;
                    handles.raw_set(key, ud.clone())?;
                    Value::UserData(ud)
                }
            }
        }
        Scalar::List(items) => {
            let table = lua.create_table()?;
            for (i, item) in items.into_iter().enumerate() {
                table.raw_set(i + 1, value(lua, item)?)?;
            }
            Value::Table(table)
        }
        Scalar::Table(entries) => {
            let table = lua.create_table()?;
            for (key, entry) in entries {
                table.raw_set(key, value(lua, entry)?)?;
            }
            Value::Table(table)
        }
    })
}

/// Lua's `luaL_where(L, 1)` from inside an API function: the calling script line.
fn location(lua: &Lua) -> String {
    lua.inspect_stack(1, |debug| {
        let line = debug.current_line()?;
        let source = debug.source().short_src?.into_owned();
        Some(format!("{source}:{line}: "))
    })
    .flatten()
    .unwrap_or_default()
}

/// The script-facing text of an error, without mlua's traceback.
fn message(error: &mlua::Error) -> String {
    let text = match error {
        mlua::Error::RuntimeError(text) | mlua::Error::MemoryError(text) => text.clone(),
        mlua::Error::SyntaxError { message, .. } => message.clone(),
        mlua::Error::CallbackError { cause, .. } => return message(cause),
        mlua::Error::WithContext { cause, .. } => return message(cause),
        other => other.to_string(),
    };
    match text.find("\nstack traceback:") {
        Some(end) => text[..end].to_string(),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Echo {
        calls: Vec<(String, Vec<Scalar>)>,
        events: Vec<(String, Scalar)>,
    }

    impl Host for Echo {
        fn call(&mut self, name: &'static str, args: Vec<Scalar>) -> Result<Vec<Scalar>, String> {
            self.calls.push((name.to_string(), args.clone()));
            match name {
                "Unit.Get" => Ok(vec![Scalar::Handle(Handle::new(Kind::Unit, "hero"))]),
                _ => Ok(args),
            }
        }
        fn query(&self, name: &str) -> bool {
            name == "Unit.Get"
        }
        fn events(&mut self) -> Vec<(String, Scalar)> {
            std::mem::take(&mut self.events)
        }
    }

    const SHAPE: Shape = Shape {
        functions: &["Test.Echo", "Unit.Get", "Unit.GetHealth"],
        enums: &[("Event", &["MatchStart", "UnitDied"])],
    };

    type Calls = Vec<(String, Vec<Scalar>)>;

    fn run(source: &str, events: Vec<(String, Scalar)>) -> (Result<Ran, String>, Calls) {
        run_with(source, &Libraries::new(), events)
    }

    fn run_with(
        source: &str,
        libraries: &Libraries,
        events: Vec<(String, Scalar)>,
    ) -> (Result<Ran, String>, Calls) {
        let mut host = Echo {
            calls: Vec::new(),
            events,
        };
        let result = execute(source, libraries, &SHAPE, &mut host);
        (result, host.calls)
    }

    #[test]
    fn libraries_load_once_and_name_their_errors() {
        let libraries: Libraries = [
            (
                "lanes.count".to_string(),
                "Loads = (Loads or 0) + 1\nlocal M = {}\nfunction M.Twice(n) return n * 2 end\nreturn M"
                    .to_string(),
            ),
            ("quiet".to_string(), "local x = 1".to_string()),
            ("loop.a".to_string(), "require('loop.b')".to_string()),
            ("loop.b".to_string(), "require('loop.a')".to_string()),
            ("broken".to_string(), "\nmissing()".to_string()),
        ]
        .into_iter()
        .collect();
        let (result, calls) = run_with(
            "local C = require('lanes.count')\nlocal D = require('lanes.count')\n\
             Event.On(Enum.Event.MatchStart, function() Test.Echo(C.Twice(4), rawequal(C, D), Loads, require('quiet')) end)",
            &libraries,
            start(),
        );
        result.unwrap();
        assert_eq!(
            calls[0].1,
            vec![
                Scalar::number(8.0),
                Scalar::Boolean(true),
                Scalar::number(1.0),
                Scalar::Boolean(true)
            ]
        );
        let error = |source: &str| run_with(source, &libraries, start()).0.unwrap_err();
        assert!(error("require('loop.a')").contains("library loop.a requires itself"));
        assert!(error("require('nowhere')").contains("no library nowhere (scripts/nowhere.lua"));
        assert!(error("require('broken')").starts_with("[string \"scripts/broken.lua\"]:2:"));
    }

    fn start() -> Vec<(String, Scalar)> {
        vec![("MatchStart".into(), Scalar::Table(vec![]))]
    }

    #[test]
    fn only_the_deterministic_library_is_reachable() {
        for name in [
            "print",
            "pairs",
            "next",
            "pcall",
            "load",
            "setmetatable",
            "getmetatable",
            "rawget",
            "os",
            "io",
            "debug",
            "coroutine",
            "utf8",
            "package",
            "_G",
            "math.random",
            "math.randomseed",
        ] {
            let (result, calls) = run(
                &format!(
                    "Event.On(Enum.Event.MatchStart, function() Test.Echo({name} == nil) end)"
                ),
                start(),
            );
            result.unwrap();
            assert_eq!(
                calls,
                [("Test.Echo".to_string(), vec![Scalar::Boolean(true)])],
                "{name}"
            );
        }
    }

    #[test]
    fn values_cross_with_their_shapes() {
        let (result, calls) = run(
            "Event.On(Enum.Event.MatchStart, function() Test.Echo(nil, true, 3, 2.5, 'é', {1, 2}, {z = 1, a = {x = 'y'}}) end)",
            start(),
        );
        result.unwrap();
        assert_eq!(
            calls[0].1,
            vec![
                Scalar::Nil,
                Scalar::Boolean(true),
                Scalar::Integer(3),
                Scalar::Number(2.5),
                Scalar::String("é".into()),
                Scalar::List(vec![Scalar::Integer(1), Scalar::Integer(2)]),
                Scalar::Table(vec![
                    (
                        "a".into(),
                        Scalar::Table(vec![("x".into(), Scalar::String("y".into()))])
                    ),
                    ("z".into(), Scalar::Integer(1)),
                ]),
            ]
        );
        for (table, error) in [("{1, nil, 3}", "without gaps"), ("{1, a = 2}", "not both")] {
            let (result, _) = run(
                &format!("Event.On(Enum.Event.MatchStart, function() Test.Echo({table}) end)"),
                start(),
            );
            assert!(result.unwrap_err().contains(error), "{table}");
        }
    }

    #[test]
    fn handles_are_one_object_with_methods() {
        let (result, calls) = run(
            "local seen = {}
             Event.On(Enum.Event.MatchStart, function()
               local a, b = Unit.Get('hero'), Unit.Get('hero')
               seen[a] = true
               Test.Echo(a == b, seen[b], tostring(a))
               a:GetHealth()
             end)",
            start(),
        );
        result.unwrap();
        let echo = calls.iter().find(|c| c.0 == "Test.Echo").unwrap();
        assert_eq!(
            echo.1,
            vec![
                Scalar::Boolean(true),
                Scalar::Boolean(true),
                Scalar::String("Unit(hero)".into())
            ]
        );
        let method = calls.iter().find(|c| c.0 == "Unit.GetHealth").unwrap();
        assert_eq!(
            method.1,
            vec![Scalar::Handle(Handle::new(Kind::Unit, "hero"))]
        );
    }

    #[test]
    fn handlers_run_in_order_and_filters_apply() {
        let died = |owner: i64| {
            (
                "UnitDied".to_string(),
                Scalar::table(vec![("owner".into(), Scalar::Integer(owner))]),
            )
        };
        let (result, calls) = run(
            "Event.On(Enum.Event.UnitDied, function(e) Test.Echo('a', e.owner) end)
             Event.On(Enum.Event.UnitDied, function(e) Test.Echo('b', e.owner) end, {owners = {2}})",
            vec![died(1), died(2)],
        );
        result.unwrap();
        let seen: Vec<_> = calls.iter().map(|c| c.1.clone()).collect();
        assert_eq!(
            seen,
            vec![
                vec![Scalar::String("a".into()), Scalar::Integer(1)],
                vec![Scalar::String("a".into()), Scalar::Integer(2)],
                vec![Scalar::String("b".into()), Scalar::Integer(2)],
            ]
        );
    }

    #[test]
    fn changes_are_refused_at_the_top_level() {
        let (result, _) = run("Test.Echo(1)", start());
        assert!(
            result
                .unwrap_err()
                .contains("call it from a handler or a scene")
        );
        let (result, _) = run("local u = Unit.Get('hero')", start());
        result.unwrap();
    }

    #[test]
    fn errors_name_the_script_line() {
        let (result, _) = run(
            "Event.On(Enum.Event.MatchStart, function()\n  missing()\nend)",
            start(),
        );
        assert_eq!(
            result.unwrap_err(),
            "[string \"mission.lua\"]:2: attempt to call a nil value (global 'missing')"
        );
    }
}
