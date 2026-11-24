//! Expanding Emit: the events a layer fires for other layers' Spawners.

use super::out::{Look, Out, Val, problem};
use crate::{Node, Value};

/// Emit: events other layers' Spawners listen to.
pub(super) fn emit(out: &mut Out, node: &Node, look: &mut Look) {
    let id = node.id.as_str();
    let interval = out.number(node, "interval");
    let count = out.range(node, "count");
    let p = out.named(
        id,
        "emit",
        &[("interval", Val::Lit(vec![interval])), ("count", count)],
    );
    if out.setting(node, "rateCurve").is_some() {
        // Faster or slower over the particle's life: the interval divided by it.
        let c = out.keys(node, "rateCurve");
        let curve = out.prim(id, "curve", &[]);
        if let Some(n) = out.nodes.iter_mut().find(|n| n.id == curve) {
            n.inputs.insert("curve".into(), Value::Curve(c));
        }
        let k = out.out(
            id,
            "max",
            &[
                ("a", Val::Out(format!("{curve}.value"))),
                ("b", Val::Lit(vec![1e-4])),
            ],
        );
        let every = out.out(id, "divide", &[("a", Val::Lit(vec![interval])), ("b", k)]);
        out.feed(&p, "interval", every);
    }
    let mut when = out.choice(node, "when");
    let mut gate = None;
    if when == "bounce" {
        when = "step".into();
        gate = look.hit.clone();
        if gate.is_none() {
            out.problems
                .push(problem(id, "Emit on bounce needs a Bounce before it"));
        }
    }
    if when == "end" {
        // Once, at the first step after the effect stops: a flag on the particle.
        when = "step".into();
        let name = format!(
            "ended_{}",
            id.replace(|c: char| !c.is_ascii_alphanumeric(), "_")
        );
        let running = out.out(id, "effectRunning", &[]);
        let stopped = out.out(id, "not", &[("x", running)]);
        let flag = out.prim(id, "attribute", &[]);
        out.text(&flag, "name", &name);
        let fresh = out.prim(
            id,
            "compare",
            &[
                ("a", Val::Out(format!("{flag}.x"))),
                ("b", Val::Lit(vec![0.5])),
            ],
        );
        out.text(&fresh, "op", "<");
        let mark = out.out(
            id,
            "select",
            &[
                ("condition", stopped.clone()),
                ("a", Val::Lit(vec![1.0])),
                ("b", Val::Lit(vec![0.0])),
            ],
        );
        let set = out.prim(id, "setAttribute", &[("value", mark)]);
        out.text(&set, "name", &name);
        gate = Some(out.out(
            id,
            "and",
            &[("a", stopped), ("b", Val::Out(format!("{fresh}.value")))],
        ));
    }
    out.text(&p, "when", &when);
    if let Some(c) = look.colour.clone() {
        out.feed(&p, "colour", c);
    }
    let chance = out.number(node, "chance");
    if chance < 1.0 {
        let r = out.out(
            id,
            "random",
            &[("min", Val::Lit(vec![0.0])), ("max", Val::Lit(vec![1.0]))],
        );
        let c = out.prim(id, "compare", &[("a", r), ("b", Val::Lit(vec![chance]))]);
        out.text(&c, "op", "<");
        let lucky = Val::Out(format!("{c}.value"));
        gate = Some(match gate {
            Some(g) => out.out(id, "and", &[("a", g), ("b", lucky)]),
            None => lucky,
        });
    }
    if let Some(g) = gate {
        out.feed(&p, "condition", g);
    }
}
