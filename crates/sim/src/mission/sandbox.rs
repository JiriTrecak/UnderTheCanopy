//! The Lua sandbox of map scripts (docs/scripting.md, D202): vendored Lua 5.4 through mlua,
//! a fresh state per run.
//!
//! Scripts reach the core language, `ipairs`, `select`, `type`, `tostring`, `tonumber`,
//! `error`, `assert`, `pcall`, `rawequal`, `string`, `table` and `math` without its random
//! numbers, the API's namespaces (`Unit`, `Player`, `Timer`, …, from [`super::spec`]),
//! `Enum` and the `Scenes` table they fill: no filesystem, clock, randomness, metatables,
//! coroutines or `pairs`/`next`. `pcall` catches the script's own errors only: what stops
//! a run (an API refusal, the instruction and memory limits, a scene's wait) passes
//! through it ([`install_pcall`]). Tables crossing to the API arrive with their named entries
//! sorted, so the order they were built in never shows; Lua's string-hash seed only
//! affects iteration order, which is therefore unobservable. `math`'s transcendental
//! functions are the simulation's own (`libm`, D4), and no memory address shows through
//! `tostring`, `string.format` or an error. Lua's `^` (the platform's `pow`) is refused when a
//! chunk compiles: scripts write `math.pow`. Every run is bounded by an instruction count
//! (deterministic: it counts VM instructions, never time) and its memory; what crosses to
//! the API, by string and table sizes.
//!
//! `require("name")` loads a script library (D205): `scripts/<name>.lua` of a package,
//! folders joined with `.`, run once per run in the script's environment.
//!
//! A run: the script's top level (where it registers its handlers with `Event.On`), then
//! the run's events dispatched to their handlers in order, then the scene in play. A match
//! compiles its script and libraries once ([`Program`]); each run loads them into its
//! fresh state.
//!
//! The campaign autoplay's plans (`crate::autoplay`) run in this same environment.

use mlua::{
    AnyUserData, HookTriggers, Lua, LuaOptions, MetaMethod, MultiValue, StdLib, Table, UserData,
    UserDataMethods, Value, VmState, chunk::ChunkMode,
};
use serde::{Deserialize, Serialize};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
    sync::Arc,
};

/// VM instructions per run, top-level chunk included.
pub const INSTRUCTION_LIMIT: u32 = 1_000_000;
/// Instructions between two looks at the count. Lua counts every instruction itself and
/// calls the hook after each batch, so the limit strikes at the same instruction on every
/// machine while the hook costs almost nothing.
const INSTRUCTION_BATCH: u32 = 1_000;
/// Bytes in a string crossing to the API.
pub const STRING_LIMIT: usize = 65_536;
/// Bytes a sandbox's Lua state may allocate: far above any map's needs, it stops a script
/// that doubles a string or builds tables of large ones before it exhausts the machine.
/// Lua asks for the same bytes on every machine, so the limit strikes deterministically.
pub const MEMORY_LIMIT: usize = 64 << 20;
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

/// What a handle names (docs/scripting.md "Handles"); its namespace's functions are its
/// methods.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Kind {
    Unit,
    Player,
    Team,
    Region,
    Timer,
    Doodad,
}

impl Kind {
    /// The kind's name, which is also its namespace's.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Unit => "Unit",
            Kind::Player => "Player",
            Kind::Team => "Team",
            Kind::Region => "Region",
            Kind::Timer => "Timer",
            Kind::Doodad => "Doodad",
        }
    }

    pub const ALL: [Kind; 6] = [
        Kind::Unit,
        Kind::Player,
        Kind::Team,
        Kind::Region,
        Kind::Timer,
        Kind::Doodad,
    ];
}

/// A typed handle: a kind and the key that names it (a unit's script name, a player's
/// number or `none`, a team's number, a region's id, a timer's name, a doodad's id).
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
    /// VM instructions executed, top-level chunk included, in whole batches of
    /// [`INSTRUCTION_BATCH`].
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

/// The API's shape: its namespaces' functions (qualified `Namespace.Function`), the
/// `Enum` table's values, and the events handlers may listen for with their payloads'
/// fields (a signature, `unit: Unit, owner: Player`).
pub struct Shape<'a> {
    pub functions: &'a [&'static str],
    pub enums: &'a [(&'static str, &'static [&'static str])],
    pub events: &'a [(&'static str, &'static str)],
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
pub type Libraries = BTreeMap<String, String>;

/// Compiled libraries by name: each one's bytecode, or why it does not compile (said
/// when it is required).
type Chunks = BTreeMap<String, Result<Arc<[u8]>, String>>;

/// A script compiled for a match: its chunk and every library's, as bytecode with its
/// lines, so a run loads them into its fresh state without parsing them again. Only the
/// host makes these: what a script loads itself is text.
#[derive(Debug, Clone)]
pub struct Program {
    main: Arc<[u8]>,
    libraries: Arc<Chunks>,
}

impl Program {
    pub fn compile(source: &str, libraries: &Libraries) -> Result<Self, String> {
        let lua = state().map_err(|e| message(&e))?;
        let env = environment(&lua).map_err(|e| message(&e))?;
        let main = load_named(&lua, source, CHUNK, env.clone())
            .map_err(|e| message(&e))?
            .dump(false)
            .into();
        let libraries = libraries
            .iter()
            .map(|(name, source)| {
                let chunk = load_named(&lua, source, &library_chunk(name), env.clone())
                    .map(|f| f.dump(false).into())
                    .map_err(|e| message(&e));
                (name.clone(), chunk)
            })
            .collect();
        Ok(Self {
            main,
            libraries: Arc::new(libraries),
        })
    }
}

/// Runs a map script once: its top level, the run's events and the scene the host names.
/// `require` loads from `libraries`.
pub fn execute(
    source: &str,
    libraries: &Libraries,
    shape: &Shape,
    host: &mut dyn Host,
) -> Result<Ran, String> {
    run(&Program::compile(source, libraries)?, shape, host)
}

/// Runs a compiled script once, as [`execute`] does.
pub fn run(program: &Program, shape: &Shape, host: &mut dyn Host) -> Result<Ran, String> {
    let setup = tracing::info_span!("script setup").entered();
    let lua = state().map_err(|e| message(&e))?;
    let instructions = count_instructions(&lua).map_err(|e| message(&e))?;
    let active = Cell::new(false);
    let suspended = Rc::new(Cell::new(false));
    let failure = Rc::new(RefCell::new(None::<String>));
    let host = RefCell::new(host);
    let handlers = RefCell::new(Vec::<Handler>::new());
    let mut scene = None;
    let result = lua.scope(|scope| {
        let globals = environment(&lua)?;
        {
            let (instructions, suspended, failure) =
                (instructions.clone(), suspended.clone(), failure.clone());
            install_pcall(&lua, &globals, move || {
                if let Some(reason) = failure.borrow().clone() {
                    Some(mlua::Error::runtime(reason))
                } else if suspended.get() {
                    Some(mlua::Error::runtime("scene waits"))
                } else {
                    over_limit(&instructions)
                }
            })?;
        }
        lua.set_named_registry_value("handles", lua.create_table()?)?;
        // Namespaces, and each handle kind's methods (its namespace's functions).
        let mut namespaces: BTreeMap<&str, Table> = BTreeMap::new();
        namespaces.insert("Event", lua.create_table()?);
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
                    // `pcall` lets this one through, so it unwinds the scene's function
                    // straight back to the host.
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
            let table = match namespaces.get(ns) {
                Some(t) => t.clone(),
                None => {
                    let t = lua.create_table()?;
                    namespaces.insert(ns, t.clone());
                    t
                }
            };
            table.raw_set(name, function)?;
        }
        // `Event.On` lives here: handlers are Lua functions.
        {
            let handlers = &handlers;
            let active = &active;
            let events = shape.events;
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
                    let payload = match &name {
                        Value::String(n) => n.to_str().ok().and_then(|n| {
                            events.iter().find(|(e, _)| *e == &*n).map(|(_, p)| *p)
                        }),
                        _ => None,
                    };
                    let Value::String(name) = name.clone() else {
                        return Err(mlua::Error::runtime(format!(
                            "{}Event.On takes an event (Enum.Event.*)",
                            location(lua)
                        )));
                    };
                    let Some(payload) = payload else {
                        return Err(mlua::Error::runtime(format!(
                            "{}Event.On: no event {} (Enum.Event lists them)",
                            location(lua),
                            name.to_string_lossy()
                        )));
                    };
                    let filter = scalar(filter, 0).map_err(mlua::Error::runtime)?;
                    if !matches!(filter, Scalar::Nil | Scalar::Table(_)) {
                        return Err(mlua::Error::runtime(format!(
                            "{}Event.On's filter is a table of named fields",
                            location(lua)
                        )));
                    }
                    // A filter's fields are checked now, not when the event first happens.
                    if let Some(key) = unfilterable(&filter, payload) {
                        return Err(mlua::Error::runtime(format!(
                            "{}Event.On: {} has no {} to filter by ({key})",
                            location(lua),
                            name.to_string_lossy(),
                            singular(&key)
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
            namespaces["Event"].raw_set("On", on)?;
        }
        for (ns, table) in &namespaces {
            globals.raw_set(*ns, table.clone())?;
        }
        for kind in Kind::ALL {
            let methods = match namespaces.get(kind.name()) {
                Some(t) => t.clone(),
                None => lua.create_table()?,
            };
            lua.set_named_registry_value(&format!("methods.{}", kind.name()), methods)?;
        }
        globals.raw_set("Enum", enums(&lua, shape)?)?;
        globals.raw_set("Scenes", lua.create_table()?)?;
        let loaded = lua.create_table()?;
        let env = globals.clone();
        let require = scope.create_function(move |lua, name: Value| {
            required(lua, &env, &loaded, &program.libraries, name)
        })?;
        globals.raw_set("require", require)?;
        let main = load_compiled(&lua, &program.main, CHUNK, globals.clone())?;
        drop(setup);
        tracing::info_span!("script top level")
            .in_scope(|| main.call::<()>(()))?;
        let _handlers = tracing::info_span!("script handlers").entered();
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
            instructions: instructions.get(),
            scene,
        }),
        // An API refusal is reported as the API phrased it, not as mlua wrapped it.
        Err(error) => Err(failure.take().unwrap_or_else(|| message(&error))),
    }
}

/// The `Enum` table: `Enum.<Name>.<Value>` is the value's own name.
fn enums(lua: &Lua, shape: &Shape) -> mlua::Result<Table> {
    let enums = lua.create_table()?;
    for (name, values) in shape.enums {
        let table = lua.create_table()?;
        for &v in *values {
            table.raw_set(v, v)?;
        }
        enums.raw_set(*name, table)?;
    }
    Ok(enums)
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

/// The first key of a filter whose field the event's payload (a signature) lacks.
fn unfilterable(filter: &Scalar, payload: &str) -> Option<String> {
    let Scalar::Table(entries) = filter else {
        return None;
    };
    let fields: Vec<&str> = payload
        .split(", ")
        .filter_map(|f| f.split(':').next())
        .map(|f| f.trim_end_matches('?'))
        .collect();
    entries
        .iter()
        .map(|(key, _)| key)
        .find(|key| !fields.contains(&singular(key).as_str()))
        .cloned()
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
    let program = Program::compile(source, libraries)?;
    let lua = state().map_err(|e| message(&e))?;
    let instructions = count_instructions(&lua).map_err(|e| message(&e))?;
    let mut names = (|| -> mlua::Result<Vec<String>> {
        let globals = environment(&lua)?;
        install_pcall(&lua, &globals, move || over_limit(&instructions))?;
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
        let mut namespaces: BTreeMap<&str, Table> = BTreeMap::new();
        namespaces.insert("Event", lua.create_table()?);
        for &qualified in shape.functions {
            let (ns, name) = qualified.split_once('.').expect("Namespace.Function");
            if !namespaces.contains_key(ns) {
                namespaces.insert(ns, lua.create_table()?);
            }
            namespaces[ns].raw_set(name, noop.clone())?;
        }
        namespaces["Event"].raw_set("On", noop.clone())?;
        for (ns, table) in &namespaces {
            globals.raw_set(*ns, table.clone())?;
        }
        globals.raw_set("Enum", enums(&lua, shape)?)?;
        let scenes = lua.create_table()?;
        globals.raw_set("Scenes", scenes.clone())?;
        let loaded = lua.create_table()?;
        let env = globals.clone();
        let libraries = program.libraries.clone();
        let require = lua.create_function(move |lua, name: Value| {
            required(lua, &env, &loaded, &libraries, name)
        })?;
        globals.raw_set("require", require)?;
        load_compiled(&lua, &program.main, CHUNK, globals)?.call::<()>(())?;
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

/// A fresh Lua state with the libraries every sandbox reaches and `extra`, its memory
/// bounded by [`MEMORY_LIMIT`].
pub(crate) fn state_with(extra: StdLib) -> mlua::Result<Lua> {
    let lua = Lua::new_with(
        StdLib::MATH | StdLib::STRING | StdLib::TABLE | extra,
        LuaOptions::default(),
    )?;
    lua.set_memory_limit(MEMORY_LIMIT)?;
    Ok(lua)
}

fn state() -> mlua::Result<Lua> {
    state_with(StdLib::NONE)
}

/// Counts the instructions `lua` runs from now on, in batches of [`INSTRUCTION_BATCH`],
/// and stops the run once they pass [`INSTRUCTION_LIMIT`].
fn count_instructions(lua: &Lua) -> mlua::Result<Rc<Cell<u32>>> {
    let counted = Rc::new(Cell::new(0));
    let counter = counted.clone();
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(INSTRUCTION_BATCH),
        move |_, _| {
            counter.set(counter.get() + INSTRUCTION_BATCH);
            match over_limit(&counter) {
                Some(error) => Err(error),
                None => Ok(VmState::Continue),
            }
        },
    )?;
    Ok(counted)
}

/// The instruction limit's error, once `counted` has passed it.
fn over_limit(counted: &Cell<u32>) -> Option<mlua::Error> {
    (counted.get() > INSTRUCTION_LIMIT).then(|| {
        mlua::Error::runtime(format!(
            "The script ran more than {INSTRUCTION_LIMIT} instructions"
        ))
    })
}

/// Lua's message for an allocation the memory limit refused.
const OUT_OF_MEMORY: &[u8] = b"not enough memory";

/// `pcall(f, ...)` in `env`: Lua's own, answering `true, ...` or `false, error`, except
/// that it never catches what stops the run. `fatal` names that (an API refusal, the
/// instruction limit, a scene's wait); running out of memory is told by Lua's own message.
/// An error the API raised arrives as its text, as the script would read it uncaught.
/// Deterministic as the rest: what is caught depends only on the script and the match.
fn install_pcall(
    lua: &Lua,
    env: &Table,
    fatal: impl Fn() -> Option<mlua::Error> + 'static,
) -> mlua::Result<()> {
    let raw: mlua::Function = lua.globals().raw_get("pcall")?;
    let pcall = lua.create_function(move |lua, args: MultiValue| {
        let mut results = raw.call::<MultiValue>(args)?.into_vec();
        if !matches!(results.first(), Some(Value::Boolean(false))) {
            return Ok(MultiValue::from_vec(results));
        }
        if let Some(error) = fatal() {
            return Err(error);
        }
        match results.get(1) {
            Some(Value::String(text)) if text.as_bytes()[..] == *OUT_OF_MEMORY => {
                return Err(mlua::Error::MemoryError(String::new()));
            }
            Some(Value::Error(error)) => {
                if matches!(root_cause(error), mlua::Error::MemoryError(_)) {
                    return Err(mlua::Error::MemoryError(String::new()));
                }
                let text = lua.create_string(message(error))?;
                results[1] = Value::String(text);
            }
            _ => {}
        }
        Ok(MultiValue::from_vec(results))
    })?;
    env.raw_set("pcall", pcall)
}

/// The error under mlua's wrappers.
fn root_cause(error: &mlua::Error) -> &mlua::Error {
    match error {
        mlua::Error::CallbackError { cause, .. } | mlua::Error::WithContext { cause, .. } => {
            root_cause(cause)
        }
        other => other,
    }
}

/// The functions of the base library a script may call, all deterministic.
const BASE: [&str; 8] = [
    "assert", "error", "ipairs", "select", "tonumber", "tostring", "type", "rawequal",
];

/// A sandbox's global environment: [`BASE`] and copies of `string`, `table` and `math`;
/// nothing else of the real globals. `math` has no random numbers and computes its
/// transcendental functions with `libm`, the same bits on every platform (D4); neither
/// `tostring` nor `string.format` (methods on strings too) shows a table's or function's
/// address, which differs between machines.
pub(crate) fn environment(lua: &Lua) -> mlua::Result<Table> {
    let real = lua.globals();
    // The real `string` table backs strings' methods, so it is the one to patch.
    let string: Table = real.raw_get("string")?;
    let format: mlua::Function = string.raw_get("format")?;
    string.raw_set(
        "format",
        lua.create_function(move |lua, args: MultiValue| {
            let mut args = args.into_vec();
            if let Some(Value::String(pattern)) = args.first()
                && shows_address(&pattern.as_bytes()[..])
            {
                return Err(mlua::Error::runtime(
                    "string.format: %p shows memory addresses",
                ));
            }
            for arg in args.iter_mut().skip(1) {
                if let Some(name) = addressed(arg) {
                    *arg = Value::String(lua.create_string(name)?);
                }
            }
            format.call::<MultiValue>(MultiValue::from_vec(args))
        })?,
    )?;
    let env = lua.create_table()?;
    for name in BASE {
        env.raw_set(name, real.raw_get::<Value>(name)?)?;
    }
    let tostring: mlua::Function = real.raw_get("tostring")?;
    env.raw_set(
        "tostring",
        lua.create_function(move |lua, value: Value| match addressed(&value) {
            Some(name) => Ok(Value::String(lua.create_string(name)?)),
            None => tostring.call::<Value>(value),
        })?,
    )?;
    for library in ["string", "table", "math"] {
        let source: Table = real.raw_get(library)?;
        let copy = lua.create_table()?;
        for pair in source.pairs::<Value, Value>() {
            let (key, value) = pair?;
            copy.raw_set(key, value)?;
        }
        env.raw_set(library, copy)?;
    }
    let math: Table = env.raw_get("math")?;
    math.raw_set("random", Value::Nil)?;
    math.raw_set("randomseed", Value::Nil)?;
    deterministic_math(lua, &math)?;
    Ok(env)
}

/// The type name a value prints as in place of its address, for those Lua prints with one.
fn addressed(value: &Value) -> Option<&'static str> {
    match value {
        Value::Table(_) | Value::Function(_) | Value::Thread(_) | Value::LightUserData(_) => {
            Some(value.type_name())
        }
        _ => None,
    }
}

/// Whether a `string.format` pattern formats a pointer (`%p`).
fn shows_address(pattern: &[u8]) -> bool {
    let mut i = 0;
    while i < pattern.len() {
        if pattern[i] == b'%' {
            i += 1;
            while i < pattern.len() && b"-+ #0123456789.".contains(&pattern[i]) {
                i += 1;
            }
            if pattern.get(i) == Some(&b'p') {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// `math`'s transcendental functions computed by `libm` ([`crate::math`]'s source), as Lua
/// computes them otherwise: `atan(y, x)` with `x` 1 by default, `log(x, base)` in base e by
/// default, `fmod` of two integers an integer; and `pow`, in place of the `^` operator.
fn deterministic_math(lua: &Lua, math: &Table) -> mlua::Result<()> {
    type Unary = fn(f64) -> f64;
    let unary: [(&str, Unary); 6] = [
        ("sin", libm::sin),
        ("cos", libm::cos),
        ("tan", libm::tan),
        ("asin", libm::asin),
        ("acos", libm::acos),
        ("exp", libm::exp),
    ];
    for (name, f) in unary {
        math.raw_set(name, lua.create_function(move |_, x: f64| Ok(f(x)))?)?;
    }
    math.raw_set(
        "pow",
        lua.create_function(|_, (x, y): (f64, f64)| Ok(libm::pow(x, y)))?,
    )?;
    math.raw_set(
        "atan",
        lua.create_function(|_, (y, x): (f64, Option<f64>)| Ok(libm::atan2(y, x.unwrap_or(1.0))))?,
    )?;
    math.raw_set(
        "log",
        lua.create_function(|_, (x, base): (f64, Option<f64>)| {
            Ok(match base {
                None => libm::log(x),
                Some(2.0) => libm::log2(x),
                Some(10.0) => libm::log10(x),
                Some(base) => libm::log(x) / libm::log(base),
            })
        })?,
    )?;
    math.raw_set(
        "fmod",
        lua.create_function(|_, (a, b): (Value, Value)| match (a, b) {
            (Value::Integer(_), Value::Integer(0)) => {
                Err(mlua::Error::runtime("bad argument #2 to 'fmod' (zero)"))
            }
            (Value::Integer(a), Value::Integer(b)) => {
                Ok(Value::Integer(if b == -1 { 0 } else { a % b }))
            }
            (a, b) => {
                let number = |v: &Value| match v {
                    Value::Integer(i) => Ok(*i as f64),
                    Value::Number(n) => Ok(*n),
                    _ => Err(mlua::Error::runtime(
                        "bad argument to 'fmod' (number expected)",
                    )),
                };
                Ok(Value::Number(libm::fmod(number(&a)?, number(&b)?)))
            }
        })?,
    )?;
    Ok(())
}

/// `require(name)` (D205): library `name` runs once per run, in the script's environment,
/// and what it returns (true when nothing) is kept for every later `require` of it.
fn required(
    lua: &Lua,
    globals: &Table,
    loaded: &Table,
    libraries: &Chunks,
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
    let chunk = match libraries.get(&name) {
        None => {
            return Err(mlua::Error::runtime(format!(
                "{}require: no library {name} (scripts/{}.lua in a package)",
                location(lua),
                name.replace('.', "/")
            )));
        }
        Some(Err(error)) => return Err(mlua::Error::runtime(error.clone())),
        Some(Ok(chunk)) => chunk,
    };
    loaded.raw_set(
        name.as_str(),
        Value::LightUserData(mlua::LightUserData(std::ptr::null_mut())),
    )?;
    let value =
        load_compiled(lua, chunk, &library_chunk(&name), globals.clone())?.call::<Value>(())?;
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
    if let Some(line) = power_operator(source) {
        return Err(mlua::Error::runtime(format!(
            "[string \"{chunk}\"]:{line}: x ^ y differs between machines: write math.pow(x, y)"
        )));
    }
    lua.load(source)
        .set_name(chunk)
        .set_mode(ChunkMode::Text)
        .set_environment(globals)
        .into_function()
}

/// The line of the first `^` operator of a chunk, outside its strings and comments: Lua
/// computes `x ^ y` (constant folding too) with the platform's `pow`, whose last bits
/// differ between machines (D4), so scripts write `math.pow(x, y)` instead.
fn power_operator(source: &str) -> Option<usize> {
    let bytes = source.as_bytes();
    // The level of a long bracket opening at `at` (`[[` 0, `[==[` 2).
    let long = |at: usize| -> Option<usize> {
        let level = bytes
            .get(at + 1..)?
            .iter()
            .take_while(|&&b| b == b'=')
            .count();
        (bytes.get(at) == Some(&b'[') && bytes.get(at + 1 + level) == Some(&b'[')).then_some(level)
    };
    let mut line = 1;
    let mut at = 0;
    // Past a long bracket's closing `]==]` from `at`.
    let close = |mut at: usize, level: usize, line: &mut usize| -> usize {
        while at < bytes.len() {
            if bytes[at] == b'\n' {
                *line += 1;
            }
            let end = bytes
                .get(at + 1..at + 1 + level)
                .is_some_and(|e| e.iter().all(|&b| b == b'='));
            if bytes[at] == b']' && end && bytes.get(at + 1 + level) == Some(&b']') {
                return at + 2 + level;
            }
            at += 1;
        }
        at
    };
    while at < bytes.len() {
        match bytes[at] {
            b'\n' => {
                line += 1;
                at += 1;
            }
            b'^' => return Some(line),
            b'-' if bytes.get(at + 1) == Some(&b'-') => {
                at += 2;
                match long(at) {
                    Some(level) => at = close(at + 2 + level, level, &mut line),
                    None => {
                        while at < bytes.len() && bytes[at] != b'\n' {
                            at += 1;
                        }
                    }
                }
            }
            b'[' if long(at).is_some() => {
                let level = long(at).unwrap_or(0);
                at = close(at + 2 + level, level, &mut line);
            }
            quote @ (b'"' | b'\'') => {
                at += 1;
                while at < bytes.len() && bytes[at] != quote {
                    // An escape takes the next character, a line break included.
                    if bytes[at] == b'\\' {
                        at += 1;
                    }
                    if bytes.get(at) == Some(&b'\n') {
                        line += 1;
                    }
                    at += 1;
                }
                at += 1;
            }
            _ => at += 1,
        }
    }
    None
}

/// A chunk [`Program::compile`] compiled: bytecode, which only the host hands Lua.
fn load_compiled(
    lua: &Lua,
    bytecode: &[u8],
    chunk: &str,
    globals: Table,
) -> mlua::Result<mlua::Function> {
    lua.load(bytecode)
        .set_name(chunk)
        .set_mode(ChunkMode::Binary)
        .set_environment(globals)
        .into_function()
}

fn utf8(s: &mlua::LuaString) -> Result<String, String> {
    s.to_str()
        .map(|s| s.to_string())
        .map_err(|_| "Script strings must be valid UTF-8".to_string())
}

/// A Lua value as the API takes it: tables become lists (keys 1..n) or named fields
/// (sorted), nested at most [`DEPTH_LIMIT`] deep. A table's entries are converted in key
/// order, so which bad entry an error names never depends on Lua's hash order.
fn scalar(value: Value, depth: usize) -> Result<Scalar, String> {
    Ok(match value {
        Value::Table(table) => {
            if depth >= DEPTH_LIMIT {
                return Err(format!("Tables nest at most {DEPTH_LIMIT} deep"));
            }
            let mut named: Vec<(String, Value)> = Vec::new();
            let mut indexed: Vec<(i64, Value)> = Vec::new();
            for pair in table.pairs::<Value, Value>() {
                let (key, entry) = pair.map_err(|e| message(&e))?;
                match key {
                    Value::String(key) => named.push((utf8(&key)?, entry)),
                    Value::Integer(i) => indexed.push((i, entry)),
                    _ => return Err("Table keys are names or positions 1, 2, 3, …".into()),
                }
                if named.len() + indexed.len() > TABLE_LIMIT {
                    return Err(format!("Tables hold at most {TABLE_LIMIT} entries"));
                }
            }
            named.sort_by(|a, b| a.0.cmp(&b.0));
            indexed.sort_by_key(|(i, _)| *i);
            match (named.is_empty(), indexed.is_empty()) {
                (true, false) => {
                    if indexed
                        .iter()
                        .enumerate()
                        .any(|(n, (i, _))| *i != n as i64 + 1)
                    {
                        return Err("A list's positions run 1, 2, 3, … without gaps".into());
                    }
                    Scalar::List(
                        indexed
                            .into_iter()
                            .map(|(_, v)| scalar(v, depth + 1))
                            .collect::<Result<_, _>>()?,
                    )
                }
                (false, true) | (true, true) => Scalar::Table(
                    named
                        .into_iter()
                        .map(|(k, v)| Ok((k, scalar(v, depth + 1)?)))
                        .collect::<Result<_, String>>()?,
                ),
                (false, false) => {
                    return Err("A table is either a list or named fields, not both".into());
                }
            }
        }
        Value::Nil => Scalar::Nil,
        Value::Boolean(b) => Scalar::Boolean(b),
        Value::Integer(i) => Scalar::Integer(i),
        Value::Number(n) => Scalar::Number(n),
        Value::String(s) if s.as_bytes().len() > STRING_LIMIT => {
            return Err(format!(
                "Strings the API takes hold at most {} KiB",
                STRING_LIMIT >> 10
            ));
        }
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

/// The script-facing text of an error, without mlua's traceback, and with no memory
/// address (an error object that is a table prints as `table`).
pub(crate) fn message(error: &mlua::Error) -> String {
    let text = match error {
        mlua::Error::MemoryError(_) => {
            return format!("The script used more than {} MiB", MEMORY_LIMIT >> 20);
        }
        mlua::Error::RuntimeError(text) => text.clone(),
        mlua::Error::SyntaxError { message, .. } => message.clone(),
        mlua::Error::CallbackError { cause, .. } => return message(cause),
        mlua::Error::WithContext { cause, .. } => return message(cause),
        other => other.to_string(),
    };
    let text = match text.find("\nstack traceback:") {
        Some(end) => &text[..end],
        None => &text,
    };
    without_addresses(text)
}

/// `table: 0x6000…` (and functions', threads', userdata's) as `table`.
fn without_addresses(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(": 0x") {
        let before = &rest[..at];
        let named = ["table", "function", "builtin", "thread", "userdata"]
            .iter()
            .any(|t| before.ends_with(t));
        let digits = rest[at + 4..]
            .find(|c: char| !c.is_ascii_hexdigit())
            .unwrap_or(rest.len() - at - 4);
        if named && digits > 0 {
            out.push_str(before.strip_suffix(": builtin").unwrap_or(before));
            rest = &rest[at + 4 + digits..];
        } else {
            out.push_str(&rest[..at + 4]);
            rest = &rest[at + 4..];
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Echo {
        calls: Vec<(String, Vec<Scalar>)>,
        events: Vec<(String, Scalar)>,
        scene: Option<String>,
    }

    impl Host for Echo {
        fn call(&mut self, name: &'static str, args: Vec<Scalar>) -> Result<Vec<Scalar>, String> {
            self.calls.push((name.to_string(), args.clone()));
            match name {
                "Unit.Get" => Ok(vec![Scalar::Handle(Handle::new(Kind::Unit, "hero"))]),
                "Test.Refuse" => Err("Test.Refuse: refused".into()),
                "Test.Wait" => Err(SUSPEND.into()),
                _ => Ok(args),
            }
        }
        fn query(&self, name: &str) -> bool {
            name == "Unit.Get"
        }
        fn events(&mut self) -> Vec<(String, Scalar)> {
            std::mem::take(&mut self.events)
        }
        fn scene(&mut self) -> Option<String> {
            self.scene.take()
        }
    }

    const SHAPE: Shape = Shape {
        functions: &[
            "Test.Echo",
            "Test.Refuse",
            "Test.Wait",
            "Unit.Get",
            "Unit.GetHealth",
        ],
        enums: &[("Event", &["MatchStart", "UnitDied"])],
        events: &[
            ("MatchStart", ""),
            ("UnitDied", "unit: Unit, owner: Player"),
        ],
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
            scene: None,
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
            "xpcall",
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
    fn no_address_and_no_platform_maths_reach_a_script() {
        let (result, calls) = run(
            "Event.On(Enum.Event.MatchStart, function() Test.Echo(tostring({}), tostring(Test.Echo), \
             string.format('%s', {}), ('%s %d'):format(function() end, 2), math.sin(1), math.atan(1, 2), \
             math.log(8, 2), math.fmod(7, 3), math.fmod(7.5, 2), math.pow(2, 0.5)) end)",
            start(),
        );
        result.unwrap();
        assert_eq!(
            calls[0].1,
            vec![
                Scalar::String("table".into()),
                Scalar::String("function".into()),
                Scalar::String("table".into()),
                Scalar::String("function 2".into()),
                Scalar::Number(libm::sin(1.0)),
                Scalar::Number(libm::atan2(1.0, 2.0)),
                Scalar::Number(3.0),
                Scalar::Integer(1),
                Scalar::Number(1.5),
                Scalar::Number(libm::pow(2.0, 0.5)),
            ]
        );
        let error = |body: &str| {
            run(
                &format!("Event.On(Enum.Event.MatchStart, function() {body} end)"),
                start(),
            )
            .0
            .unwrap_err()
        };
        assert!(error("string.format('%5p', {})").contains("%p"));
        assert!(error("('%p'):format({})").contains("%p"));
        let thrown = error("error({})");
        assert!(!thrown.contains("0x"), "{thrown}");
    }

    /// `x ^ y` is the platform's `pow`: refused when a chunk compiles, wherever it is
    /// written outside strings and comments, with the line that has it.
    #[test]
    fn the_power_operator_is_refused_for_math_pow() {
        assert_eq!(power_operator("local a = 2 ^ 3"), Some(1));
        let quiet =
            "local s = '^' .. \"\\\"^\" -- x ^ y\n--[==[ ^\n]==] local t = [[\n^]]\nlocal b = a^2";
        assert_eq!(power_operator(quiet), Some(5));
        assert_eq!(power_operator("string.match(s, '^a') -- ^"), None);
        let error = validate("local x = 1\nlocal y = x ^ 2").unwrap_err();
        assert!(
            error.ends_with(":2: x ^ y differs between machines: write math.pow(x, y)"),
            "{error}"
        );
    }

    #[test]
    fn pcall_catches_the_scripts_own_errors() {
        let (result, calls) = run(
            "Event.On(Enum.Event.MatchStart, function() \
             local ok, e = pcall(error, 'boom', 0) Test.Echo(ok, e) \
             ok, e = pcall(error, {code = 3}) Test.Echo(ok, e.code) \
             ok, e = pcall(function() local x = nil return x.y end) Test.Echo(ok, e) \
             ok, e = pcall(require, 'nope') Test.Echo(ok, e) \
             Test.Echo(pcall(function(a) return a + 1, 'b' end, 2)) end)",
            start(),
        );
        result.unwrap();
        let echoed: Vec<Vec<Scalar>> = calls.into_iter().map(|(_, args)| args).collect();
        let s = |t: &str| Scalar::String(t.into());
        assert_eq!(
            echoed,
            [
                vec![Scalar::Boolean(false), s("boom")],
                vec![Scalar::Boolean(false), Scalar::Integer(3)],
                vec![
                    Scalar::Boolean(false),
                    s("[string \"mission.lua\"]:1: attempt to index a nil value (local 'x')")
                ],
                vec![
                    Scalar::Boolean(false),
                    s("require: no library nope (scripts/nope.lua in a package)")
                ],
                vec![Scalar::Boolean(true), Scalar::Integer(3), s("b")],
            ]
        );
    }

    #[test]
    fn pcall_never_catches_what_stops_a_run() {
        let refused = run(
            "Event.On(Enum.Event.MatchStart, function() pcall(Test.Refuse) Test.Echo('on') end)",
            start(),
        );
        assert!(refused.0.unwrap_err().ends_with("Test.Refuse: refused"));
        assert!(!refused.1.iter().any(|(name, _)| name == "Test.Echo"));
        let looping = run(
            "Event.On(Enum.Event.MatchStart, function() \
             while true do pcall(function() while true do end end) end end)",
            start(),
        );
        assert_eq!(
            looping.0.unwrap_err(),
            format!("The script ran more than {INSTRUCTION_LIMIT} instructions")
        );
        let hungry = run(
            "Event.On(Enum.Event.MatchStart, function() local t = {} \
             pcall(function() for i = 1, 4000 do t[i] = string.rep('x', 60000) .. i end end) \
             Test.Echo('on') end)",
            start(),
        );
        assert_eq!(hungry.0.unwrap_err(), "The script used more than 64 MiB");
        // A scene's wait inside a pcall still ends the run there.
        let mut host = Echo {
            calls: Vec::new(),
            events: Vec::new(),
            scene: Some("opening".into()),
        };
        let ran = execute(
            "function Scenes.opening() pcall(Test.Wait) Test.Echo('after') end",
            &Libraries::new(),
            &SHAPE,
            &mut host,
        )
        .unwrap();
        assert_eq!(ran.scene, Some(false));
        assert!(!host.calls.iter().any(|(name, _)| name == "Test.Echo"));
    }

    #[test]
    fn a_script_cannot_exhaust_memory() {
        let error = run(
            "Event.On(Enum.Event.MatchStart, function() local t = {} \
             for i = 1, 4000 do t[i] = string.rep('x', 60000) .. i end end)",
            start(),
        )
        .0
        .unwrap_err();
        assert_eq!(error, "The script used more than 64 MiB");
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
        // A field the event does not carry is refused when the handler registers, before
        // the event ever happens.
        let (result, _) = run(
            "Event.On(Enum.Event.UnitDied, function() end, {regions = {}})",
            Vec::new(),
        );
        assert!(
            result
                .unwrap_err()
                .ends_with(":1: Event.On: UnitDied has no region to filter by (regions)")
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
