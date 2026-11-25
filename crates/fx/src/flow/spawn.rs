//! Expanding the nodes that start particles: Spawner, Shape and Launch.

use super::out::{Look, Out, Val};
use crate::{Node, Value};

/// Spawner: when particles are born and how long they live.
pub(super) fn spawner(out: &mut Out, node: &Node, look: &mut Look) {
    let id = node.id.as_str();
    match out.choice(node, "mode").as_str() {
        "stream" => {
            let (rate, delay, duration) = (
                out.number(node, "rate"),
                out.number(node, "delay"),
                out.number(node, "duration"),
            );
            let p = out.prim(
                id,
                "rate",
                &[
                    ("rate", Val::Lit(vec![rate])),
                    ("start", Val::Lit(vec![delay])),
                    ("duration", Val::Lit(vec![duration])),
                    ("limit", Val::Lit(vec![out.number(node, "limit")])),
                ],
            );
            if out.setting(node, "rateCurve").is_some() {
                let c = out.keys(node, "rateCurve");
                if let Some(n) = out.nodes.iter_mut().find(|n| n.id == p) {
                    n.inputs.insert("curve".into(), Value::Curve(c));
                }
            }
        }
        "event" => {
            let (layer, event) = (out.choice(node, "layer"), out.choice(node, "event"));
            let p = out.prim(id, "onEvent", &[]);
            out.text(&p, "layer", &layer);
            out.text(&p, "event", &event);
            look.event_born = true;
        }
        _ => {
            let (count, time, every) = (
                out.number(node, "count"),
                out.number(node, "time"),
                out.number(node, "every"),
            );
            out.prim(
                id,
                "burst",
                &[
                    ("count", Val::Lit(vec![count])),
                    ("time", Val::Lit(vec![time])),
                    ("every", Val::Lit(vec![every])),
                    ("limit", Val::Lit(vec![out.number(node, "limit")])),
                ],
            );
            look.count = Some(count);
        }
    }
    let life = out.range(node, "life");
    out.prim(id, "setLife", &[("life", life)]);
    if out.choice(node, "ends") == "effect" {
        let fade = out.number(node, "fade");
        ends(out, id, fade, look);
    }
}

/// Shape: where particles are born.
pub(super) fn shape(out: &mut Out, node: &Node, look: &mut Look) {
    let id = node.id.as_str();
    let (radius, inner, height) = (
        out.number(node, "radius"),
        out.number(node, "inner"),
        out.number(node, "height"),
    );
    let surface = out.choice(node, "fill") == "surface";
    let inner = if surface { 1.0 } else { inner };
    let r = |v: f64| Val::Lit(vec![v]);
    let sample = match out.choice(node, "shape").as_str() {
        "point" => None,
        "disc" => Some(out.out(
            id,
            "cylinder",
            &[
                ("radius", r(radius)),
                ("height", r(0.0)),
                ("inner", r(inner)),
            ],
        )),
        "ring" => Some(out.out(
            id,
            "cylinder",
            &[
                ("radius", r(radius)),
                ("height", r(height)),
                ("inner", r(inner.max(0.95))),
            ],
        )),
        "cylinder" => Some(out.out(
            id,
            "cylinder",
            &[
                ("radius", r(radius)),
                ("height", r(height)),
                ("inner", r(inner)),
            ],
        )),
        "box" => {
            let size = out.numbers(node, "size");
            Some(out.out(id, "box", &[("size", Val::Lit(size))]))
        }
        "ellipsoid" => {
            let size = out.numbers(node, "size");
            let radii = (0..3)
                .map(|i| radius * size.get(i).copied().unwrap_or(1.0))
                .collect();
            Some(out.out(
                id,
                "ellipsoid",
                &[("radius", Val::Lit(radii)), ("inner", r(inner))],
            ))
        }
        _ => Some(out.out(id, "sphere", &[("radius", r(radius)), ("inner", r(inner))])),
    };
    let offset = out.plain(node, "offset");
    let mut at = match &sample {
        Some(s) => out.add(id, s.clone(), offset),
        None => offset,
    };
    // Births happen where the emitter is now (a missile's head as it flies; the
    // effect's origin otherwise), or where the event happened.
    let base = if look.event_born {
        let e = out.prim(id, "event", &[]);
        Val::Out(format!("{e}.position"))
    } else {
        out.out(id, "emitter", &[])
    };
    at = out.add(id, at, base);
    let offset = out.plain(node, "offset");
    look.birth = Some(match &sample {
        Some(s) => out.add(id, s.clone(), offset),
        None => offset,
    });
    look.shape = sample;
    out.prim(id, "setPosition", &[("position", at)]);
    let with = out.choice(node, "follow");
    if with != "none" {
        follow(out, id, &with, look);
    }
}

/// Launch: the velocity particles are born with.
pub(super) fn launch(out: &mut Out, node: &Node, look: &mut Look) {
    let id = node.id.as_str();
    let axis = out.numbers(node, "axis");
    let dir = match out.choice(node, "direction").as_str() {
        "up" => Val::Lit(vec![0.0, 1.0, 0.0]),
        "axis" => Val::Lit(normalized(&axis)),
        "random" => out.out(id, "randomDirection", &[]),
        "cap" => {
            // Evenly over the sphere between the inner and outer cones (full openings).
            let half = |deg: f64| (deg * 0.5).to_radians().cos();
            let (outer, inner) = (
                half(out.number(node, "angle")),
                half(out.number(node, "inner")),
            );
            out.out(
                id,
                "capDirection",
                &[
                    ("axis", Val::Lit(normalized(&axis))),
                    ("inner", Val::Lit(vec![inner])),
                    ("outer", Val::Lit(vec![outer])),
                ],
            )
        }
        "cone" => {
            let spread = (out.number(node, "angle").to_radians() * 0.5).tan();
            let d = out.out(id, "randomDirection", &[]);
            let d = out.mul(id, d, Val::Lit(vec![spread]));
            let d = out.add(id, d, Val::Lit(normalized(&axis)));
            out.out(id, "normalize", &[("x", d)])
        }
        _ => match look.shape.clone() {
            Some(s) => out.out(id, "normalize", &[("x", s)]),
            None => out.out(id, "randomDirection", &[]),
        },
    };
    let speed = out.range(node, "speed");
    let mut v = out.mul(id, dir, speed);
    let inherit = out.number(node, "inherit");
    if inherit != 0.0 {
        let from = if look.event_born {
            let e = out.prim(id, "event", &[]);
            Val::Out(format!("{e}.velocity"))
        } else {
            out.out(id, "emitterVelocity", &[])
        };
        let pv = out.mul(id, from, Val::Lit(vec![inherit]));
        v = out.add(id, v, pv);
    }
    out.prim(id, "setVelocity", &[("velocity", v)]);
}

/// Keeps particles at their start offset from `with` (the parent particle, dying with it;
/// the emitter; or the target) as it moves.
fn follow(out: &mut Out, id: &str, with: &str, look: &Look) {
    let base = match with {
        "emitter" => out.out(id, "emitter", &[]),
        "target" => {
            let t = out.prim(id, "target", &[]);
            Val::Out(format!("{t}.position"))
        }
        _ => {
            let p = out.prim(id, "parent", &[]);
            let gone = out.out(id, "not", &[("x", Val::Out(format!("{p}.alive")))]);
            out.prim(id, "kill", &[("condition", gone)]);
            Val::Out(format!("{p}.position"))
        }
    };
    let offset = look.birth.clone().unwrap_or(Val::Lit(vec![0.0, 0.0, 0.0]));
    let at = out.add(id, base, offset);
    out.prim(id, "keepAt", &[("position", at)]);
}

/// Particles end with the effect: at once, or fading out over `fade` seconds (the
/// renderer's colour takes the fade).
fn ends(out: &mut Out, id: &str, fade: f64, look: &mut Look) {
    let running = out.out(id, "effectRunning", &[]);
    if fade <= 0.0 {
        let stopped = out.out(id, "not", &[("x", running)]);
        out.prim(id, "kill", &[("condition", stopped)]);
    } else {
        // A timer that runs once the effect stops: 0 → 1 over `fade` (still while it runs).
        let name = format!(
            "ends_{}",
            id.replace(|c: char| !c.is_ascii_alphanumeric(), "_")
        );
        let t = out.prim(id, "attribute", &[]);
        out.text(&t, "name", &name);
        let rate = out.prim(
            id,
            "select",
            &[
                ("a", Val::Lit(vec![0.0])),
                ("b", Val::Lit(vec![1.0 / (60.0 * fade)])),
            ],
        );
        out.feed(&rate, "condition", running);
        let next = out.add(
            id,
            Val::Out(format!("{t}.x")),
            Val::Out(format!("{rate}.value")),
        );
        let next = out.out(id, "clamp", &[("x", next)]);
        let set = out.prim(id, "setAttribute", &[("value", next.clone())]);
        out.text(&set, "name", &name);
        let done = out.prim(
            id,
            "compare",
            &[("a", next.clone()), ("b", Val::Lit(vec![1.0]))],
        );
        out.text(&done, "op", ">=");
        out.prim(
            id,
            "kill",
            &[("condition", Val::Out(format!("{done}.value")))],
        );
        let keep = out.out(id, "subtract", &[("a", Val::Lit(vec![1.0])), ("b", next)]);
        look.keep = Some(keep);
    }
}

fn normalized(v: &[f64]) -> Vec<f64> {
    let l = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    if l == 0.0 {
        vec![0.0, 1.0, 0.0]
    } else {
        v.iter().map(|x| x / l).collect()
    }
}
