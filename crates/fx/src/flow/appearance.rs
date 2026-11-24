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
    look.colour = Some(c);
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
    let frame = match out.choice(node, "play").as_str() {
        "random" => {
            let r = out.out(
                id,
                "random",
                &[
                    ("min", Val::Lit(vec![0.0])),
                    ("max", Val::Lit(vec![count - 0.001])),
                ],
            );
            out.add(id, r, Val::Lit(vec![first]))
        }
        play => {
            let (clock, per) = if play == "rate" {
                (out.out(id, "age", &[]), out.number(node, "fps") / count)
            } else {
                (out.out(id, "lifeRatio", &[]), out.number(node, "loops"))
            };
            let t = out.mul(id, clock, Val::Lit(vec![per]));
            let t = out.add(id, t, start);
            let t = out.out(id, "fract", &[("x", t)]);
            let t = out.mul(id, t, Val::Lit(vec![count]));
            out.add(id, t, Val::Lit(vec![first]))
        }
    };
    look.frame = Some(frame);
    look.flipbook = Some([columns, rows]);
}
