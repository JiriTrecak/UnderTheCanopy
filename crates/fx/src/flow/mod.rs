//! The authoring nodes (D115, docs/effect-graph.md "Authoring nodes"): high-level nodes on a
//! particle flow, as PopcornFX v2's templates. A layer is a chain from its Spawner to its
//! renderers along `in`/`out` particle wires; each node's settings are values on the node
//! or wires from value nodes (Random range, Curve over life, Gradient over life, Particle
//! value). The chain's order is the order things happen to the particles.
//!
//! [`expand`] turns such a layer into the compiler's primitives ([`crate::catalogue`]):
//! each node adds the primitives it stands for, and the appearance nodes (size, colour,
//! spin, flipbook) hand their latest values down the chain to the renderers, which draw
//! them (anything not set yet draws as small white dots). The GPU runtime is unchanged.
//!
//! A node is one entry of [`NODES`] (its settings, `nodes`) and the function that expands
//! it, grouped by what it does: `spawn`, `motion`, `appearance`, `events` and `draw`,
//! over the expansion's working state in `out`.

mod appearance;
mod draw;
mod events;
mod motion;
mod nodes;
mod out;
mod spawn;

pub use nodes::NODES;

use crate::{Graph, Node, Value, Wire, check::Problem};
use out::{Look, Out, problem};
use std::collections::BTreeMap;

/// How a setting is given.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// A random range per particle: `[min, max]` (or one number); a wire overrides it.
    Range,
    /// One number.
    Number,
    /// Three numbers.
    Vector,
    /// A curve over 0–1 (one component).
    Curve,
    /// A colour-and-alpha curve over 0–1 (HDR).
    Gradient,
    /// One of `choices`.
    Choice(&'static [&'static str]),
    /// Free text (an asset id, a layer or event name).
    Text,
}

/// A setting's default.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Default {
    Number(f64),
    Numbers(&'static [f64]),
    Text(&'static str),
    /// Keys as (t, values).
    Keys(&'static [(f64, &'static [f64])]),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Setting {
    pub name: &'static str,
    pub kind: Kind,
    pub default: Default,
    /// Takes a wire from a value node.
    pub wired: bool,
}

/// Where a node sits on the particle flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    /// Starts the flow (`out` only): the Spawner.
    Source,
    /// On the flow (`in` and `out`).
    Through,
    /// Ends the flow (`in` only): renderers.
    Sink,
    /// Off the flow: feeds settings (`value` out).
    Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Spawn,
    Birth,
    Motion,
    Appearance,
    Events,
    Draw,
    Values,
}

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Group::Spawn => "Spawn",
            Group::Birth => "Birth",
            Group::Motion => "Motion",
            Group::Appearance => "Appearance",
            Group::Events => "Events",
            Group::Draw => "Draw",
            Group::Values => "Values",
        }
    }
}

/// How a node expands into primitives: it adds the primitives it stands for to `out`,
/// and hands what it sets for the renderers down the chain in `look`.
type Expand = fn(&mut out::Out, &Node, &mut out::Look);

/// An authoring node: its settings, where it sits on the flow and how it expands.
#[derive(Debug, Clone, Copy)]
pub struct FlowDef {
    pub kind: &'static str,
    pub title: &'static str,
    pub group: Group,
    pub flow: Flow,
    /// `None` for value nodes: they expand where a setting is wired to them.
    expand: Option<Expand>,
    pub settings: &'static [Setting],
    pub help: &'static str,
}

/// The authoring node `kind`, if there is one.
pub fn find(kind: &str) -> Option<&'static FlowDef> {
    NODES.iter().find(|n| n.kind == kind)
}

/// Whether `graph` is written in authoring nodes: it has a Spawner (no primitive is
/// called that; Billboard, Ribbon, Emit and Orbit share their names with primitives).
pub fn is_flow(graph: &Graph) -> bool {
    graph.nodes.iter().any(|n| n.kind == "spawner")
}

/// Whether every node and wire of a layer is an authoring one (D115): authoring kinds
/// only, particle wires from `out` to `in`, value wires from a value node to a setting
/// that takes one, settings the node has.
pub fn authored(graph: &Graph) -> Result<(), Vec<Problem>> {
    let mut problems = Vec::new();
    for node in &graph.nodes {
        let Some(def) = find(&node.kind) else {
            problems.push(problem(
                &node.id,
                &format!("{} is not an effect node", node.kind),
            ));
            continue;
        };
        for name in node.inputs.keys() {
            if !def.settings.iter().any(|s| s.name == name) {
                problems.push(problem(
                    &node.id,
                    &format!("{} has no setting {name}", def.title),
                ));
            }
        }
    }
    let kind = |id: &str| {
        graph
            .nodes
            .iter()
            .find(|n| n.id == id)
            .and_then(|n| find(&n.kind))
    };
    for wire in &graph.wires {
        let (Some((a, ap)), Some((b, bp))) = (Wire::split(&wire.from), Wire::split(&wire.to))
        else {
            continue;
        };
        let (Some(da), Some(db)) = (kind(a), kind(b)) else {
            problems.push(problem(b, "A wire to or from no node"));
            continue;
        };
        let fits = match (da.flow, ap) {
            (Flow::Value, "value") => db.settings.iter().any(|s| s.name == bp && s.wired),
            (Flow::Source | Flow::Through, "out") => {
                bp == "in" && matches!(db.flow, Flow::Through | Flow::Sink)
            }
            _ => false,
        };
        if !fits {
            problems.push(problem(b, &format!("{a}.{ap} cannot feed {b}.{bp}")));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

/// What a hidden sprayer is called: the layer it streams for, and the event it fires.
pub const SPRAY: &str = "~spray";

/// The compiled layers an authoring layer makes, in the order they are cooked: itself, or,
/// for a Spawner born of events with `spray` seconds, a hidden sprayer first (born of each
/// event, living `spray` seconds and firing `rate` a second along `rateCurve`) and the layer
/// listening to it instead. The sprayer is `<id>~spray`.
pub fn parts(id: &str, graph: &Graph) -> Vec<(String, Graph)> {
    let spawner = graph.nodes.iter().find(|n| n.kind == "spawner");
    let text = |n: &Node, name: &str| match n.inputs.get(name) {
        Some(Value::Text(t)) => t.clone(),
        _ => String::new(),
    };
    let number = |n: &Node, name: &str, d: f64| match n.inputs.get(name) {
        Some(Value::Number(x)) => *x,
        Some(Value::Vector(v)) => v.first().copied().unwrap_or(d),
        _ => d,
    };
    let Some(spawner) =
        spawner.filter(|n| text(n, "mode") == "event" && number(n, "spray", 0.0) > 0.0)
    else {
        return vec![(id.to_string(), graph.clone())];
    };
    let spray = number(spawner, "spray", 0.0);
    let rate = number(spawner, "rate", 20.0).max(1e-3);
    let make = |id: &str, kind: &str, inputs: Vec<(&str, Value)>| Node {
        id: id.into(),
        kind: kind.into(),
        name: None,
        at: [0.0, 0.0],
        inputs: inputs
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
        at_birth: false,
        collapsed: false,
    };
    let mut emit = vec![
        ("when", Value::Text("interval".into())),
        ("interval", Value::Number(1.0 / rate)),
    ];
    if let Some(c) = spawner.inputs.get("rateCurve") {
        emit.push(("rateCurve", c.clone()));
    }
    let sprayer = Graph {
        nodes: vec![
            make(
                "spawner",
                "spawner",
                vec![
                    ("mode", Value::Text("event".into())),
                    ("layer", Value::Text(text(spawner, "layer"))),
                    ("event", Value::Text(text(spawner, "event"))),
                    ("life", Value::Vector(vec![spray, spray])),
                ],
            ),
            make(
                "shape",
                "shape",
                vec![("shape", Value::Text("point".into()))],
            ),
            make("spray", "emit", emit),
        ],
        wires: vec![
            Wire {
                from: "spawner.out".into(),
                to: "shape.in".into(),
            },
            Wire {
                from: "shape.out".into(),
                to: "spray.in".into(),
            },
        ],
        backdrops: Vec::new(),
    };
    let hidden = format!("{id}{SPRAY}");
    let mut layer = graph.clone();
    if let Some(n) = layer.nodes.iter_mut().find(|n| n.kind == "spawner") {
        n.inputs.insert("layer".into(), Value::Text(hidden.clone()));
        n.inputs.insert("event".into(), Value::Text("spray".into()));
        n.inputs.remove("spray");
    }
    vec![(hidden, sprayer), (id.to_string(), layer)]
}

/// The layer's nodes in the order things happen to the particles: the Spawner, then along
/// the particle wires (branches one after another), then nodes on no chain. Value nodes
/// are left out ([`driven`] says where each goes).
pub fn chain(graph: &Graph) -> Vec<&Node> {
    let flow_node = |n: &&Node| find(&n.kind).is_some_and(|d| d.flow != Flow::Value);
    let mut order: Vec<&Node> = Vec::new();
    let mut stack: Vec<&str> = graph
        .nodes
        .iter()
        .filter(|n| n.kind == "spawner")
        .map(|n| n.id.as_str())
        .collect();
    stack.reverse();
    while let Some(id) = stack.pop() {
        if order.iter().any(|n| n.id == id) {
            continue;
        }
        let Some(node) = graph.nodes.iter().find(|n| n.id == id) else {
            continue;
        };
        order.push(node);
        for n in next(graph, id).into_iter().rev() {
            stack.push(n);
        }
    }
    for node in graph.nodes.iter().filter(flow_node) {
        if !order.iter().any(|n| n.id == node.id) {
            order.push(node);
        }
    }
    order
}

/// The node and setting value node `id` drives, if it is wired.
pub fn driven<'a>(graph: &'a Graph, id: &str) -> Option<(&'a str, &'a str)> {
    let from = format!("{id}.value");
    graph
        .wires
        .iter()
        .find(|w| w.from == from)
        .and_then(|w| Wire::split(&w.to))
}

/// The node after `id` on the flow (its `out` wired to their `in`).
fn next<'a>(graph: &'a Graph, id: &str) -> Vec<&'a str> {
    let from = format!("{id}.out");
    graph
        .wires
        .iter()
        .filter(|w| w.from == from)
        .filter_map(|w| {
            Wire::split(&w.to)
                .filter(|(_, p)| *p == "in")
                .map(|(n, _)| n)
        })
        .collect()
}

/// The layer in primitives (see the module docs). With `until`, the chain stops after that
/// node and draws what it has as small white dots (the node's preview).
pub fn expand(graph: &Graph, until: Option<&str>) -> Result<Graph, Vec<Problem>> {
    let mut out = Out {
        graph,
        nodes: Vec::new(),
        wires: Vec::new(),
        values: BTreeMap::new(),
        problems: Vec::new(),
        serial: 0,
    };
    let sources: Vec<&Node> = graph
        .nodes
        .iter()
        .filter(|n| find(&n.kind).is_some_and(|d| d.flow == Flow::Source))
        .collect();
    let [source] = sources[..] else {
        return Err(vec![problem("", "A layer needs exactly one Spawner")]);
    };
    for n in &graph.nodes {
        if find(&n.kind).is_none() {
            out.problems.push(problem(
                &n.id,
                &format!("{} is not an authoring node", n.kind),
            ));
        }
    }
    // Walk the chain depth first; each node once.
    let mut stack: Vec<(String, Look)> = vec![(source.id.clone(), Look::default())];
    let mut seen: Vec<String> = Vec::new();
    while let Some((id, mut look)) = stack.pop() {
        if seen.contains(&id) {
            continue;
        }
        seen.push(id.clone());
        let node = graph
            .nodes
            .iter()
            .find(|n| n.id == id)
            .expect("wired node")
            .clone();
        if let Some(expand) = find(&node.kind).and_then(|d| d.expand) {
            expand(&mut out, &node, &mut look);
        }
        let stop = until == Some(id.as_str());
        let after = if stop { Vec::new() } else { next(graph, &id) };
        let open = after.is_empty() && find(&node.kind).is_some_and(|d| d.flow != Flow::Sink);
        if stop || (open && until.is_some()) {
            // A preview, or a chain that ends without a renderer previewed: draw what it
            // has. In the effect such a layer draws nothing (it only emits).
            draw::draw(&mut out, &node.id, &look, None);
        }
        for n in after.into_iter().rev() {
            stack.push((n.to_owned(), look.clone()));
        }
    }
    if !out.problems.is_empty() {
        return Err(out.problems);
    }
    Ok(Graph {
        nodes: out.nodes,
        wires: out.wires,
        backdrops: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{check, compile, compile::validate};

    /// A flame-like layer: a stream from a ring, launched up, pulled by gravity and drag,
    /// swirling, growing and cooling from orange to red, spinning, on a flipbook, firing
    /// an event as each dies.
    const FLAME: &str = r##"{
      "nodes": [
        {"id": "spawn", "kind": "spawner", "inputs": {"mode": "stream", "rate": 40, "duration": 1.5, "life": [0.6, 1.0]}},
        {"id": "shape", "kind": "shape", "inputs": {"shape": "ring", "radius": 2}},
        {"id": "launch", "kind": "launch", "inputs": {"direction": "up", "speed": [6, 12]}},
        {"id": "physics", "kind": "physics", "inputs": {"gravity": [0, 4, 0], "drag": 1.5}},
        {"id": "swirl", "kind": "orbit", "inputs": {"speed": [-60, 60]}},
        {"id": "size", "kind": "sizeOverLife", "inputs": {"size": [2, 4]}},
        {"id": "colour", "kind": "colourOverLife", "inputs": {"brightness": [0.5, 2], "shift": [0, 0.2, 1]}},
        {"id": "spin", "kind": "spin", "inputs": {"speed": [-90, 90]}},
        {"id": "frames", "kind": "flipbook"},
        {"id": "pop", "kind": "emit", "inputs": {"when": "death", "chance": 0.3}},
        {"id": "draw", "kind": "billboard", "inputs": {"texture": "asset.test.flame"}},
        {"id": "heat", "kind": "curveOverLife"}
      ],
      "wires": [
        {"from": "spawn.out", "to": "shape.in"},
        {"from": "shape.out", "to": "launch.in"},
        {"from": "launch.out", "to": "physics.in"},
        {"from": "physics.out", "to": "swirl.in"},
        {"from": "swirl.out", "to": "size.in"},
        {"from": "size.out", "to": "colour.in"},
        {"from": "colour.out", "to": "spin.in"},
        {"from": "spin.out", "to": "frames.in"},
        {"from": "frames.out", "to": "pop.in"},
        {"from": "pop.out", "to": "draw.in"},
        {"from": "heat.value", "to": "size.curve"}
      ]
    }"##;

    #[test]
    fn a_chain_of_authoring_nodes_compiles_to_valid_wgsl() {
        let graph: Graph = serde_json::from_str(FLAME).unwrap();
        assert!(is_flow(&graph));
        let program = check(&graph).unwrap_or_else(|p| panic!("{p:?}"));
        let layer = compile::compile(&program, &[]);
        validate(&layer.wgsl);
        // The Emit keeps its id, so other layers' Spawners can name it.
        assert!(program.index("pop").is_some());
    }

    #[test]
    fn every_step_of_the_chain_previews_something_new() {
        let graph: Graph = serde_json::from_str(FLAME).unwrap();
        let mut previews: Vec<String> = Vec::new();
        for id in [
            "spawn", "shape", "launch", "physics", "swirl", "size", "colour", "spin", "frames",
        ] {
            let g = expand(&graph, Some(id)).unwrap_or_else(|p| panic!("{id}: {p:?}"));
            let program = crate::check(&g).unwrap_or_else(|p| panic!("{id}: {p:?}"));
            let layer = compile::compile(&program, &[]);
            validate(&layer.wgsl);
            assert!(
                !previews.contains(&layer.wgsl),
                "{id} adds nothing to the preview"
            );
            previews.push(layer.wgsl);
        }
    }

    fn compiles(json: &str) {
        let graph: Graph = serde_json::from_str(json).unwrap();
        let program = check(&graph).unwrap_or_else(|p| panic!("{p:?}"));
        validate(&compile::compile(&program, &[]).wgsl);
    }

    /// Whether a node of `kind` feeds pin `to` (`<node>.<pin>`) of the expanded `graph`,
    /// directly or through other nodes.
    fn fed_by(graph: &Graph, to: &str, kind: &str) -> bool {
        graph.wires.iter().filter(|w| w.to == to).any(|w| {
            let from = w.from.split('.').next().unwrap_or_default();
            let node = graph
                .nodes
                .iter()
                .find(|n| n.id == from)
                .expect("wired node");
            node.kind == kind
                || graph
                    .wires
                    .iter()
                    .filter(|v| v.to.split('.').next() == Some(from))
                    .any(|v| fed_by(graph, &v.to, kind))
        })
    }

    #[test]
    fn a_beam_lifts_its_ends_and_its_ribbon_runs_the_texture_down_the_line() {
        let beam: Graph = serde_json::from_str(
            r#"{"nodes": [
              {"id": "s", "kind": "spawner", "inputs": {"count": 30}},
              {"id": "beam", "kind": "beam", "inputs": {"fromOffset": [0, 1.5, 0], "toOffset": [0, 0.8, 0]}},
              {"id": "r", "kind": "ribbon", "inputs": {"texture": "t", "tiling": 2}}],
             "wires": [{"from": "s.out", "to": "beam.in"}, {"from": "beam.out", "to": "r.in"}]}"#,
        )
        .unwrap();
        let expanded = expand(&beam, None).unwrap();
        let ribbon = expanded.nodes.iter().find(|n| n.kind == "ribbon").unwrap();
        // The texture runs from the caster to the target (the point's share of the batch),
        // not one column of it all the way.
        let along = format!("{}.along", ribbon.id);
        assert!(!ribbon.inputs.contains_key("along"));
        assert!(fed_by(&expanded, &along, "spawnIndex"));
        // The line runs between the raised ends.
        let lerp = expanded.nodes.iter().find(|n| n.kind == "lerp").unwrap();
        for (pin, offset) in [("a", 1.5), ("b", 0.8)] {
            let raised = expanded.wires.iter().any(|w| {
                w.to == format!("{}.{pin}", lerp.id)
                    && expanded.nodes.iter().any(|n| {
                        w.from.starts_with(&format!("{}.", n.id))
                            && n.kind == "add"
                            && n.inputs
                                .values()
                                .any(|v| *v == crate::Value::Vector(vec![0.0, offset, 0.0]))
                    })
            });
            assert!(raised, "end {pin} raised by {offset}");
        }
        // A trail's texture runs from its newest point to its oldest.
        let trail: Graph = serde_json::from_str(
            r#"{"nodes": [
              {"id": "s", "kind": "spawner", "inputs": {"mode": "stream", "rate": 30}},
              {"id": "r", "kind": "ribbon", "inputs": {"texture": "t"}}],
             "wires": [{"from": "s.out", "to": "r.in"}]}"#,
        )
        .unwrap();
        let expanded = expand(&trail, None).unwrap();
        let ribbon = expanded.nodes.iter().find(|n| n.kind == "ribbon").unwrap();
        assert!(fed_by(
            &expanded,
            &format!("{}.along", ribbon.id),
            "lifeRatio"
        ));
        compiles(&serde_json::to_string(&beam).unwrap());
    }

    #[test]
    fn paths_beams_bounces_and_followers_compile() {
        // A star falling from 30 m above the target onto it.
        compiles(
            r#"{"nodes": [
              {"id": "s", "kind": "spawner"},
              {"id": "p", "kind": "path", "inputs": {"from": "target", "fromOffset": [0, 30, 0], "to": "target", "arc": 2}},
              {"id": "b", "kind": "billboard"}],
             "wires": [{"from": "s.out", "to": "p.in"}, {"from": "p.out", "to": "b.in"}]}"#,
        );
        // A drain: 30 points from the caster to the target, swaying and flickering.
        compiles(
            r#"{"nodes": [
              {"id": "s", "kind": "spawner", "inputs": {"count": 30, "ends": "effect", "fade": 0.3}},
              {"id": "beam", "kind": "beam", "inputs": {"amplitude": 0.5, "waves": 2, "jitter": 0.1}},
              {"id": "r", "kind": "ribbon"}],
             "wires": [{"from": "s.out", "to": "beam.in"}, {"from": "beam.out", "to": "r.in"}]}"#,
        );
        // Debris thrown up that bounces, firing an event on each hit.
        compiles(
            r#"{"nodes": [
              {"id": "s", "kind": "spawner"},
              {"id": "go", "kind": "launch", "inputs": {"direction": "cone", "angle": 40}},
              {"id": "fall", "kind": "physics", "inputs": {"gravity": [0, -20, 0]}},
              {"id": "hit", "kind": "bounce"},
              {"id": "dust", "kind": "emit", "inputs": {"when": "bounce", "chance": 0.5}},
              {"id": "b", "kind": "billboard"}],
             "wires": [{"from": "s.out", "to": "go.in"}, {"from": "go.out", "to": "fall.in"}, {"from": "fall.out", "to": "hit.in"},
                       {"from": "hit.out", "to": "dust.in"}, {"from": "dust.out", "to": "b.in"}]}"#,
        );
        // Motes riding the particle whose event bore them.
        compiles(
            r#"{"nodes": [
              {"id": "s", "kind": "spawner", "inputs": {"mode": "event", "layer": "head", "event": "trail"}},
              {"id": "around", "kind": "shape", "inputs": {"radius": 0.5, "follow": "parent"}},
              {"id": "b", "kind": "billboard"}],
             "wires": [{"from": "s.out", "to": "around.in"}, {"from": "around.out", "to": "b.in"}]}"#,
        );
    }

    #[test]
    fn bolts_columns_sways_pulls_tiled_strips_and_limited_streams_compile() {
        // A fork of a lightning bolt, redrawn 20 times a second, its texture every 2 m.
        compiles(
            r#"{"nodes": [
              {"id": "s", "kind": "spawner", "inputs": {"count": 7}},
              {"id": "bolt", "kind": "beam", "inputs": {"hops": 20, "bends": 0.4, "jitter": 0.14, "fork": 2}},
              {"id": "r", "kind": "ribbon", "inputs": {"tile": 2, "scroll": 3}}],
             "wires": [{"from": "s.out", "to": "bolt.in"}, {"from": "bolt.out", "to": "r.in"}]}"#,
        );
        // Motes swaying off their path and drawn in to the axis as they orbit it, under
        // an open cone.
        compiles(
            r#"{"nodes": [
              {"id": "s", "kind": "spawner", "inputs": {"mode": "stream", "rate": 90, "limit": 22}},
              {"id": "sway", "kind": "turbulence", "inputs": {"strength": 0.3, "mode": "offset"}},
              {"id": "o", "kind": "orbit", "inputs": {"pull": 0.8}},
              {"id": "b", "kind": "billboard", "inputs": {"facing": "column", "axis": [0, 6, 0], "taper": 0.3}}],
             "wires": [{"from": "s.out", "to": "sway.in"}, {"from": "sway.out", "to": "o.in"}, {"from": "o.out", "to": "b.in"}]}"#,
        );
    }

    #[test]
    fn a_limited_stream_holds_its_limit_and_no_more() {
        let graph: Graph = serde_json::from_str(
            r#"{"nodes": [
              {"id": "s", "kind": "spawner", "inputs": {"mode": "stream", "rate": 90, "life": [0.75, 0.75], "limit": 22}},
              {"id": "b", "kind": "billboard"}],
             "wires": [{"from": "s.out", "to": "b.in"}]}"#,
        )
        .unwrap();
        let layer = compile::compile(&check(&graph).unwrap(), &[]);
        assert_eq!(layer.capacity(2.0), 22);
    }

    #[test]
    fn tapering_streams_and_events_ellipsoids_hue_spread_and_emit_at_the_end_compile() {
        let graph: Graph = serde_json::from_str(
            r#"{
          "nodes": [
            {"id": "spawn", "kind": "spawner", "inputs": {"mode": "stream", "rate": 40, "duration": 0.5,
              "rateCurve": {"keys": [{"t": 0, "v": [1]}, {"t": 1, "v": [0]}]}}},
            {"id": "shape", "kind": "shape", "inputs": {"shape": "ellipsoid", "radius": 2, "size": [1, 0.3, 1]}},
            {"id": "colour", "kind": "colourOverLife", "inputs": {"hue": 0.05, "shift": [0, 0.2, 1], "team": "on"}},
            {"id": "end", "kind": "emit", "inputs": {"when": "end"}},
            {"id": "drip", "kind": "emit", "inputs": {"when": "interval", "interval": 0.05,
              "rateCurve": {"keys": [{"t": 0, "v": [1]}, {"t": 1, "v": [0]}]}}},
            {"id": "draw", "kind": "billboard", "inputs": {"texture": "t"}}
          ],
          "wires": [
            {"from": "spawn.out", "to": "shape.in"},
            {"from": "shape.out", "to": "colour.in"},
            {"from": "colour.out", "to": "end.in"},
            {"from": "end.out", "to": "drip.in"},
            {"from": "drip.out", "to": "draw.in"}
          ]
        }"#,
        )
        .unwrap();
        let program = check(&graph).unwrap_or_else(|p| panic!("{p:?}"));
        let layer = compile::compile(&program, &[]);
        validate(&layer.wgsl);
        match layer.spawners[..] {
            [compile::Spawner::Rate { curve: Some(c), .. }] => {
                assert!(c[0] > 0.99 && c[16] < 0.01, "the rate tapers")
            }
            ref other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_spray_from_each_event_is_a_hidden_sprayer_and_the_layer_listening_to_it() {
        let graph: Graph = serde_json::from_str(
            r#"{"nodes": [
              {"id": "s", "kind": "spawner", "inputs": {"mode": "event", "layer": "drop", "event": "land",
                "spray": 0.5, "rate": 40, "rateCurve": {"keys": [{"t": 0, "v": [1]}, {"t": 1, "v": [0]}]}}},
              {"id": "b", "kind": "billboard"}],
             "wires": [{"from": "s.out", "to": "b.in"}]}"#,
        )
        .unwrap();
        let parts = parts("blood", &graph);
        let ids: Vec<&str> = parts.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["blood~spray", "blood"]);
        for (_, g) in &parts {
            let program = check(g).unwrap_or_else(|p| panic!("{p:?}"));
            validate(&compile::compile(&program, &[]).wgsl);
        }
        let listens = |g: &Graph, name: &str| match g.nodes[0].inputs.get(name) {
            Some(Value::Text(t)) => t.clone(),
            _ => String::new(),
        };
        assert_eq!(listens(&parts[0].1, "layer"), "drop");
        assert_eq!(listens(&parts[1].1, "layer"), "blood~spray");
        assert!(!parts[1].1.nodes[0].inputs.contains_key("spray"));
        // A layer without a spray is itself.
        assert_eq!(super::parts("x", &parts[1].1).len(), 1);
    }

    #[test]
    fn a_layer_needs_one_spawner() {
        let graph: Graph = serde_json::from_str(
            r#"{"nodes": [{"id": "a", "kind": "spawner"}, {"id": "b", "kind": "spawner"}]}"#,
        )
        .unwrap();
        assert!(expand(&graph, None).is_err());
    }

    #[test]
    fn renderers_without_a_texture_draw_the_built_in_dot() {
        let graph: Graph = serde_json::from_str(
            r#"{
              "nodes": [
                {"id": "spawn", "kind": "spawner"},
                {"id": "draw", "kind": "billboard"},
                {"id": "trail", "kind": "ribbon"}
              ],
              "wires": [
                {"from": "spawn.out", "to": "draw.in"},
                {"from": "spawn.out", "to": "trail.in"}
              ]
            }"#,
        )
        .unwrap();
        let program = check(&graph).unwrap_or_else(|p| panic!("{p:?}"));
        let layer = compile::compile(&program, &[]);
        assert_eq!(layer.renderers.len(), 2);
        assert!(layer.renderers.iter().all(|r| r.texture.is_none()));
        // A node's preview, drawn before any renderer, too.
        let preview = check(&expand(&graph, Some("spawn")).unwrap()).unwrap();
        assert!(
            compile::compile(&preview, &[])
                .renderers
                .iter()
                .all(|r| r.texture.is_none())
        );
    }
}
