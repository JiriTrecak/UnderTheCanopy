//! What the map check finds wrong with a map's curves.

use super::*;
use crate::map::blocks::Blocks;
use crate::map::outline::{Outline, OutlineKind};
use crate::map::ramp::{LEAST, MOST};
use crate::map::{HEIGHT_MAX, MAP_HALO};

/// Why the curves of a map of `size` cells (its `outlines`) cannot be laid, one message
/// each.
pub fn check(curves: &Curves, outlines: &[Outline], size: u32) -> Vec<String> {
    let mut out = Vec::new();
    let halo = MAP_HALO as f32;
    let (low, high) = (-halo, size as f32 + halo);
    let on_map = |p: &[f32; 2]| p.iter().all(|v| v.is_finite() && (low..=high).contains(v));
    let outline = |id: &str| outlines.iter().find(|o| o.id == id);
    let mut seen = std::collections::BTreeSet::new();
    for lake in &curves.lakes {
        let name = format!("the lake of outline {}", lake.outline);
        match outline(&lake.outline) {
            None => out.push(format!("{name}: no such outline")),
            Some(o) if o.kind != OutlineKind::Water => {
                out.push(format!("{name}: the outline is not water"))
            }
            _ => {}
        }
        if !seen.insert(lake.outline.as_str()) {
            out.push(format!("{name}: the outline has another lake"));
        }
        if !lake.surface.is_finite() || !(-15.0..=HEIGHT_MAX as f32).contains(&lake.surface) {
            out.push(format!(
                "{name}: its surface is off the heights a map holds"
            ));
        }
        if !lake.depth.is_finite() || lake.depth <= 0.0 || lake.depth > MAX_DEPTH {
            out.push(format!("{name}: its depth is over 0 to {MAX_DEPTH} m"));
        }
    }
    for (i, r) in curves.ramps.iter().enumerate() {
        let name = format!("ramp {i} on outline {}", r.outline);
        match outline(&r.outline) {
            None => out.push(format!("{name}: no such outline")),
            Some(o) => {
                let stretches = o.points.len() as f32;
                if !r.along.is_finite() || r.along < 0.0 || r.along >= stretches.max(1.0) {
                    out.push(format!("{name}: it lies off its outline"));
                }
            }
        }
        if !(LEAST..=MOST).contains(&r.width) || !(LEAST..=MOST).contains(&r.length) {
            out.push(format!("{name}: width and length are {LEAST} to {MOST} m"));
        }
        if r.cut > r.length {
            out.push(format!("{name}: cut deeper than it is long"));
        }
    }
    let mut ids = std::collections::BTreeSet::new();
    for river in &curves.rivers {
        let name = format!("river {}", river.id);
        if river.id.is_empty() || !ids.insert(river.id.as_str()) {
            out.push(format!("{name}: its id is missing or taken"));
        }
        if river.points.len() < 2 {
            out.push(format!("{name} needs at least 2 points"));
        }
        for (i, p) in river.points.iter().enumerate() {
            if !on_map(p) {
                out.push(format!("{name}: point {i} lies off the map"));
            }
        }
        for (field, list) in [
            ("surface", &river.surface),
            ("width", &river.width),
            ("depth", &river.depth),
        ] {
            if list.is_empty() || list.len() > river.points.len() {
                out.push(format!(
                    "{name}: {field} needs one value per point (or fewer, the last repeating)"
                ));
            }
            if !list.iter().all(|v| v.is_finite()) {
                out.push(format!("{name}: {field} is not a number"));
            }
        }
        if river
            .surface
            .iter()
            .any(|&v| !(-15.0..=HEIGHT_MAX as f32).contains(&v))
        {
            out.push(format!("{name}: a surface is off the heights a map holds"));
        }
        if river
            .width
            .iter()
            .any(|&v| !(RIVER_WIDTH.0..=RIVER_WIDTH.1).contains(&v))
        {
            out.push(format!(
                "{name}: a width is over {} to {} m",
                RIVER_WIDTH.0, RIVER_WIDTH.1
            ));
        }
        if river.depth.iter().any(|&v| !(v > 0.0 && v <= MAX_DEPTH)) {
            out.push(format!("{name}: a depth is over 0 to {MAX_DEPTH} m"));
        }
        for &s in &river.sharp {
            if s >= river.points.len() {
                out.push(format!("{name}: sharp point {s} does not exist"));
            }
        }
    }
    for hill in &curves.hills {
        let name = format!("hill {}", hill.id);
        if hill.id.is_empty() || !ids.insert(hill.id.as_str()) {
            out.push(format!("{name}: its id is missing or taken"));
        }
        if hill.points.len() < 3 {
            out.push(format!("{name} needs at least 3 points"));
        }
        for (i, p) in hill.points.iter().enumerate() {
            if !on_map(p) {
                out.push(format!("{name}: point {i} lies off the map"));
            }
        }
        if !hill.height.is_finite() || hill.height.abs() > HILL_RANGE {
            out.push(format!("{name}: its height is over ±{HILL_RANGE} m"));
        }
        if !hill.falloff.is_finite() || hill.falloff < 1.0 {
            out.push(format!("{name}: its falloff is under 1 m"));
        }
        for &s in &hill.sharp {
            if s >= hill.points.len() {
                out.push(format!("{name}: sharp point {s} does not exist"));
            }
        }
    }
    out
}

/// What the map check finds wrong with the ramps on outlines as they stand on `blocks`.
pub fn ramp_problems(blocks: &Blocks) -> Vec<String> {
    let mut out = Vec::new();
    for (i, r) in blocks.curves.ramps.iter().enumerate() {
        let Some(o) = blocks.outlines.iter().find(|o| o.id == r.outline) else {
            continue;
        };
        let mut others = blocks.clone();
        others.curves.ramps.remove(i);
        let cells = others.ramp_ground().map_or_else(Vec::new, |g| g.cells);
        if let Err(why) = edge_fit(blocks, r, o, &cells) {
            out.push(format!("Ramp {i} on outline {}: {why}", r.outline));
        }
    }
    out
}
