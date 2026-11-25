//! A patch's steps: made again, created, changed, moved and deleted as one undo step of
//! scenery, details, paint and `patches.json`, the paint it owns handed back as it goes.
//! No egui.

use super::*;
use crate::document::Command;
use crate::map::Session;
use crate::map::view::Docs;
use crate::tabs::Edit;
use crate::world::scatter::Ground;
use canopy_content::Content;
use canopy_content::map::MAP_HALO;
use canopy_content::map::paint::PAINT_PER_CELL;
use canopy_content::map::{Detail, MAX_DETAILS, Patch, UtcMap};
use canopy_render::environment::{BiomeConfig, DetailSet};
use serde_json::{Value, json};

/// What a step did, for the panel and MCP.
#[derive(Debug, Clone, Default)]
pub struct Report {
    pub pieces: usize,
    pub details: usize,
    /// How long making took, milliseconds.
    pub ms: f32,
    pub notes: Vec<String>,
}

impl Report {
    pub fn said(&self) -> String {
        let mut out = format!(
            "{} pieces, {} ground details, {:.0} ms.",
            self.pieces, self.details, self.ms
        );
        for n in &self.notes {
            out.push_str(&format!(" Without: {n}."));
        }
        out
    }
}

/// A new patch's id on `map`: the next free `patch-<n>`.
pub fn next_id(map: &UtcMap) -> String {
    let n = map
        .authoring
        .patches
        .iter()
        .filter_map(|p| p.id.strip_prefix("patch-")?.parse::<u64>().ok())
        .max()
        .map_or(1, |n| n + 1);
    format!("patch-{n}")
}

/// The step that makes the map's patches `after`: the patches in `remade` made again
/// (or for the first time), the ones gone from it taken away with everything they made,
/// their soil included. `biome` is the map's biome (its detail sets and soils).
pub fn step(
    session: &Session,
    content: &Content,
    docs: &Docs,
    biome: Option<&BiomeConfig>,
    mut after: Vec<Patch>,
    remade: &[String],
    label: &str,
) -> Result<(Edit, Report), String> {
    let map = session.map.as_ref().ok_or("The map does not load")?;
    let sets: &[DetailSet] = biome.map_or(&[], |b| &b.details);
    let soils: Vec<&str> = biome.map_or_else(Vec::new, |b| {
        b.terrain
            .ordered()
            .iter()
            .map(|l| l.albedo.as_str())
            .collect()
    });
    let gone: Vec<&str> = map
        .authoring
        .patches
        .iter()
        .filter(|p| !after.iter().any(|a| a.id == p.id))
        .map(|p| p.id.as_str())
        .collect();
    let touched = |patch: Option<&str>| {
        patch.is_some_and(|p| gone.contains(&p) || remade.iter().any(|r| r == p))
    };
    let ground = Ground::of_where(map, content, |o| !touched(o.patch.as_deref()))?;
    let mut objects: Vec<Value> = docs.scenery["objects"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|o| !touched(o["patch"].as_str()))
        .cloned()
        .collect();
    let mut details: Vec<Detail> = map
        .authoring
        .details
        .iter()
        .filter(|d| !touched(d.patch.as_deref()))
        .cloned()
        .collect();
    let mut report = Report::default();
    let started = std::time::Instant::now();
    // The soil's layer for a recipe on this biome (none: it paints none).
    let layer = |recipe: &str| -> Option<u8> {
        let texture = &content.patches.get(recipe)?.soil.as_ref()?.texture;
        soils
            .iter()
            .position(|t| t == texture)
            .filter(|&i| i > 0)
            .and_then(|i| u8::try_from(i).ok())
    };
    let terrain = &map.authoring.terrain;
    let painted = terrain
        .weights
        .as_ref()
        .and_then(|g| canopy_content::map::paint::Paint::decode(g, terrain.size).ok())
        .unwrap_or_else(|| canopy_content::map::paint::Paint::empty(terrain.size, 0));
    let side = painted.side;
    let mut paint = Soils {
        side,
        layers: painted.layers,
        owned: map
            .authoring
            .patches
            .iter()
            .map(|p| (p.id.clone(), (layer(&p.recipe), unruns(&p.painted, side))))
            .collect(),
    };
    let unpainted = paint.layers.clone();
    for p in map.authoring.patches.iter().rev() {
        if touched(Some(&p.id)) {
            paint.take(&p.id);
        }
    }
    for patch in after.iter_mut().filter(|p| remade.contains(&p.id)) {
        let recipe = content
            .patches
            .get(&patch.recipe)
            .ok_or_else(|| format!("No patch recipe {}", patch.recipe))?;
        let made = make(&ground, content, sets, recipe, patch);
        match (layer(&patch.recipe), &recipe.soil) {
            (Some(value), _) => paint.lay(&patch.id, value, &made.soil),
            (None, Some(soil)) => report
                .notes
                .push(format!("the biome has no soil {}", soil.texture)),
            (None, None) => {}
        }
        report.pieces += made.pieces.len();
        report.details += made.details.len();
        for n in made.notes {
            if !report.notes.contains(&n) {
                report.notes.push(n);
            }
        }
        for (n, piece) in made.pieces.iter().enumerate() {
            let mut object = json!({
                "id": format!("{}.{}", patch.id, n + 1),
                "asset": piece.scenery,
                "x": centimetres(piece.x),
                "z": centimetres(piece.z),
                "yaw": centimetres(piece.yaw),
            });
            if piece.scale != 1.0 {
                object["scale"] = json!(centimetres(piece.scale));
            }
            object["patch"] = json!(patch.id);
            objects.push(object);
        }
        details.extend(made.details);
    }
    report.ms = started.elapsed().as_secs_f32() * 1000.0;
    // Every patch's paint as it now is (one taken away hands its cells' old values to a
    // patch that painted over it).
    for patch in &mut after {
        patch.painted = paint
            .owned
            .get(&patch.id)
            .map_or_else(Vec::new, |(_, cells)| runs(cells, side));
    }
    if details.len() > MAX_DETAILS {
        return Err(format!("A map holds at most {MAX_DETAILS} details"));
    }
    let mut commands = vec![Command::Set {
        document: session.path(canopy_content::map::package::SCENERY_FILE),
        pointer: "/objects".into(),
        value: Value::Array(objects),
        at: None,
    }];
    let details_file = session.path(canopy_content::map::package::DETAILS_FILE);
    let details_value = serde_json::to_value(&details).map_err(|e| e.to_string())?;
    if details != map.authoring.details {
        commands.push(if docs.details {
            Command::Set {
                document: details_file,
                pointer: "/details".into(),
                value: details_value,
                at: None,
            }
        } else {
            Command::Create {
                document: details_file,
                value: json!({ "details": details_value }),
            }
        });
    }
    if paint.layers != unpainted {
        let grid = canopy_content::map::paint::Paint {
            side,
            layers: paint.layers,
        }
        .encode();
        commands.push(Command::Grid {
            document: session.path("terrain/paint.grid"),
            element: crate::document::Sample::U8,
            width: side as u32,
            height: (grid.0.len() / side) as u32,
            bytes: grid.0,
        });
    }
    let patches_file = session.path(canopy_content::map::package::PATCHES_FILE);
    commands.push(match (docs.patches, after.is_empty()) {
        (true, true) => Command::Delete {
            document: patches_file,
        },
        (true, false) => Command::Set {
            document: patches_file,
            pointer: "/patches".into(),
            value: serde_json::to_value(&after).map_err(|e| e.to_string())?,
            at: None,
        },
        (false, _) => Command::Create {
            document: patches_file,
            value: json!({ "patches": after }),
        },
    });
    if !docs.patches && after.is_empty() {
        commands.pop();
    }
    Ok((crate::map::view::step(session, label, commands), report))
}

/// The painted ground as patches paint it (D188): each patch's soil samples with the
/// weight its layer held there before.
pub(super) struct Soils {
    pub(super) side: usize,
    /// The painted layers' weights (slice `k`: biome layer `k + 1`).
    pub(super) layers: Vec<Vec<u8>>,
    /// By patch: its soil's layer and its samples (index → the weight before).
    pub(super) owned:
        std::collections::BTreeMap<String, (Option<u8>, std::collections::BTreeMap<usize, u8>)>,
}

impl Soils {
    /// Takes patch `id`'s soil away: each sample back to what its layer held, unless
    /// another patch painted the same soil over it since (that patch then holds this one's
    /// old weight).
    pub(super) fn take(&mut self, id: &str) {
        let Some((Some(layer), samples)) = self.owned.remove(id) else {
            return;
        };
        for (sample, before) in samples {
            let later = self
                .owned
                .values_mut()
                .find(|(other, theirs)| *other == Some(layer) && theirs.contains_key(&sample));
            match later {
                Some((_, theirs)) => {
                    theirs.insert(sample, before);
                }
                None => {
                    if let Some(slice) = self.layers.get_mut(usize::from(layer) - 1) {
                        slice[sample] = before;
                    }
                }
            }
        }
    }

    /// Paints `samples` (paint samples from the world's origin, and weights) with `layer`
    /// for patch `id`, keeping what they held.
    pub(super) fn lay(&mut self, id: &str, layer: u8, samples: &[([i32; 2], u8)]) {
        let halo = (MAP_HALO * PAINT_PER_CELL) as i32;
        let side = self.side;
        while self.layers.len() < usize::from(layer) {
            self.layers.push(vec![0; side * side]);
        }
        let slice = &mut self.layers[usize::from(layer) - 1];
        let mut owned = std::collections::BTreeMap::new();
        for &([i, j], weight) in samples {
            let (gi, gj) = (i + halo, j + halo);
            if gi < 0 || gj < 0 || gi as usize >= side || gj as usize >= side {
                continue;
            }
            let k = gj as usize * side + gi as usize;
            owned.insert(k, slice[k]);
            slice[k] = slice[k].max(weight);
        }
        self.owned.insert(id.to_string(), (Some(layer), owned));
    }
}

/// Samples as runs of `[j, i, length, before]` (paint samples from the world's origin).
pub(super) fn runs(samples: &std::collections::BTreeMap<usize, u8>, side: usize) -> Vec<[i32; 4]> {
    let halo = (MAP_HALO * PAINT_PER_CELL) as i32;
    let mut out: Vec<[i32; 4]> = Vec::new();
    let mut last: Option<(usize, u8)> = None;
    for (&k, &before) in samples {
        match (out.last_mut(), last) {
            (Some(run), Some((at, value))) if k == at + 1 && before == value && k % side != 0 => {
                run[2] += 1;
            }
            _ => out.push([
                (k / side) as i32 - halo,
                (k % side) as i32 - halo,
                1,
                i32::from(before),
            ]),
        }
        last = Some((k, before));
    }
    out
}

/// [`runs`] back to samples.
pub(super) fn unruns(runs: &[[i32; 4]], side: usize) -> std::collections::BTreeMap<usize, u8> {
    let halo = (MAP_HALO * PAINT_PER_CELL) as i32;
    let mut out = std::collections::BTreeMap::new();
    for &[j, i, length, before] in runs {
        for k in 0..length.max(0) {
            let (gi, gj) = (i + k + halo, j + halo);
            if gi >= 0 && gj >= 0 && (gi as usize) < side && (gj as usize) < side {
                out.insert(gj as usize * side + gi as usize, before.clamp(0, 255) as u8);
            }
        }
    }
    out
}

/// The command that takes object `i` (`object`, of `document`'s objects) out of its
/// patch when a hand moves or turns it; none when it is in none.
pub fn detach(document: &str, i: usize, object: &Value) -> Option<Command> {
    object.get("patch")?;
    Some(Command::Remove {
        document: document.to_string(),
        pointer: format!("/objects/{i}/patch"),
    })
}
