//! Expanding the nodes that move particles: Physics, Turbulence, Orbit, Path, Beam and
//! Bounce.

use super::out::{Look, Out, Val};
use crate::Node;

/// Physics: gravity, drag and wind.
pub(super) fn physics(out: &mut Out, node: &Node, _look: &mut Look) {
    let id = node.id.as_str();
    let (gravity, wind, drag) = (
        out.numbers(node, "gravity"),
        out.numbers(node, "wind"),
        out.number(node, "drag"),
    );
    let undragged = drag > 0.0 && out.choice(node, "dragGravity") == "off";
    // Drag eases velocity to the wind: dv = −k(v − w) = −kv + kw.
    let push: Vec<f64> = (0..3)
        .map(|i| {
            let g = if undragged {
                0.0
            } else {
                gravity.get(i).copied().unwrap_or(0.0)
            };
            g + drag * wind.get(i).copied().unwrap_or(0.0)
        })
        .collect();
    if push.iter().any(|&x| x != 0.0) {
        out.prim(id, "acceleration", &[("acceleration", Val::Lit(push))]);
    }
    if drag > 0.0 {
        out.prim(id, "drag", &[("strength", Val::Lit(vec![drag]))]);
    }
    if undragged && gravity.iter().any(|&g| g != 0.0) {
        out.prim(
            id,
            "fall",
            &[
                ("gravity", Val::Lit(gravity.clone())),
                ("drag", Val::Lit(vec![drag])),
            ],
        );
    }
}

/// Turbulence: a noise field pushing particles about, or setting them off their path.
pub(super) fn turbulence(out: &mut Out, node: &Node, look: &mut Look) {
    let id = node.id.as_str();
    let (strength, scale, speed) = (
        out.number(node, "strength"),
        out.number(node, "scale"),
        out.number(node, "speed"),
    );
    let offset = out.choice(node, "mode") == "offset";
    let mut p = out.out(id, "position", &[]);
    if offset {
        // Each particle reads the field a little apart, so neighbours sway apart.
        let apart = out.out(
            id,
            "random",
            &[
                ("min", Val::Lit(vec![0.0; 3])),
                ("max", Val::Lit(vec![0.35 * scale; 3])),
            ],
        );
        p = out.add(id, p, apart);
    }
    let n = out.out(
        id,
        "noise",
        &[
            ("position", p),
            ("scale", Val::Lit(vec![1.0 / scale.max(0.01)])),
            ("speed", Val::Lit(vec![speed])),
        ],
    );
    if offset {
        // Drawn off the path, which itself stays as the other nodes make it.
        let life = out.out(id, "lifeRatio", &[]);
        let grow = out.mul(id, life, Val::Lit(vec![4.0]));
        let grow = out.out(id, "min", &[("a", grow), ("b", Val::Lit(vec![1.0]))]);
        let reach = out.mul(id, grow, Val::Lit(vec![strength]));
        let offset = out.mul(id, n, reach);
        look.sway = Some(match look.sway.take() {
            Some(before) => out.add(id, before, offset),
            None => offset,
        });
        return;
    }
    let a = out.mul(id, n, Val::Lit(vec![strength]));
    out.prim(id, "acceleration", &[("acceleration", a)]);
}

/// Orbit: particles circling the emitter.
pub(super) fn orbit(out: &mut Out, node: &Node, _look: &mut Look) {
    let id = node.id.as_str();
    let speed = out.range(node, "speed");
    let speed = out.mul(id, speed, Val::Lit(vec![std::f64::consts::PI / 180.0]));
    let axis = out.plain(node, "axis");
    out.prim(id, "orbit", &[("speed", speed), ("axis", axis.clone())]);
    let pull = out.number(node, "pull");
    if pull != 0.0 {
        out.prim(
            id,
            "pull",
            &[("strength", Val::Lit(vec![pull])), ("axis", axis)],
        );
    }
}

/// Path: particles carried along a line between anchors.
pub(super) fn path(out: &mut Out, node: &Node, _look: &mut Look) {
    let id = node.id.as_str();
    let from = out.choice(node, "from");
    let a = anchor(out, id, &from);
    let a_off = out.plain(node, "fromOffset");
    let a = out.add(id, a, a_off);
    let to = out.choice(node, "to");
    let b = anchor(out, id, &to);
    let b_off = out.plain(node, "toOffset");
    let b = out.add(id, b, b_off);
    let t = out.over_life(node, "progress");
    let mut at = out.out(id, "lerp", &[("a", a), ("b", b), ("t", t.clone())]);
    let arc = out.number(node, "arc");
    if arc != 0.0 {
        let rest = out.out(
            id,
            "subtract",
            &[("a", Val::Lit(vec![1.0])), ("b", t.clone())],
        );
        let bump = out.mul(id, t, rest);
        let bump = out.mul(id, bump, Val::Lit(vec![4.0 * arc]));
        let zero = || Val::Lit(vec![0.0]);
        let lift = out.out(
            id,
            "makeVector",
            &[("x", zero()), ("y", bump), ("z", zero())],
        );
        at = out.add(id, at, lift);
    }
    out.prim(id, "setPosition", &[("position", at)]);
}

/// Beam: particles spread along the line from the caster to the target.
pub(super) fn beam(out: &mut Out, node: &Node, look: &mut Look) {
    let id = node.id.as_str();
    let share = if look.event_born {
        let e = out.prim(id, "event", &[]);
        Val::Out(format!("{e}.share"))
    } else {
        let i = out.out(id, "spawnIndex", &[]);
        let n = (look.count.unwrap_or(2.0) - 1.0).max(1.0);
        out.mul(id, i, Val::Lit(vec![1.0 / n]))
    };
    look.along = Some(share.clone());
    let t = out.prim(id, "target", &[]);
    let a_off = out.plain(node, "fromOffset");
    let a = out.add(id, Val::Out(format!("{t}.source")), a_off);
    let b_off = out.plain(node, "toOffset");
    let b = out.add(id, Val::Out(format!("{t}.position")), b_off);
    let line = out.out(id, "subtract", &[("a", b.clone()), ("b", a.clone())]);
    look.reach = Some(out.out(id, "length", &[("x", line)]));
    let hops = out.number(node, "hops");
    if hops > 0.0 {
        let fork = out.number(node, "fork").max(0.0).round();
        let bolt = out.prim(
            id,
            "bolt",
            &[
                ("from", a),
                ("to", b),
                ("share", share),
                ("jitter", Val::Lit(vec![out.number(node, "jitter")])),
                ("bends", Val::Lit(vec![out.number(node, "bends")])),
                ("hops", Val::Lit(vec![hops])),
                ("fork", Val::Lit(vec![fork])),
            ],
        );
        if fork > 0.0 {
            // A fork fades towards its tip.
            let fade = Val::Out(format!("{bolt}.fade"));
            look.keep = Some(match look.keep.take() {
                Some(keep) => out.mul(id, keep, fade),
                None => fade,
            });
        }
        out.prim(
            id,
            "setPosition",
            &[("position", Val::Out(format!("{bolt}.position")))],
        );
        return;
    }
    let mut at = out.out(
        id,
        "lerp",
        &[("a", a.clone()), ("b", b.clone()), ("t", share.clone())],
    );
    let amplitude = out.number(node, "amplitude");
    if amplitude != 0.0 {
        let line = out.out(id, "subtract", &[("a", b), ("b", a)]);
        let side = out.out(
            id,
            "cross",
            &[("a", line), ("b", Val::Lit(vec![0.0, 1.0, 0.0]))],
        );
        let side = out.out(id, "normalize", &[("x", side)]);
        let tau = std::f64::consts::TAU;
        let (waves, speed) = (out.number(node, "waves"), out.number(node, "speed"));
        let along = out.mul(id, share, Val::Lit(vec![waves * tau]));
        let time = out.out(id, "effectTime", &[]);
        let time = out.mul(id, time, Val::Lit(vec![speed * tau]));
        let phase = out.add(id, along, time);
        let wave = out.out(id, "sin", &[("x", phase)]);
        let wave = out.mul(id, wave, Val::Lit(vec![amplitude]));
        let sway = out.mul(id, side, wave);
        at = out.add(id, at, sway);
    }
    let jitter = out.number(node, "jitter");
    if jitter != 0.0 {
        let p = out.out(id, "position", &[]);
        let n = out.out(
            id,
            "noise",
            &[
                ("position", p),
                ("scale", Val::Lit(vec![1.0])),
                ("speed", Val::Lit(vec![6.0])),
            ],
        );
        let n = out.mul(id, n, Val::Lit(vec![jitter]));
        at = out.add(id, at, n);
    }
    out.prim(id, "setPosition", &[("position", at)]);
}

/// Bounce: particles striking the ground.
pub(super) fn bounce(out: &mut Out, node: &Node, look: &mut Look) {
    let id = node.id.as_str();
    let (restitution, friction) = (
        out.number(node, "restitution"),
        out.number(node, "friction"),
    );
    let p = out.out(id, "position", &[]);
    let v = out.out(id, "velocity", &[]);
    let ps = out.prim(id, "split", &[("value", p.clone())]);
    let vs = out.prim(id, "split", &[("value", v.clone())]);
    let pin = |n: &str, c: &str| Val::Out(format!("{n}.{c}"));
    let below = out.prim(
        id,
        "compare",
        &[("a", pin(&ps, "y")), ("b", Val::Lit(vec![0.0]))],
    );
    out.text(&below, "op", "<");
    let falling = out.prim(
        id,
        "compare",
        &[("a", pin(&vs, "y")), ("b", Val::Lit(vec![0.0]))],
    );
    out.text(&falling, "op", "<");
    let hit = out.out(
        id,
        "and",
        &[("a", pin(&below, "value")), ("b", pin(&falling, "value"))],
    );
    if out.choice(node, "onHit") == "die" {
        out.prim(id, "kill", &[("condition", hit.clone())]);
    } else {
        let keep = 1.0 - friction;
        let vx = out.mul(id, pin(&vs, "x"), Val::Lit(vec![keep]));
        let vy = out.mul(id, pin(&vs, "y"), Val::Lit(vec![-restitution]));
        let vz = out.mul(id, pin(&vs, "z"), Val::Lit(vec![keep]));
        let bounced = out.out(id, "makeVector", &[("x", vx), ("y", vy), ("z", vz)]);
        let nv = out.out(
            id,
            "select",
            &[("condition", hit.clone()), ("a", bounced), ("b", v)],
        );
        out.prim(id, "setVelocity", &[("velocity", nv)]);
        let ground = out.out(
            id,
            "makeVector",
            &[
                ("x", pin(&ps, "x")),
                ("y", Val::Lit(vec![0.0])),
                ("z", pin(&ps, "z")),
            ],
        );
        let np = out.out(
            id,
            "select",
            &[("condition", hit.clone()), ("a", ground), ("b", p)],
        );
        out.prim(id, "setPosition", &[("position", np)]);
    }
    look.hit = Some(hit);
}

/// Where an anchor is now, in the emitter's space.
fn anchor(out: &mut Out, owner: &str, which: &str) -> Val {
    match which {
        "caster" | "target" => {
            let t = out.prim(owner, "target", &[]);
            let pin = if which == "caster" {
                "source"
            } else {
                "position"
            };
            Val::Out(format!("{t}.{pin}"))
        }
        _ => out.out(owner, "emitter", &[]),
    }
}
