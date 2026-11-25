//! The expansion's working state: the primitives and wires made so far ([`Out`]), with
//! the helpers every node's expansion builds from, and what the chain hands down to the
//! renderers ([`Look`]).

use super::{Default, find, nodes::FLAT};
use crate::{
    Graph, Node, Value, Wire,
    check::Problem,
    graph::{Curve, CurveKey},
};
use std::collections::BTreeMap;

/// A value source in the expansion: numbers set on a primitive, or a primitive's output.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Val {
    Lit(Vec<f64>),
    Out(String),
}

/// What the chain has set so far, handed down to the renderers.
#[derive(Debug, Clone, Default)]
pub(super) struct Look {
    pub(super) size: Option<Val>,
    pub(super) colour: Option<Val>,
    pub(super) rotation: Option<Val>,
    pub(super) frame: Option<Val>,
    pub(super) flipbook: Option<[f64; 2]>,
    /// The flipbook frame after `frame`, when frames cross-fade.
    pub(super) next_frame: Option<Val>,
    /// Shading's additivity, erosion and heat over life, its ramp and erosion softness.
    pub(super) additive: Option<Val>,
    pub(super) erosion: Option<Val>,
    pub(super) heat: Option<Val>,
    pub(super) ramp: Option<Curve>,
    pub(super) softness: Option<f64>,
    pub(super) stretch: Option<Val>,
    /// The Shape's sample before its offset (Launch's "outward").
    pub(super) shape: Option<Val>,
    /// The start position before an event's (Follow's offset).
    pub(super) birth: Option<Val>,
    /// A burst's count (Beam's share for particles not born of events).
    pub(super) count: Option<f64>,
    /// Where a particle lies down its strip, 0 to 1 (Beam's share of the batch): Ribbon's
    /// texture coordinate along its length; the particle's age when unset (a trail).
    pub(super) along: Option<Val>,
    /// The metres `along` spans (Beam's length): Ribbon's `tile` repeats along them.
    pub(super) reach: Option<Val>,
    /// Bounce's hit this step (Emit "bounce").
    pub(super) hit: Option<Val>,
    /// Born of another layer's events.
    pub(super) event_born: bool,
    /// What is left of the particle while it fades out with the effect (0–1).
    pub(super) keep: Option<Val>,
    /// How far off its path the particle is drawn (Turbulence's offset).
    pub(super) sway: Option<Val>,
}

/// The primitives an expansion has made so far.
pub(super) struct Out<'g> {
    pub(super) graph: &'g Graph,
    pub(super) nodes: Vec<Node>,
    pub(super) wires: Vec<Wire>,
    pub(super) values: BTreeMap<String, Val>,
    pub(super) problems: Vec<Problem>,
    pub(super) serial: usize,
}

impl<'g> Out<'g> {
    /// A primitive of `owner`'s, with a fresh id (`<owner>~<kind><serial>`).
    pub(super) fn prim(&mut self, owner: &str, kind: &str, inputs: &[(&str, Val)]) -> String {
        self.serial += 1;
        let id = format!("{owner}~{}{}", kind, self.serial);
        self.named(&id, kind, inputs)
    }

    /// A primitive with a fixed id (Emit: its children name it).
    pub(super) fn named(&mut self, id: &str, kind: &str, inputs: &[(&str, Val)]) -> String {
        self.nodes.push(Node {
            id: id.into(),
            kind: kind.into(),
            name: None,
            at: [0.0, 0.0],
            inputs: BTreeMap::new(),
            at_birth: false,
            collapsed: false,
        });
        for (pin, v) in inputs {
            self.feed(id, pin, v.clone());
        }
        id.into()
    }

    pub(super) fn text(&mut self, id: &str, pin: &str, text: &str) {
        if let Some(n) = self.nodes.iter_mut().find(|n| n.id == id) {
            n.inputs.insert(pin.into(), Value::Text(text.into()));
        }
    }

    pub(super) fn feed(&mut self, id: &str, pin: &str, v: Val) {
        match v {
            Val::Out(from) => self.wires.push(Wire {
                from,
                to: format!("{id}.{pin}"),
            }),
            Val::Lit(n) => {
                let value = if n.len() == 1 {
                    Value::Number(n[0])
                } else {
                    Value::Vector(n)
                };
                if let Some(node) = self.nodes.iter_mut().find(|x| x.id == id) {
                    node.inputs.insert(pin.into(), value);
                }
            }
        }
    }

    pub(super) fn out(&mut self, owner: &str, kind: &str, inputs: &[(&str, Val)]) -> Val {
        let id = self.prim(owner, kind, inputs);
        let pin = match kind {
            "sphere" | "cylinder" | "box" | "ellipsoid" | "emitter" => "position",
            _ => "value",
        };
        Val::Out(format!("{id}.{pin}"))
    }

    pub(super) fn mul(&mut self, owner: &str, a: Val, b: Val) -> Val {
        match (&a, &b) {
            (Val::Lit(x), _) if x.iter().all(|&v| v == 1.0) => return b,
            (_, Val::Lit(y)) if y.iter().all(|&v| v == 1.0) => return a,
            _ => {}
        }
        self.out(owner, "multiply", &[("a", a), ("b", b)])
    }

    pub(super) fn add(&mut self, owner: &str, a: Val, b: Val) -> Val {
        match (&a, &b) {
            (Val::Lit(x), _) if x.iter().all(|&v| v == 0.0) => return b,
            (_, Val::Lit(y)) if y.iter().all(|&v| v == 0.0) => return a,
            _ => {}
        }
        self.out(owner, "add", &[("a", a), ("b", b)])
    }

    pub(super) fn setting(&self, node: &Node, name: &str) -> Option<&'g Value> {
        let n = self.graph.nodes.iter().find(|n| n.id == node.id)?;
        n.inputs.get(name)
    }

    /// Whether a setting is given on the node or wired (optional settings apply only then).
    pub(super) fn is_set(&self, node: &Node, name: &str) -> bool {
        self.setting(node, name).is_some() || self.wired(node, name).is_some()
    }

    pub(super) fn wired(&self, node: &Node, pin: &str) -> Option<String> {
        let to = format!("{}.{pin}", node.id);
        self.graph
            .wires
            .iter()
            .find(|w| w.to == to)
            .map(|w| w.from.clone())
    }

    pub(super) fn numbers(&self, node: &Node, name: &str) -> Vec<f64> {
        match self.setting(node, name) {
            Some(Value::Number(n)) => vec![*n],
            Some(Value::Vector(v)) => v.clone(),
            _ => {
                let def = find(&node.kind).and_then(|d| d.settings.iter().find(|s| s.name == name));
                match def.map(|s| s.default) {
                    Some(Default::Number(n)) => vec![n],
                    Some(Default::Numbers(n)) => n.to_vec(),
                    _ => vec![0.0],
                }
            }
        }
    }

    pub(super) fn number(&self, node: &Node, name: &str) -> f64 {
        self.numbers(node, name).first().copied().unwrap_or(0.0)
    }

    pub(super) fn choice(&self, node: &Node, name: &str) -> String {
        match self.setting(node, name) {
            Some(Value::Text(t)) => t.clone(),
            _ => find(&node.kind)
                .and_then(|d| d.settings.iter().find(|s| s.name == name))
                .and_then(|s| match s.default {
                    Default::Text(t) => Some(t.to_owned()),
                    _ => None,
                })
                .unwrap_or_default(),
        }
    }

    pub(super) fn keys(&self, node: &Node, name: &str) -> Curve {
        if let Some(Value::Curve(c)) = self.setting(node, name) {
            return c.clone();
        }
        let keys = find(&node.kind)
            .and_then(|d| d.settings.iter().find(|s| s.name == name))
            .and_then(|s| match s.default {
                Default::Keys(k) => Some(k),
                _ => None,
            })
            .unwrap_or(FLAT);
        Curve {
            keys: keys
                .iter()
                .map(|(t, v)| CurveKey {
                    t: *t,
                    v: v.to_vec(),
                    tangent_in: None,
                    tangent_out: None,
                })
                .collect(),
        }
    }

    /// A value node's output (expanded once).
    pub(super) fn value_node(&mut self, end: &str) -> Option<Val> {
        let (id, _) = Wire::split(end)?;
        if let Some(v) = self.values.get(id) {
            return Some(v.clone());
        }
        let node = self.graph.nodes.iter().find(|n| n.id == id)?.clone();
        let v = match node.kind.as_str() {
            "randomRange" => {
                let (min, max) = (self.numbers(&node, "min"), self.numbers(&node, "max"));
                self.out(
                    &node.id,
                    "random",
                    &[("min", Val::Lit(min)), ("max", Val::Lit(max))],
                )
            }
            "curveOverLife" | "gradientOverLife" => {
                let name = if node.kind == "curveOverLife" {
                    "curve"
                } else {
                    "gradient"
                };
                let c = self.keys(&node, name);
                let id = self.prim(&node.id, "curve", &[]);
                if let Some(n) = self.nodes.iter_mut().find(|n| n.id == id) {
                    n.inputs.insert("curve".into(), Value::Curve(c));
                }
                Val::Out(format!("{id}.value"))
            }
            "curveOverTime" => {
                let c = self.keys(&node, "curve");
                let period = self.number(&node, "period").max(1e-3);
                let clock = if self.choice(&node, "clock") == "effect" {
                    "effectTime"
                } else {
                    "age"
                };
                let age = self.out(&node.id, clock, &[]);
                let cycles = self.mul(&node.id, age, Val::Lit(vec![1.0 / period]));
                let x = self.out(&node.id, "fract", &[("x", cycles)]);
                let id = self.prim(&node.id, "curve", &[("x", x)]);
                if let Some(n) = self.nodes.iter_mut().find(|n| n.id == id) {
                    n.inputs.insert("curve".into(), Value::Curve(c));
                }
                Val::Out(format!("{id}.value"))
            }
            "particleValue" => match self.choice(&node, "value").as_str() {
                "age" => self.out(&node.id, "age", &[]),
                "speed" => {
                    let v = self.out(&node.id, "velocity", &[]);
                    self.out(&node.id, "length", &[("x", v)])
                }
                "height" => {
                    let p = self.out(&node.id, "position", &[]);
                    let id = self.prim(&node.id, "split", &[("value", p)]);
                    Val::Out(format!("{id}.y"))
                }
                "position" => self.out(&node.id, "position", &[]),
                "velocity" => self.out(&node.id, "velocity", &[]),
                _ => self.out(&node.id, "lifeRatio", &[]),
            },
            other => {
                self.problems
                    .push(problem(&node.id, &format!("{other} is not a value node")));
                return None;
            }
        };
        self.values.insert(id.to_owned(), v.clone());
        Some(v)
    }

    /// A setting as a value: its wire, else its range (a random roll when min ≠ max).
    pub(super) fn range(&mut self, node: &Node, name: &str) -> Val {
        if let Some(from) = self.wired(node, name)
            && let Some(v) = self.value_node(&from)
        {
            return v;
        }
        let n = self.numbers(node, name);
        match n[..] {
            [min, max] if min != max => self.out(
                &node.id,
                "random",
                &[("min", Val::Lit(vec![min])), ("max", Val::Lit(vec![max]))],
            ),
            [v, ..] => Val::Lit(vec![v]),
            [] => Val::Lit(vec![0.0]),
        }
    }

    /// A vector or curve setting as a value: its wire, else its numbers.
    pub(super) fn plain(&mut self, node: &Node, name: &str) -> Val {
        if let Some(from) = self.wired(node, name)
            && let Some(v) = self.value_node(&from)
        {
            return v;
        }
        Val::Lit(self.numbers(node, name))
    }

    /// A curve or gradient setting sampled by life: its wire, else the curve.
    pub(super) fn over_life(&mut self, node: &Node, name: &str) -> Val {
        if let Some(from) = self.wired(node, name)
            && let Some(v) = self.value_node(&from)
        {
            return v;
        }
        let c = self.keys(node, name);
        let id = self.prim(&node.id, "curve", &[]);
        if let Some(n) = self.nodes.iter_mut().find(|n| n.id == id) {
            n.inputs.insert("curve".into(), Value::Curve(c));
        }
        Val::Out(format!("{id}.value"))
    }
}

pub(super) fn problem(node: &str, message: &str) -> Problem {
    Problem {
        node: (!node.is_empty()).then(|| node.to_owned()),
        pin: None,
        message: message.into(),
    }
}
