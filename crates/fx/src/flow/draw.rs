//! Expanding the renderers (Billboard, Ribbon), which draw what the chain handed down;
//! a chain previewed before its renderer draws as small white dots.

use super::out::{Look, Out, Val};
use crate::Node;

/// Billboard and Ribbon.
pub(super) fn renderer(out: &mut Out, node: &Node, look: &mut Look) {
    draw(out, &node.id, look, Some(node));
}

/// Gives renderer primitive `p` its texture; without one it draws the built-in soft dot.
fn set_texture(out: &mut Out, p: &str, texture: &str) {
    if !texture.is_empty() {
        out.text(p, "texture", texture);
    }
}

/// The renderer at the end of the chain (`node`), or the default white dots.
pub(super) fn draw(out: &mut Out, owner: &str, look: &Look, node: Option<&Node>) {
    let kind = node.map_or("billboard", |n| n.kind.as_str());
    let size = look.size.clone().unwrap_or(Val::Lit(vec![0.3]));
    let mut colour = look
        .colour
        .clone()
        .unwrap_or(Val::Lit(vec![1.0, 1.0, 1.0, 1.0]));
    if let Some(keep) = look.keep.clone() {
        colour = out.mul(owner, colour, keep);
    }
    let mut inputs = vec![("colour", colour)];
    if let Some(sway) = look.sway.clone() {
        let p = out.out(owner, "position", &[]);
        inputs.push(("position", out.add(owner, p, sway)));
    }
    if kind == "ribbon" {
        let node = node.expect("ribbon node");
        inputs.push(("width", size));
        let p = out.prim(owner, "ribbon", &inputs);
        let (texture, blend) = (out.choice(node, "texture"), out.choice(node, "blend"));
        set_texture(out, &p, &texture);
        out.text(&p, "blend", &blend);
        let along = along(out, owner, node, look);
        out.feed(&p, "along", along);
        shade(out, owner, &p, look);
        return;
    }
    inputs.push(("size", size));
    let p = out.prim(owner, "billboard", &inputs);
    if let Some(r) = look.rotation.clone() {
        out.feed(&p, "rotation", r);
    }
    if let (Some(f), Some(fb)) = (look.frame.clone(), look.flipbook) {
        out.feed(&p, "frame", f);
        out.feed(&p, "flipbook", Val::Lit(fb.to_vec()));
        if look.next_frame.is_some() {
            out.feed(&p, "crossfade", Val::Lit(vec![1.0]));
        }
    }
    shade(out, owner, &p, look);
    if let Some(ramp) = &look.ramp
        && let Some(n) = out.nodes.iter_mut().find(|n| n.id == p)
    {
        n.inputs
            .insert("ramp".into(), crate::Value::Curve(ramp.clone()));
    }
    if let Some(softness) = look.softness {
        out.feed(&p, "softness", Val::Lit(vec![softness]));
    }
    let Some(node) = node else {
        return;
    };
    let texture = out.choice(node, "texture");
    set_texture(out, &p, &texture);
    let blend = out.choice(node, "blend");
    out.text(&p, "blend", &blend);
    let soft = out.number(node, "soft");
    out.feed(&p, "soft", Val::Lit(vec![soft]));
    for name in ["core", "aspect", "taper"] {
        if out.setting(node, name).is_some() {
            let v = out.number(node, name);
            out.feed(&p, name, Val::Lit(vec![v]));
        }
    }
    let facing = out.choice(node, "facing");
    let (mode, axis) = match facing.as_str() {
        "ground" => ("plane", Some(Val::Lit(vec![0.0, 1.0, 0.0]))),
        "axis" => ("axis", Some(out.plain(node, "axis"))),
        "column" => ("column", Some(out.plain(node, "axis"))),
        "velocity" => {
            let v = out.out(owner, "velocity", &[]);
            let aspect = out.number(node, "aspect");
            if look.stretch.is_none() && aspect != 1.0 {
                // As long as `aspect` times its width, along its velocity.
                let along = out.out(owner, "normalize", &[("x", v)]);
                let reach = out.mul(owner, size_of(look), Val::Lit(vec![aspect - 1.0]));
                ("spheroid", Some(out.mul(owner, along, reach)))
            } else {
                let k = look.stretch.clone().unwrap_or(Val::Lit(vec![0.05]));
                ("spheroid", Some(out.mul(owner, v, k)))
            }
        }
        _ => match look.stretch.clone() {
            Some(k) => {
                let v = out.out(owner, "velocity", &[]);
                ("spheroid", Some(out.mul(owner, v, k)))
            }
            None => ("camera", None),
        },
    };
    out.text(&p, "mode", mode);
    if let Some(a) = axis {
        out.feed(&p, "axis", a);
    }
}

/// A ribbon's texture coordinate down its length: `tiling` times from the caster to the
/// target along a beam, from the newest point to the oldest along a trail; or with `tile`,
/// repeating every `tile` metres from its head (the caster, or the emitter a trail leaves
/// behind); `scroll` repeats a second slide it along.
fn along(out: &mut Out, owner: &str, node: &Node, look: &Look) -> Val {
    let (tiling, tile, scroll) = (
        out.number(node, "tiling"),
        out.number(node, "tile"),
        out.number(node, "scroll"),
    );
    let mut along = if tile > 0.0 {
        let metres = match (look.along.clone(), look.reach.clone()) {
            (Some(share), Some(reach)) => out.mul(owner, share, reach),
            _ => {
                let p = out.out(owner, "position", &[]);
                let head = out.out(owner, "emitter", &[]);
                let behind = out.out(owner, "subtract", &[("a", p), ("b", head)]);
                out.out(owner, "length", &[("x", behind)])
            }
        };
        out.mul(owner, metres, Val::Lit(vec![1.0 / tile]))
    } else {
        let along = match look.along.clone() {
            Some(along) => along,
            None => out.out(owner, "lifeRatio", &[]),
        };
        out.mul(owner, along, Val::Lit(vec![tiling]))
    };
    if scroll != 0.0 {
        let time = out.out(owner, "effectTime", &[]);
        let slide = out.mul(owner, time, Val::Lit(vec![scroll]));
        along = out.add(owner, along, slide);
    }
    along
}

/// The size the chain hands down (the small white dots' when unset).
fn size_of(look: &Look) -> Val {
    look.size.clone().unwrap_or(Val::Lit(vec![0.3]))
}

/// Feeds renderer primitive `p` the chain's shading: additivity (below 0: the renderer's
/// blend), erosion threshold, heat and the next flipbook frame.
fn shade(out: &mut Out, owner: &str, p: &str, look: &Look) {
    let parts = [
        look.additive.clone(),
        look.erosion.clone(),
        look.heat.clone(),
        look.next_frame.clone(),
    ];
    if parts.iter().all(Option::is_none) {
        return;
    }
    let [additive, erosion, heat, next] = parts;
    let shade = out.out(
        owner,
        "compose",
        &[
            ("x", additive.unwrap_or(Val::Lit(vec![-1.0]))),
            ("y", erosion.unwrap_or(Val::Lit(vec![0.0]))),
            ("z", heat.unwrap_or(Val::Lit(vec![1.0]))),
            ("w", next.unwrap_or(Val::Lit(vec![0.0]))),
        ],
    );
    out.feed(p, "shade", shade);
}
