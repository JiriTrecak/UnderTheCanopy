//! Layout's River tool (D191): rivers drawn as open curves (`curve`), each control point
//! with its water's surface height, its width and its depth, interpolated along the river;
//! where the surface falls faster than a metre a metre the river is a waterfall. The panel
//! sets a held point's values, and Slope sets the surfaces evenly from the first point to
//! the last.

use super::curve;
use crate::map::Session;
use crate::tabs::Edit;
use crate::theme::*;
use canopy_content::map::curves::{MAX_DEPTH, RIVER_WIDTH, River};

/// The River tool's state: its curve, and what a new river takes.
#[derive(Debug, Clone)]
pub struct Tool {
    pub curve: curve::Tool,
    /// A new river's surface, width and depth, metres.
    pub surface: f32,
    pub width: f32,
    pub depth: f32,
}

impl Default for Tool {
    fn default() -> Self {
        Self {
            curve: curve::Tool::default(),
            // Level 1's water (D141), a quarter level under its ground.
            surface: 2.25,
            width: 6.0,
            depth: 1.5,
        }
    }
}

/// A river's list of values `list` with point `i`'s set to `v` (the list as long as its
/// points, a shorter list's last value repeated).
fn set_value(list: &mut Vec<f32>, points: usize, i: usize, v: f32) {
    let last = list.last().copied().unwrap_or(v);
    list.resize(points.max(list.len()), last);
    if let Some(slot) = list.get_mut(i) {
        *slot = (v * 100.0).round() / 100.0;
    }
}

/// The surfaces of `r` sloping evenly from its first point's to its last's, by the
/// distance between its points.
pub fn sloped(r: &River) -> Vec<f32> {
    let n = r.points.len();
    let value = |i: usize| {
        r.surface
            .get(i)
            .or(r.surface.last())
            .copied()
            .unwrap_or(0.0)
    };
    let (first, last) = (value(0), value(n.saturating_sub(1)));
    let mut run = vec![0.0f32; n];
    for i in 1..n {
        let (a, b) = (r.points[i - 1], r.points[i]);
        run[i] = run[i - 1] + ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
    }
    let total = run.last().copied().unwrap_or(0.0).max(1e-3);
    run.iter()
        .map(|d| ((first + (last - first) * d / total) * 100.0).round() / 100.0)
        .collect()
}

/// How many waterfalls `r` has: the stretches of its course that fall.
pub fn waterfalls(r: &River) -> usize {
    let course = r.course();
    course
        .iter()
        .enumerate()
        .filter(|(k, reach)| reach.falls && (*k == 0 || !course[k - 1].falls))
        .count()
}

/// The panel: a new river's values, or the held river's point's, its slope and its
/// waterfalls.
pub fn panel(ui: &mut egui::Ui, session: &mut Session, edits: &mut Vec<Edit>) {
    use super::strip::{heading, note, section};
    heading(ui, "Layout", "Rivers");
    let held = curve::panel_head::<River>(ui, session);
    let (low, high) = RIVER_WIDTH;
    match &held {
        None => {
            section(ui, "A new river");
            let t = &mut session.blocks.river;
            ui.add(
                egui::Slider::new(&mut t.surface, -3.0..=45.0)
                    .text("Surface")
                    .suffix(" m")
                    .step_by(0.05)
                    .clamping(egui::SliderClamping::Never),
            );
            ui.add(
                egui::Slider::new(&mut t.width, low..=high)
                    .text("Width")
                    .suffix(" m")
                    .step_by(0.5),
            );
            ui.add(
                egui::Slider::new(&mut t.depth, 0.0..=MAX_DEPTH)
                    .text("Depth")
                    .suffix(" m")
                    .step_by(0.05),
            );
            note(
                ui,
                "A waterfall: two points close together, their surfaces a level apart.",
            );
        }
        Some(r) => {
            let point = session
                .blocks
                .river
                .curve
                .point
                .filter(|&i| i < r.points.len());
            match point {
                Some(i) => {
                    section(ui, &format!("Point {}", i + 1));
                    let at = |list: &[f32], fallback: f32| {
                        list.get(i).or(list.last()).copied().unwrap_or(fallback)
                    };
                    let n = r.points.len();
                    type Field = (&'static str, f32, std::ops::RangeInclusive<f32>, f64, usize);
                    let fields: [Field; 3] = [
                        ("Surface", at(&r.surface, 0.0), -3.0..=45.0, 0.05, 0),
                        ("Width", at(&r.width, 4.0), low..=high, 0.5, 1),
                        ("Depth", at(&r.depth, 1.0), 0.0..=MAX_DEPTH, 0.05, 2),
                    ];
                    for (name, current, range, step, which) in fields {
                        if let Some(v) = curve::value(ui, name, current, range, step, " m") {
                            let label = format!("River {}", name.to_lowercase());
                            let result = curve::edit::<River>(session, &r.id, &label, |c, _| {
                                let list = match which {
                                    0 => &mut c.surface,
                                    1 => &mut c.width,
                                    _ => &mut c.depth,
                                };
                                set_value(list, n, i, v);
                            });
                            curve::done::<River>(session, result, edits);
                        }
                    }
                }
                None => note(ui, "Click a point for its surface, width and depth."),
            }
            section(ui, "Course");
            ui.horizontal(|ui| {
                let slope = ui
                    .button("Slope")
                    .on_hover_text("Surfaces evenly from the first point to the last");
                if slope.clicked() {
                    let result = curve::edit::<River>(session, &r.id, "Slope a river", |c, _| {
                        c.surface = sloped(c);
                    });
                    curve::done::<River>(session, result, edits);
                }
                let text = match waterfalls(r) {
                    0 => "No waterfalls".to_string(),
                    1 => "1 waterfall".to_string(),
                    n => format!("{n} waterfalls"),
                };
                ui.label(egui::RichText::new(text).size(11.5).color(MUTED));
            });
            // Stretches that drop a metre or more without falling: too gentle for a
            // waterfall (more than 1 m within 2 m), a sheer step in the river otherwise.
            for s in r.steep_stretches() {
                ui.label(
                    egui::RichText::new(format!(
                        "Points {}–{}: drops {:.1} m over {:.1} m, no waterfall (closer than {:.1} m falls)",
                        s.from + 1,
                        s.to + 1,
                        s.drop,
                        s.run,
                        s.drop * canopy_content::map::curves::FALL_RUN
                            / canopy_content::map::curves::FALL_DROP
                    ))
                    .size(11.5)
                    .color(egui::Color32::from_rgb(232, 170, 92)),
                );
            }
        }
    }
    curve::panel_tail::<River>(ui, session, held.as_ref(), edits);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Slope lays the surfaces evenly by distance from the first point to the last.
    #[test]
    fn slope_runs_evenly_by_distance() {
        let r = River {
            id: "river-1".into(),
            points: vec![[0.0, 0.0], [10.0, 0.0], [40.0, 0.0]],
            sharp: Vec::new(),
            surface: vec![8.0, 2.0, 4.0],
            width: vec![6.0],
            depth: vec![1.5],
        };
        assert_eq!(sloped(&r), vec![8.0, 7.0, 4.0]);
    }

    /// A shorter list grows to the points before a point's value is set.
    #[test]
    fn a_point_value_fills_a_short_list() {
        let mut list = vec![6.0];
        set_value(&mut list, 3, 2, 9.0);
        assert_eq!(list, vec![6.0, 6.0, 9.0]);
    }
}
