//! Brush presets: each brush's feel as a row of chips (Hard, Soft, Feather, Speckle,
//! Fill…), each setting the brush's strength, falloff, noise, density and spread at once
//! and drawing its profile; the size stays its own slider (`[` `]`), and the numbers stay
//! reachable under a small Custom disclosure.
//!
//! A chip is lit while the brush holds exactly its values. The last preset picked for each
//! brush is remembered for the editor's run: a map opened later starts with it.

use super::State;
use crate::theme::*;
use egui::{Color32, FontId, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use std::sync::Mutex;

/// The brushes that have presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Brush {
    /// Ground › Soil (D188).
    Ground,
    /// Sculpt › Shape (D122).
    Sculpt,
    /// Foliage › Scatter (D164).
    Scatter,
    /// Ground › Details (D133).
    Detail,
}

impl Brush {
    fn name(self) -> &'static str {
        match self {
            Brush::Ground => "ground",
            Brush::Sculpt => "sculpt",
            Brush::Scatter => "scatter",
            Brush::Detail => "detail",
        }
    }
}

/// How a chip draws its brush.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Picture {
    /// A profile across the brush: its height `strength`, its fade over the outer
    /// `falloff`, broken into flecks by `noise`.
    Profile {
        strength: f32,
        falloff: f32,
        noise: f32,
    },
    /// Pieces scattered in the chip: how many (`density`), how much their sizes differ
    /// (`spread`), and how far they turn from the stroke (`turn`, degrees; under 90 they
    /// line up).
    Pieces {
        density: f32,
        spread: f32,
        turn: f32,
    },
}

/// One preset: its name, what it does, its values (by brush, below) and its picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Preset {
    pub name: &'static str,
    pub hint: &'static str,
    pub values: Values,
}

/// What a preset sets, by brush.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Values {
    /// Ground paint: strength 0–1, falloff 0–1, noise 0–1.
    Ground {
        strength: f32,
        falloff: f32,
        noise: f32,
    },
    /// Sculpt: amount (cm, Raise, Lower, Roughen), strength (share, Smooth, Flatten,
    /// Level), falloff.
    Sculpt {
        amount: f32,
        strength: f32,
        falloff: f32,
    },
    /// Scatter: density 0–1 and the scale range (none: the set's own).
    Scatter {
        density: f32,
        scale: Option<[f32; 2]>,
    },
    /// Details: density, the pieces' size, how much of their range of sizes, the turn.
    Detail {
        density: f32,
        size: f32,
        vary: f32,
        turn: f32,
    },
}

impl Preset {
    pub fn picture(&self) -> Picture {
        match self.values {
            Values::Ground {
                strength,
                falloff,
                noise,
            } => Picture::Profile {
                strength,
                falloff,
                noise,
            },
            Values::Sculpt {
                amount, falloff, ..
            } => Picture::Profile {
                strength: (amount / 250.0).clamp(0.15, 1.0),
                falloff,
                noise: 0.0,
            },
            Values::Scatter { density, scale } => Picture::Pieces {
                density,
                spread: scale.map_or(0.3, |[a, b]| (b - a).clamp(0.0, 1.5)),
                turn: 180.0,
            },
            Values::Detail {
                density,
                vary,
                turn,
                ..
            } => Picture::Pieces {
                density,
                spread: vary * 0.6,
                turn,
            },
        }
    }
}

const fn ground(
    name: &'static str,
    hint: &'static str,
    strength: f32,
    falloff: f32,
    noise: f32,
) -> Preset {
    Preset {
        name,
        hint,
        values: Values::Ground {
            strength,
            falloff,
            noise,
        },
    }
}

const fn sculpt(
    name: &'static str,
    hint: &'static str,
    amount: f32,
    strength: f32,
    falloff: f32,
) -> Preset {
    Preset {
        name,
        hint,
        values: Values::Sculpt {
            amount,
            strength,
            falloff,
        },
    }
}

const fn scatter(
    name: &'static str,
    hint: &'static str,
    density: f32,
    scale: Option<[f32; 2]>,
) -> Preset {
    Preset {
        name,
        hint,
        values: Values::Scatter { density, scale },
    }
}

const fn detail(
    name: &'static str,
    hint: &'static str,
    density: f32,
    size: f32,
    vary: f32,
    turn: f32,
) -> Preset {
    Preset {
        name,
        hint,
        values: Values::Detail {
            density,
            size,
            vary,
            turn,
        },
    }
}

/// Ground paint's presets; Soft is the brush as it starts.
pub const GROUND: [Preset; 5] = [
    ground("Hard", "Full strength, a crisp edge", 1.0, 0.1, 0.0),
    ground("Soft", "Half strength, a soft edge", 0.5, 0.6, 0.0),
    ground(
        "Feather",
        "A light touch, fading from the middle",
        0.2,
        1.0,
        0.0,
    ),
    ground("Speckle", "Sparse, noisy flecks", 0.8, 0.5, 0.65),
    ground("Fill", "Solid to the rim", 1.0, 0.0, 0.0),
];

/// Sculpt's presets; Soft is the brush as it starts.
pub const SCULPT: [Preset; 4] = [
    sculpt("Hard", "Full strength, a crisp edge", 100.0, 1.0, 0.15),
    sculpt("Soft", "A metre, a soft edge", 100.0, 0.6, 0.6),
    sculpt(
        "Feather",
        "A light touch, fading from the middle",
        30.0,
        0.25,
        1.0,
    ),
    sculpt("Bold", "A big push, a soft edge", 250.0, 1.0, 0.45),
];

/// Scatter's presets; Even is the brush as it starts.
pub const SCATTER: [Preset; 4] = [
    scatter(
        "Speckle",
        "A few pieces, sizes mixed",
        0.12,
        Some([0.55, 1.45]),
    ),
    scatter("Light", "Sparse cover", 0.25, None),
    scatter("Even", "Even cover", 0.5, None),
    scatter("Fill", "As full as it goes", 0.85, None),
];

/// The Detail brush's presets; Even is the brush as it starts.
pub const DETAIL: [Preset; 5] = [
    detail("Speckle", "A few small pieces", 0.06, 0.8, 1.0, 180.0),
    detail("Light", "Sparse cover", 0.12, 1.0, 1.0, 180.0),
    detail("Even", "Even cover", 0.2, 1.0, 1.0, 180.0),
    detail("Fill", "Dense cover", 0.55, 1.0, 0.6, 180.0),
    detail("Trail", "Pieces along the stroke", 0.3, 0.8, 0.5, 15.0),
];

/// A brush's presets.
pub fn of(brush: Brush) -> &'static [Preset] {
    match brush {
        Brush::Ground => &GROUND,
        Brush::Sculpt => &SCULPT,
        Brush::Scatter => &SCATTER,
        Brush::Detail => &DETAIL,
    }
}

/// Gives `state`'s brush `preset`'s values (its size and kind stay).
pub fn apply(state: &mut State, preset: &Preset) {
    match preset.values {
        Values::Ground {
            strength,
            falloff,
            noise,
        } => {
            state.tools.ground_brush.strength = strength;
            state.tools.ground_brush.falloff = falloff;
            state.tools.ground_brush.noise = noise;
        }
        Values::Sculpt {
            amount,
            strength,
            falloff,
        } => {
            state.tools.sculpt.amount = amount;
            state.tools.sculpt.strength = strength;
            state.tools.sculpt.falloff = falloff;
        }
        Values::Scatter { density, scale } => {
            state.tools.scatter.density = density;
            state.tools.scatter.scale = scale;
        }
        Values::Detail {
            density,
            size,
            vary,
            turn,
        } => {
            state.tools.detail.density = density;
            state.tools.detail.size = size;
            state.tools.detail.vary = vary;
            state.tools.detail.turn = turn;
        }
    }
}

/// Whether `state`'s brush holds exactly `preset`'s values.
pub fn holds(state: &State, preset: &Preset) -> bool {
    let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
    match preset.values {
        Values::Ground {
            strength,
            falloff,
            noise,
        } => {
            near(state.tools.ground_brush.strength, strength)
                && near(state.tools.ground_brush.falloff, falloff)
                && near(state.tools.ground_brush.noise, noise)
        }
        Values::Sculpt {
            amount,
            strength,
            falloff,
        } => {
            near(state.tools.sculpt.amount, amount)
                && near(state.tools.sculpt.strength, strength)
                && near(state.tools.sculpt.falloff, falloff)
        }
        Values::Scatter { density, scale } => {
            near(state.tools.scatter.density, density)
                && match (state.tools.scatter.scale, scale) {
                    (None, None) => true,
                    (Some(a), Some(b)) => near(a[0], b[0]) && near(a[1], b[1]),
                    _ => false,
                }
        }
        Values::Detail {
            density,
            size,
            vary,
            turn,
        } => {
            near(state.tools.detail.density, density)
                && near(state.tools.detail.size, size)
                && near(state.tools.detail.vary, vary)
                && near(state.tools.detail.turn, turn)
        }
    }
}

/// The preset `state`'s brush holds, if any.
pub fn held(state: &State, brush: Brush) -> Option<&'static Preset> {
    of(brush).iter().find(|p| holds(state, p))
}

/// The preset last picked for each brush in this run of the editor.
static LAST: Mutex<Vec<(Brush, &'static str)>> = Mutex::new(Vec::new());

/// Remembers `preset` as `brush`'s last.
fn remember(brush: Brush, preset: &Preset) {
    if let Ok(mut last) = LAST.lock() {
        last.retain(|(b, _)| *b != brush);
        last.push((brush, preset.name));
    }
}

/// Gives a new map's brushes the presets last picked.
pub fn remembered(state: &mut State) {
    let last = LAST.lock().map(|l| l.clone()).unwrap_or_default();
    for (brush, name) in last {
        if let Some(preset) = of(brush).iter().find(|p| p.name == name) {
            apply(state, preset);
        }
    }
}

/// The row of `brush`'s presets, each a chip with its profile; a click gives the brush
/// its values. Returns whether one was picked.
pub fn row(ui: &mut Ui, state: &mut State, brush: Brush) -> bool {
    let presets = of(brush);
    let lit = held(state, brush).map(|p| p.name);
    let gap = 4.0;
    let count = presets.len() as f32;
    let width = ((ui.available_width() - gap * (count - 1.0)) / count).floor();
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        for preset in presets {
            if chip(ui, width, preset, lit == Some(preset.name)).clicked() {
                picked = Some(preset);
            }
        }
    });
    if let Some(preset) = picked {
        apply(state, preset);
        remember(brush, preset);
    }
    picked.is_some()
}

/// One preset's chip: its profile over its name, lit when the brush holds it.
fn chip(ui: &mut Ui, width: f32, preset: &Preset, on: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 46.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, preset.name)
    });
    let hovered = response.hovered();
    let painter = ui.painter();
    let (fill, stroke) = if on {
        (ACCENT_FILL, ACCENT)
    } else if hovered {
        (SELECTED, CONTROL)
    } else {
        (RAISED, BORDER)
    };
    painter.rect(
        rect,
        6,
        fill,
        Stroke::new(1.0, stroke),
        egui::StrokeKind::Inside,
    );
    let art = Rect::from_min_max(
        rect.min + vec2(6.0, 5.0),
        pos2(rect.max.x - 6.0, rect.min.y + 27.0),
    );
    let ink = if on { ACCENT_TEXT } else { SOFT };
    paint(painter, art, preset.picture(), ink);
    painter.text(
        pos2(rect.center().x, rect.max.y - 9.0),
        egui::Align2::CENTER_CENTER,
        preset.name,
        FontId::proportional(11.0),
        if on {
            ACCENT_TEXT
        } else if hovered {
            TEXT
        } else {
            SOFT
        },
    );
    response.on_hover_text(preset.hint)
}

/// A small deterministic hash in 0–1.
fn hash(i: u32, salt: u32) -> f32 {
    let mut h = i.wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    (h & 0xFFFF) as f32 / 65535.0
}

/// Draws `picture` in `rect` in `ink`.
pub fn paint(painter: &egui::Painter, rect: Rect, picture: Picture, ink: Color32) {
    match picture {
        Picture::Profile {
            strength,
            falloff,
            noise,
        } => {
            // The brush's weight across its width, as the strokes lay it.
            let base = rect.max.y;
            let height = rect.height();
            let steps = 28;
            let at = |k: usize| {
                let u = k as f32 / steps as f32 * 2.0 - 1.0;
                let w = super::sculpt::weight(u.abs(), 1.0, falloff) * strength;
                (rect.lerp_inside(vec2(k as f32 / steps as f32, 0.0)).x, w)
            };
            if noise > 0.0 {
                // Flecks: bars of the weight, broken where the noise takes them.
                for k in 0..=steps {
                    let (x, w) = at(k);
                    let keep = hash(k as u32, 7) > noise * 0.85;
                    if keep && w > 0.01 {
                        painter.line_segment(
                            [pos2(x, base), pos2(x, base - height * w)],
                            Stroke::new(2.0, ink.gamma_multiply(0.85)),
                        );
                    }
                }
            } else {
                let mut points: Vec<Pos2> = (0..=steps)
                    .map(|k| {
                        let (x, w) = at(k);
                        pos2(x, base - height * w)
                    })
                    .collect();
                let fill = egui::Shape::convex_polygon(
                    std::iter::once(pos2(rect.min.x, base))
                        .chain(points.iter().copied())
                        .chain(std::iter::once(pos2(rect.max.x, base)))
                        .collect(),
                    ink.gamma_multiply(0.22),
                    Stroke::NONE,
                );
                painter.add(fill);
                points.dedup();
                painter.add(egui::Shape::line(points, Stroke::new(1.5, ink)));
            }
            painter.line_segment(
                [pos2(rect.min.x, base), pos2(rect.max.x, base)],
                Stroke::new(1.0, ink.gamma_multiply(0.35)),
            );
        }
        Picture::Pieces {
            density,
            spread,
            turn,
        } => {
            let count = (density * 26.0).round().clamp(2.0, 24.0) as u32;
            let lined = turn < 90.0;
            for i in 0..count {
                let (u, v) = if lined {
                    // Along the stroke, a little either side.
                    (
                        (i as f32 + 0.5) / count as f32,
                        0.5 + (hash(i, 3) - 0.5) * 0.35,
                    )
                } else {
                    (hash(i, 1), hash(i, 2))
                };
                let r = 2.2 * (1.0 + (hash(i, 4) - 0.5) * spread * 1.6);
                let at = pos2(
                    rect.min.x + r + u * (rect.width() - 2.0 * r),
                    rect.min.y + r + v * (rect.height() - 2.0 * r),
                );
                painter.circle_filled(at, r.max(1.0), ink.gamma_multiply(0.85));
            }
        }
    }
}

/// The Custom disclosure under a brush's presets: its numbers, open or shut by a click
/// (shut at first), its title lit (`lit`) while the brush holds no preset. `body` draws
/// them.
pub fn custom(ui: &mut Ui, lit: bool, brush: Brush, body: impl FnOnce(&mut Ui)) {
    let title =
        egui::RichText::new("Custom")
            .size(11.5)
            .color(if lit { ACCENT_TEXT } else { MUTED });
    egui::CollapsingHeader::new(title)
        .id_salt(("brush custom", brush.name()))
        .default_open(false)
        .show(ui, body);
}

/// The brushes' values, the presets they hold and what the hovered brush's preview shows,
/// as data (captures).
pub fn snapshot(state: &State) -> serde_json::Value {
    let named = |brush: Brush| held(state, brush).map(|p| p.name);
    serde_json::json!({
        "paint": {
            "radius": state.tools.ground_brush.radius,
            "strength": state.tools.ground_brush.strength,
            "falloff": state.tools.ground_brush.falloff,
            "noise": state.tools.ground_brush.noise,
            "preset": named(Brush::Ground),
        },
        "sculpt": {
            "radius": state.tools.shape_radius,
            "amount": state.tools.sculpt.amount,
            "strength": state.tools.sculpt.strength,
            "falloff": state.tools.sculpt.falloff,
            "preset": named(Brush::Sculpt),
        },
        "scatter": {
            "radius": state.tools.scatter.radius,
            "density": state.tools.scatter.density,
            "scale": state.tools.scatter.scale,
            "seed": state.tools.scatter.seed,
            "preset": named(Brush::Scatter),
        },
        "detail": {
            "radius": state.tools.detail.radius,
            "density": state.tools.detail.density,
            "size": state.tools.detail.size,
            "vary": state.tools.detail.vary,
            "turn": state.tools.detail.turn,
            "preset": named(Brush::Detail),
        },
        "shown": state.caches.ghosts.shown.map(|(kind, n)| serde_json::json!({"kind": kind, "count": n})),
        "scatterPieces": state.caches.ghosts.scatter_pieces(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each brush starts on one of its presets, and every preset lights its own chip.
    #[test]
    fn a_fresh_brush_holds_a_preset_and_each_preset_holds_itself() {
        let state = State::default();
        for brush in [Brush::Ground, Brush::Sculpt, Brush::Scatter, Brush::Detail] {
            assert!(
                held(&state, brush).is_some(),
                "{brush:?} starts on a preset"
            );
            for preset in of(brush) {
                let mut s = State::default();
                apply(&mut s, preset);
                assert_eq!(held(&s, brush).map(|p| p.name), Some(preset.name));
            }
        }
    }
}
