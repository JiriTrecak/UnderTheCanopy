//! Layout's Hill tool (D191): hills drawn as closed curves (`curve`), each raising (or,
//! below zero, sinking) the sculpted ground inside it by its height, eased in over its
//! falloff from the curve. The panel sets a new or held hill's height and falloff.

use super::curve;
use crate::map::Session;
use crate::tabs::Edit;
use canopy_content::map::curves::{HILL_RANGE, Hill};

/// The Hill tool's state: its curve, and what a new hill takes.
#[derive(Debug, Clone)]
pub struct Tool {
    pub curve: curve::Tool,
    /// A new hill's height and falloff, metres.
    pub height: f32,
    pub falloff: f32,
}

impl Default for Tool {
    fn default() -> Self {
        Self {
            curve: curve::Tool::default(),
            height: 2.0,
            falloff: 8.0,
        }
    }
}

/// The farthest a hill's falloff reaches on the slider, metres (typed, any from 1).
const FALLOFF: f32 = 40.0;

/// The panel: a new or held hill's height and falloff.
pub fn panel(ui: &mut egui::Ui, session: &mut Session, edits: &mut Vec<Edit>) {
    use super::strip::{heading, note, section};
    heading(ui, "Layout", "Hills");
    let held = curve::panel_head::<Hill>(ui, session);
    match &held {
        None => {
            section(ui, "A new hill");
            let t = &mut session.blocks.tools.hill;
            ui.add(
                egui::Slider::new(&mut t.height, -HILL_RANGE..=HILL_RANGE)
                    .text("Height")
                    .suffix(" m")
                    .step_by(0.1),
            );
            ui.add(
                egui::Slider::new(&mut t.falloff, 1.0..=FALLOFF)
                    .text("Falloff")
                    .suffix(" m")
                    .step_by(0.5),
            );
            note(ui, "Below zero, a hollow.");
        }
        Some(h) => {
            section(ui, "Hill");
            let round = |v: f32| (v * 100.0).round() / 100.0;
            if let Some(v) =
                curve::value(ui, "Height", h.height, -HILL_RANGE..=HILL_RANGE, 0.1, " m")
            {
                let v = round(v.clamp(-HILL_RANGE, HILL_RANGE));
                let result = curve::edit::<Hill>(session, &h.id, "Hill height", |c, _| {
                    c.height = v;
                });
                curve::done::<Hill>(session, result, edits);
            }
            if let Some(v) = curve::value(ui, "Falloff", h.falloff, 1.0..=FALLOFF, 0.5, " m") {
                let v = round(v.max(1.0));
                let result = curve::edit::<Hill>(session, &h.id, "Hill falloff", |c, _| {
                    c.falloff = v;
                });
                curve::done::<Hill>(session, result, edits);
            }
        }
    }
    curve::panel_tail::<Hill>(ui, session, held.as_ref(), edits);
}
