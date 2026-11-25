//! MCP's `map_patch` (D169): the Patch tool's patches, made by the same functions as the
//! block editor's, each change one undo step.

use super::*;
use crate::world::patch::{self, Rings};
use canopy_content::map::Patch;
use canopy_content::map::patch::DENSITY;

impl Shell {
    pub(crate) fn map_patch(&mut self, args: super::args::MapPatchArgs) -> Result<Value, String> {
        let content = self.content()?;
        let root = self.map_root(&args.map)?;
        self.loaded_map(&root)?;
        let docs = self.map_docs(&root)?;
        let data = self.data.clone();
        let session = self.maps.get_mut(&root).expect("loaded");
        let map = session.map.as_ref().ok_or("The map does not load")?;
        let op = args.op.to_lowercase();
        if op == "list" {
            let recipes: Vec<Value> = content
                .patches
                .values()
                .map(|r| {
                    json!({
                        "id": r.id,
                        "name": r.name,
                        "bands": r.bands.iter().map(|b| json!({
                            "from": b.from,
                            "to": b.to,
                            "cover": b.cover,
                            "set": b.set,
                            "pieces": b.pieces.iter().map(|p| p.scenery.as_str()).collect::<Vec<_>>(),
                        })).collect::<Vec<_>>(),
                        "ground": r.ground.iter().map(|g| json!({
                            "set": g.set, "group": g.group, "from": g.from, "to": g.to,
                        })).collect::<Vec<_>>(),
                    })
                })
                .collect();
            let patches: Vec<Value> = map
                .authoring
                .patches
                .iter()
                .map(|p| {
                    let rings = patch::rings_of(p);
                    json!({
                        "id": p.id,
                        "recipe": p.recipe,
                        "density": p.density,
                        "seed": p.seed,
                        "area": patch::area(&rings).round(),
                        "bounds": patch::bounds(&rings),
                        "points": rings.iter().map(Vec::len).sum::<usize>(),
                        "pieces": map.authoring.objects.iter().filter(|o| o.patch.as_deref() == Some(p.id.as_str())).count(),
                        "details": map.authoring.details.iter().filter(|d| d.patch.as_deref() == Some(p.id.as_str())).count(),
                    })
                })
                .collect();
            return Ok(json!({ "recipes": recipes, "patches": patches }));
        }
        let recipe_id = |wanted: &str| -> Result<String, String> {
            content
                .patches
                .values()
                .find(|r| r.id == wanted || r.name.eq_ignore_ascii_case(wanted))
                .map(|r| r.id.clone())
                .ok_or_else(|| {
                    let known: Vec<&str> = content.patches.keys().map(String::as_str).collect();
                    format!("No patch recipe {wanted}: {}", known.join(", "))
                })
        };
        let density = |d: f64| -> Result<f64, String> {
            if DENSITY.contains(&d) {
                Ok(d)
            } else {
                Err(format!("density: {} to {}", DENSITY.start(), DENSITY.end()))
            }
        };
        let radius = args.radius.unwrap_or(12.0).clamp(0.5, patch::WIDEST);
        let given = |outline: &[Vec<[f64; 2]>]| -> Result<Rings, String> {
            if outline.is_empty() || outline.iter().any(|r| r.len() < 3) {
                return Err("outline: rings of at least 3 points".into());
            }
            Ok(outline
                .iter()
                .map(|r| r.iter().map(|p| [p[0] as f32, p[1] as f32]).collect())
                .collect())
        };
        let mut after = map.authoring.patches.clone();
        let (label, id) = match op.as_str() {
            "create" => {
                let recipe = match &args.recipe {
                    Some(r) => recipe_id(r)?,
                    None => content
                        .patches
                        .keys()
                        .next()
                        .cloned()
                        .ok_or("The content has no patch recipes")?,
                };
                let rings = match (&args.outline, &args.points) {
                    (Some(outline), _) => given(outline)?,
                    (None, Some(points)) if !points.is_empty() => {
                        patch::brushed(&Vec::new(), points, radius, false)
                    }
                    _ => return Err("create needs points (with radius) or an outline".into()),
                };
                if rings.is_empty() {
                    return Err("The outline is too small".into());
                }
                let id = patch::next_id(map);
                after.push(Patch {
                    id: id.clone(),
                    recipe,
                    seed: args.seed.unwrap_or(1),
                    density: density(args.density.unwrap_or(1.0))?,
                    outline: patch::outline_of(&rings),
                    painted: Vec::new(),
                });
                ("New patch", id)
            }
            "edit" | "delete" => {
                let id = args.id.clone().ok_or("id is needed (list names them)")?;
                let slot = after
                    .iter()
                    .position(|p| p.id == id)
                    .ok_or_else(|| format!("No patch {id} on this map"))?;
                if op == "delete" {
                    after.remove(slot);
                    ("Delete patch", id)
                } else {
                    let p = &mut after[slot];
                    if let Some(r) = &args.recipe {
                        p.recipe = recipe_id(r)?;
                    }
                    if let Some(d) = args.density {
                        p.density = density(d)?;
                    }
                    if let Some(seed) = args.seed {
                        p.seed = seed;
                    }
                    let mut rings = patch::rings_of(p);
                    if let Some(outline) = &args.outline {
                        rings = given(outline)?;
                    }
                    if let Some(points) = args.points.as_ref().filter(|p| !p.is_empty()) {
                        rings = patch::brushed(&rings, points, radius, args.cut.unwrap_or(false));
                    }
                    if let Some([dx, dz]) = args.shift {
                        rings = patch::moved(&rings, dx.round(), dz.round());
                    }
                    if rings.is_empty() {
                        after.remove(slot);
                        ("Delete patch", id)
                    } else {
                        p.outline = patch::outline_of(&rings);
                        ("Edit patch", id)
                    }
                }
            }
            other => return Err(format!("No op {other}: list, create, edit or delete")),
        };
        if after == map.authoring.patches {
            return Ok(json!({ "done": "nothing changed" }));
        }
        // The biome (its detail sets and soils): as the map's look read it, else read as
        // a scene would read it.
        let biome = match &session.blocks.tools.patch.biome {
            Some(biome) => canopy_render::environment::BiomeConfig::clone(biome),
            None => {
                let data = data.ok_or("No data folder")?;
                canopy_scene::Look::for_map(&data, &content, map, None, None)
                    .map_err(|e| e.to_string())?
                    .biome
            }
        };
        let remade: Vec<String> = after
            .iter()
            .filter(|p| p.id == id)
            .map(|p| p.id.clone())
            .collect();
        let (edit, report) = patch::step(
            session,
            &content,
            &docs,
            Some(&biome),
            after,
            &remade,
            label,
        )?;
        let mut result = self.run_map_edit(&root, edit, false)?;
        if let Value::Object(fields) = &mut result {
            fields.insert("id".into(), json!(id));
            if !remade.is_empty() {
                fields.insert("pieces".into(), json!(report.pieces));
                fields.insert("details".into(), json!(report.details));
                fields.insert("ms".into(), json!(report.ms.round()));
                if !report.notes.is_empty() {
                    fields.insert("without".into(), json!(report.notes));
                }
            }
        }
        Ok(result)
    }
}
