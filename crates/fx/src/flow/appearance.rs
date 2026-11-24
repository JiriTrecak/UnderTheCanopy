//! Expanding the appearance nodes: Size over life, Colour over life, Spin and Flipbook.
//! Each hands its latest value down the chain to the renderers ([`super::draw`]).

use super::out::{Look, Out, Val};
use crate::Node;

/// Size over life.
pub(super) fn size_over_life(out: &mut Out, node: &Node, look: &mut Look) {
    let id = node.id.as_str();
    let size = out.range(node, "size");
    let curve = out.over_life(node, "curve");
    look.size = Some(out.mul(id, size, curve));
    let stretch = out.number(node, "stretch");
    look.stretch = (stretch > 0.0).then(|| Val::Lit(vec![stretch]));
}

/// Colour over life.
pub(super) fn colour_over_life(out: &mut Out, node: &Node, look: &mut Look) {
    let id = node.id.as_str();
    let gradient = out.over_life(node, "gradient");
    let brightness = out.range(node, "brightness");
    let mut c = out.mul(id, gradient, brightness);
    if out.choice(node, "team") == "on" {
        let team = out.out(id, "teamColour", &[]);
        c = out.mul(id, c, team);
    }
    let mut shift = out.numbers(node, "shift");
    shift.resize(3, 0.0);
    let hue = out.number(node, "hue").abs();
    if hue > 0.0 {
        // Each particle's hue turned by up to `hue` either way.
        let (mut lo, mut hi) = (shift.clone(), shift.clone());
        lo[0] -= hue;
        hi[0] += hue;
        let roll = out.out(
            id,
            "random",
            &[("min", Val::Lit(lo)), ("max", Val::Lit(hi))],
        );
        c = out.out(id, "hsvShift", &[("colour", c), ("shift", roll)]);
    } else if shift.iter().any(|&x| x != 0.0) {
        c = out.out(id, "hsvShift", &[("colour", c), ("shift", Val::Lit(shift))]);
    }
    let opacity = out.range(node, "opacity");
    if opacity != Val::Lit(vec![1.0]) {
        let one = || Val::Lit(vec![1.0]);
        let alpha = out.out(
            id,
            "compose",
            &[("x", one()), ("y", one()), ("z", one()), ("w", opacity)],
        );
        c = out.mul(id, c, alpha);
    }
    look.colour = Some(c);
}

/// Shading: the texture's ramp, heat, erosion and additivity over life.
pub(super) fn shading(out: &mut Out, node: &Node, look: &mut Look) {
    if out.is_set(node, "ramp") {
        look.ramp = Some(out.keys(node, "ramp"));
    }
    if out.is_set(node, "heat") {
        look.heat = Some(out.over_life(node, "heat"));
    }
    if out.is_set(node, "erosion") {
        look.erosion = Some(out.over_life(node, "erosion"));
        look.softness = Some(out.number(node, "softness"));
    }
    if out.is_set(node, "additive") {
        look.additive = Some(out.over_life(node, "additive"));
    }
}

/// Spin: the particles' rotation.
pub(super) fn spin(out: &mut Out, node: &Node, look: &mut Look) {
    let id = node.id.as_str();
    let angle = out.range(node, "angle");
    let speed = out.range(node, "speed");
    let rot = if speed == Val::Lit(vec![0.0]) {
        angle
    } else {
        let age = out.out(id, "age", &[]);
        let turn = out.mul(id, age, speed);
        out.add(id, angle, turn)
    };
    look.rotation = Some(rot);
}

/// Flipbook: the texture's frame over life.
pub(super) fn flipbook(out: &mut Out, node: &Node, look: &mut Look) {
    let id = node.id.as_str();
    let (columns, rows) = (
        out.number(node, "columns").max(1.0),
        out.number(node, "rows").max(1.0),
    );
    let (first, last) = (out.number(node, "first"), out.number(node, "last"));
    let count = (last - first + 1.0).max(1.0);
    let start = if out.choice(node, "start") == "random" {
        out.out(
            id,
            "random",
            &[("min", Val::Lit(vec![0.0])), ("max", Val::Lit(vec![1.0]))],
        )
    } else {
        Val::Lit(vec![0.0])
    };
    let repeat = out.choice(node, "repeat");
    let (frame, next) = match out.choice(node, "play").as_str() {
        "random" => {
            let r = out.out(
                id,
                "random",
                &[
                    ("min", Val::Lit(vec![0.0])),
                    ("max", Val::Lit(vec![count - 0.001])),
                ],
            );
            let r = out.out(id, "floor", &[("x", r)]);
            let at = out.add(id, r.clone(), Val::Lit(vec![first]));
            (at.clone(), at)
        }
        play => {
            let (clock, per) = if play == "rate" {
                (out.out(id, "age", &[]), out.number(node, "fps") / count)
            } else {
                (out.out(id, "lifeRatio", &[]), out.number(node, "loops"))
            };
            // Frames played so far (unwrapped), then wrapped as `repeat` says.
            let t = out.mul(id, clock, Val::Lit(vec![per]));
            let t = out.add(id, t, start);
            let played = out.mul(id, t, Val::Lit(vec![count]));
            let at = wrap(out, id, &repeat, played.clone(), count);
            let step = out.out(id, "floor", &[("x", played)]);
            let step = out.add(id, step, Val::Lit(vec![1.0]));
            let next = wrap(out, id, &repeat, step, count);
            let next = out.out(id, "floor", &[("x", next)]);
            (
                out.add(id, at, Val::Lit(vec![first])),
                out.add(id, next, Val::Lit(vec![first])),
            )
        }
    };
    look.frame = Some(frame);
    look.flipbook = Some([columns, rows]);
    look.next_frame = (out.choice(node, "blend") == "on").then_some(next);
}

/// Frames played (unwrapped) as a frame of `count`: looping, holding the last, or back
/// and forth.
fn wrap(out: &mut Out, id: &str, repeat: &str, played: Val, count: f64) -> Val {
    match repeat {
        "once" => out.out(
            id,
            "clamp",
            &[
                ("x", played),
                ("min", Val::Lit(vec![0.0])),
                ("max", Val::Lit(vec![count - 0.001])),
            ],
        ),
        "pingpong" if count > 1.0 => {
            // A triangle wave over 2·(count − 1) frames.
            let span = 2.0 * (count - 1.0);
            let y = out.mul(id, played, Val::Lit(vec![1.0 / span]));
            let y = out.out(id, "fract", &[("x", y)]);
            let y = out.mul(id, y, Val::Lit(vec![span]));
            let d = out.out(
                id,
                "subtract",
                &[("a", y), ("b", Val::Lit(vec![count - 1.0]))],
            );
            let d = out.out(id, "abs", &[("x", d)]);
            out.out(
                id,
                "subtract",
                &[("a", Val::Lit(vec![count - 1.0])), ("b", d)],
            )
        }
        _ => {
            let y = out.mul(id, played, Val::Lit(vec![1.0 / count]));
            let y = out.out(id, "fract", &[("x", y)]);
            out.mul(id, y, Val::Lit(vec![count]))
        }
    }
}
