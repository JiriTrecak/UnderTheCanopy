//! `canopy previews [kind…] [--missing]`: the map panel's pictures (D176), rendered on a
//! zinc stage so new content gets one without hand work.
//!
//! On a scratch copy of the base package the editor's own tools build two stage maps in
//! a stage biome (the map's biome with its ground tinted to the zinc of review benches,
//! #27272a, by measuring it; no canopy shade, vignette, shafts or motes; a higher sun):
//! one holding a slot for every piece of scenery, patch recipe, scatter set, soil, grass
//! kind, wall face, block kind and base, the other a pool for the water profiles. Each is
//! loaded as the game loads a map and every slot rendered from the game's pitch with a
//! narrow lens framing what the slot holds, written as a small JPEG to the base package's
//! `previews/<kind>/<id>.jpg`, where the editor's galleries read them (keys:
//! `canopy_editor::previews`). The same content renders the same pictures.
//!
//! Kinds: scenery, patch, scatter, soil, grass, wall, kind, water, base (all when none is
//! given); `--missing` renders only what has no picture yet.

use crate::{
    live::LiveScene,
    paths::Paths,
    sim,
    world::{self, MatchSpec},
};
use anyhow::{Context, Result, anyhow, bail};
use canopy_content::Content;
use canopy_content::assets::SceneryType;
use canopy_content::map::blocks::BlockKind;
use canopy_editor::previews as keys;
use canopy_render::camera::{CameraView, GAME_PITCH_DEGREES, Ground};
use canopy_render::{
    DeviceOptions, Gpu, Renderer,
    capture::{CAPTURE_FORMAT, Capture},
};
use glam::{Vec3, Vec4Swizzles};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Every kind of preview, in the order they are made.
pub const KINDS: [&str; 9] = [
    "scenery", "patch", "scatter", "soil", "grass", "wall", "kind", "water", "base",
];

/// Pixels a side rendered, and written (downsampled, for clean edges).
const RENDERED: u32 = 384;
const WRITTEN: u32 = 192;
/// The JPEG quality of the written pictures.
const QUALITY: u8 = 86;
/// The lens: narrow, so pictures read flat and small pieces stay past the near plane.
const FOV_DEGREES: f32 = 24.0;
/// The share of the picture what a slot holds fills.
const FILL: f32 = 0.84;
/// The stage's ground as it should look (the review benches' ground, AGENTS.md).
const ZINC: [f32; 3] = [39.0, 39.0, 42.0];
/// The stage maps' ids and their folder in the scratch package.
const STAGE: &str = "preview-stage";
const POOL: &str = "preview-pool";
const FOLDER: &str = "previews";
/// The stage biome and atmosphere written into the scratch package.
const BIOME: &str = "preview-stage";
const ATMOSPHERE: &str = "atmosphere.preview-stage";
/// Cells kept clear round the stage's edge.
const MARGIN: f32 = 48.0;
/// A patch's radius and a scatter dab's on the stage, metres.
const PATCH_RADIUS: f32 = 14.0;
const DAB_RADIUS: f32 = 7.0;
/// The widest dab, for sets of big pieces.
const DAB_WIDEST: f32 = 24.0;

/// What a slot holds.
#[derive(Debug, Clone)]
enum What {
    /// A piece of scenery; on water when it is a water piece.
    Scenery {
        id: String,
        water: bool,
    },
    Patch(String),
    Scatter {
        id: String,
        water: bool,
    },
    /// A ground layer: the value painted and its texture.
    Soil(u8),
    Grass(u8),
    /// A wall face painted on a plateau's top.
    Wall(u8),
    Kind(BlockKind),
    /// A base: `main` or `expansion`.
    Base(&'static str),
}

#[derive(Debug, Clone)]
struct Slot {
    key: String,
    what: What,
    /// Its middle (world cells, on the 4-cell lattice plus 2, so 3-block squares centre).
    at: [f32; 2],
    side: f32,
}

pub fn run(paths: &Paths, kinds: &[String], missing: bool) -> Result<()> {
    for kind in kinds {
        if !KINDS.contains(&kind.as_str()) {
            bail!("no kind of preview {kind} (kinds: {})", KINDS.join(", "));
        }
    }
    let wanted = |k: &str| kinds.is_empty() || kinds.iter().any(|w| w == k);
    paths
        .repository()
        .context("previews are made in a repository checkout")?;
    let base = paths.data.join(canopy_content::BASE_DIR);
    let out = base.join(keys::DIR);
    let scratch = paths
        .scratch()
        .context("no scratch folder")?
        .join("previews-base");
    let started = std::time::Instant::now();
    crate::screens::capture::scratch_package(&base, &scratch)?;
    let biome_id = canopy_content::map::DEFAULT_BIOME;
    stage_looks(&base, &scratch, biome_id, "#ffffff")?;
    let content = load_content(&scratch)?;
    let pack_path =
        canopy_assets::find_pack(&paths.data).context("no cooked asset pack (run `just cook`)")?;
    let pack = canopy_assets::Pack::open(&pack_path)?;
    let look = canopy_scene::Look::load(&paths.data, biome_id)?;
    let layers = keys::Layers::of(&look.biome);
    let sizes = scenery_sizes(&content, &pack);

    // What the stage holds, each in its slot.
    let exists = |key: &str| out.join(format!("{key}.jpg")).is_file();
    let mut whats: Vec<(String, What)> = Vec::new();
    if wanted("scenery") {
        for s in canopy_content::assets::scenery(&content.manifest)
            .filter(|s| s.editor_hidden != Some(true) && s.deck.is_none())
        {
            whats.push((
                keys::scenery(s.id.as_str()),
                What::Scenery {
                    id: s.id.to_string(),
                    water: s.kind == SceneryType::Water,
                },
            ));
        }
    }
    if wanted("patch") {
        for id in content.patches.keys() {
            whats.push((keys::patch(id), What::Patch(id.clone())));
        }
    }
    if wanted("scatter") {
        for info in canopy_editor_scatter_infos(&content) {
            whats.push((
                keys::scatter(&info.0),
                What::Scatter {
                    id: info.0,
                    water: info.1,
                },
            ));
        }
    }
    if wanted("soil") {
        // The base soil is the stage's zinc: its picture stays its texture.
        for (v, _, texture) in layers.grounds.iter().filter(|g| g.0 != 0) {
            whats.push((keys::soil(texture), What::Soil(*v)));
        }
    }
    if wanted("grass") {
        for (v, name) in &layers.grasses {
            whats.push((keys::grass(name), What::Grass(*v)));
        }
    }
    if wanted("wall") {
        for (v, name) in &layers.walls {
            whats.push((keys::wall(name), What::Wall(*v)));
        }
    }
    if wanted("kind") {
        // Forest floor and rock look as the ground beside them in the dressed world (they
        // close cells), and ice only in a frozen biome: their pictures stay the biome's
        // textures and the block view's colours.
        for kind in [BlockKind::Void, BlockKind::Shallow, BlockKind::Deep] {
            whats.push((keys::kind(kind.name()), What::Kind(kind)));
        }
    }
    if wanted("base") {
        whats.push((keys::base("main"), What::Base("main")));
        whats.push((keys::base("expansion"), What::Base("expansion")));
    }
    if missing {
        whats.retain(|(key, _)| !exists(key));
    }
    let waters: Vec<(String, Option<String>)> = if wanted("water") {
        let mut list = vec![(keys::water(&format!("biome.{biome_id}")), None)];
        list.extend(
            content
                .landscape
                .iter()
                .filter(|a| a.water.is_some())
                .map(|a| (keys::water(a.id.as_str()), Some(a.id.to_string()))),
        );
        if missing {
            list.retain(|(key, _)| !exists(key));
        }
        list
    } else {
        Vec::new()
    };
    let (slots, size) = lay_out(whats, &sizes);
    println!(
        "previews: {} on the stage ({size} cells), {} waters",
        slots.len(),
        waters.len()
    );

    // The stages, made with the editor's tools on the scratch package.
    let mut tools = canopy_editor::previews::Tools::open(canopy_editor::Setup {
        data: paths.data.clone(),
        base: scratch.clone(),
        fonts: Vec::new(),
        user: None,
    })
    .map_err(|e| anyhow!(e))?;
    tools.settle().map_err(|e| anyhow!(e))?;
    let stage_dir = scratch.join(format!("maps/{FOLDER}/{STAGE}.utcm"));
    let pool_dir = scratch.join(format!("maps/{FOLDER}/{POOL}.utcm"));
    if !slots.is_empty() {
        build_stage(&mut tools, &slots, size)?;
    }
    build_pool(&mut tools)?;
    tools
        .run("save", json!({"force": true}))
        .map_err(|e| anyhow!(e))?;
    if !slots.is_empty() {
        finish_stage(&stage_dir, &slots)?;
    }
    finish_pool(&pool_dir)?;

    // The ground's tint, measured on the pool's stage until it shows as zinc.
    let gpu = Gpu::headless(DeviceOptions::default())?.context("no GPU adapter")?;
    let mut tint = [1.0f32; 3];
    let mut content = content;
    let mut last = [0.0f32; 3];
    for _ in 0..8 {
        let mut stage = Stage::open(&gpu, paths, content.clone(), &pool_dir, None)?;
        let probe = stage.area([20.0, 20.0], 6.0, 0.0);
        let image = stage.picture(&gpu, &probe)?;
        let seen = median(&image);
        let off = (0..3)
            .map(|c| (seen[c] - ZINC[c]).abs())
            .fold(0.0, f32::max);
        println!(
            "previews: the stage's ground shows {:.0},{:.0},{:.0}",
            seen[0], seen[1], seen[2]
        );
        // Close enough, or as close as the tint brings it (the grade's toning stays).
        if off < 3.0 || seen == last {
            break;
        }
        last = seen;
        for c in 0..3 {
            // The grade bends the light: overshoot the ratio a little to converge.
            tint[c] = (tint[c] * (ZINC[c] / seen[c].max(1.0)).powf(1.6)).clamp(0.01, 1.0);
        }
        let hex = format!(
            "#{:02x}{:02x}{:02x}",
            (tint[0] * 255.0).round() as u8,
            (tint[1] * 255.0).round() as u8,
            (tint[2] * 255.0).round() as u8
        );
        stage_looks(&base, &scratch, biome_id, &hex)?;
        content = load_content(&scratch)?;
    }

    // The pictures.
    let mut written = 0usize;
    let mut bytes = 0u64;
    let mut write = |key: &str, image: &[u8]| -> Result<()> {
        let n = save(&out, key, image)?;
        written += 1;
        bytes += n;
        Ok(())
    };
    if !slots.is_empty() {
        let mut stage = Stage::open(&gpu, paths, content.clone(), &stage_dir, None)?;
        for slot in &slots {
            let view = stage.frame(slot);
            let image = stage.picture(&gpu, &view)?;
            write(&slot.key, &image)?;
        }
    }
    for (key, water) in &waters {
        let mut stage = Stage::open(&gpu, paths, content.clone(), &pool_dir, water.as_deref())?;
        let view = stage.area([64.0, 64.0], 11.0, 0.5);
        let image = stage.picture(&gpu, &view)?;
        write(key, &image)?;
    }
    println!(
        "previews: {written} written to {} ({:.1} MB) in {:.0} s",
        out.display(),
        bytes as f64 / 1e6,
        started.elapsed().as_secs_f32()
    );
    // The folder changes, so an open editor reads the pictures again.
    std::fs::create_dir_all(&out)?;
    let stamp = out.join(".made");
    std::fs::write(&stamp, b"")?;
    std::fs::remove_file(&stamp)?;
    let _ = std::fs::remove_dir_all(&scratch);
    Ok(())
}

/// The scatter sets: id and whether they lay on water.
fn canopy_editor_scatter_infos(content: &Content) -> Vec<(String, bool)> {
    content
        .scatter
        .values()
        .map(|set| {
            let water = set
                .pieces
                .first()
                .and_then(|p| content.scenery.iter().find(|s| s.id.as_str() == p.scenery))
                .is_some_and(|s| s.kind == SceneryType::Water);
            (set.id.clone(), water)
        })
        .collect()
}

/// The scratch package's content.
fn load_content(scratch: &Path) -> Result<Arc<Content>> {
    let package = canopy_content::package::Package::open(scratch)?;
    Content::from_packages(&[package], canopy_content::assets::Files::Check)
        .map(Arc::new)
        .map_err(|e| anyhow!("the scratch package: {e}"))
}

/// Writes the stage biome (the map biome with its soil tinted `tint`, no motes) and the
/// stage atmosphere (the biome's own with no canopy shade, vignette or shafts, a higher
/// sun) into the scratch package.
fn stage_looks(base: &Path, scratch: &Path, biome: &str, tint: &str) -> Result<()> {
    let file = base.join(format!("landscape/biomes/{biome}.json"));
    let own: Value = serde_json::from_str(&std::fs::read_to_string(&file)?)
        .with_context(|| file.display().to_string())?;
    let atmosphere = own["atmosphere"]
        .as_str()
        .context("the map biome names no atmosphere")?
        .to_string();
    let biome_doc = json!({
        "base": biome,
        "name": "Preview stage",
        "atmosphere": ATMOSPHERE,
        "terrain": {"soil": {"tint": tint}},
        "motes": {"dust": 0, "leaves": 0},
    });
    let atmosphere_doc = json!({
        "id": ATMOSPHERE,
        "name": "Preview stage",
        "base": atmosphere,
        "light": {"sunHeight": 50},
        "canopy": {"strength": 0, "skyShade": 0},
        "grade": {"vignette": 0},
        "shafts": {"enabled": false},
    });
    let write = |path: PathBuf, value: &Value| -> Result<()> {
        std::fs::create_dir_all(path.parent().expect("a folder"))?;
        std::fs::write(&path, serde_json::to_string_pretty(value)? + "\n")?;
        Ok(())
    };
    write(
        scratch.join(format!("landscape/biomes/{BIOME}.json")),
        &biome_doc,
    )?;
    write(
        scratch.join("landscape/atmospheres/preview-stage.json"),
        &atmosphere_doc,
    )
}

/// Each placeable scenery's model box at scale 1 (min, max), from the pack.
fn scenery_sizes(content: &Content, pack: &canopy_assets::Pack) -> Vec<(String, [Vec3; 2])> {
    let Ok(table) = pack.scenery() else {
        return Vec::new();
    };
    canopy_content::assets::scenery(&content.manifest)
        .filter_map(|s| {
            let prototype = table.prototypes.iter().find(|p| p.id == s.id.as_str())?;
            let model = pack.model(&prototype.model).ok()?;
            let b = model.meta.rest_bounds;
            Some((
                s.id.to_string(),
                [Vec3::from_array(b.min), Vec3::from_array(b.max)],
            ))
        })
        .collect()
}

fn size_of<'a>(sizes: &'a [(String, [Vec3; 2])], id: &str) -> Option<&'a [Vec3; 2]> {
    sizes.iter().find(|(s, _)| s == id).map(|(_, b)| b)
}

/// The slots in rows across the stage, the widest first, each square far enough from its
/// neighbours that their bodies and shadows stay out of its picture; and the stage's size.
fn lay_out(whats: Vec<(String, What)>, sizes: &[(String, [Vec3; 2])]) -> (Vec<Slot>, u32) {
    let side = |what: &What| -> f32 {
        let s = match what {
            What::Scenery { water: true, .. } => 16.0,
            What::Scenery { id, .. } => size_of(sizes, id).map_or(8.0, |[lo, hi]| {
                let w = (hi.x - lo.x).max(hi.z - lo.z);
                let h = hi.y - lo.y;
                (2.0 * w + 4.0).max(1.1 * h + 4.0).max(8.0)
            }),
            What::Patch(_) => 2.0 * PATCH_RADIUS + 16.0,
            What::Scatter { .. } => 2.0 * DAB_WIDEST + 16.0,
            What::Soil(_) | What::Grass(_) => 32.0,
            What::Wall(_) | What::Kind(_) => 32.0,
            What::Base(_) => 52.0,
        };
        (s / 4.0).ceil() * 4.0
    };
    let mut items: Vec<(String, What, f32)> = whats
        .into_iter()
        .map(|(k, w)| {
            let s = side(&w);
            (k, w, s)
        })
        .collect();
    items.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    // A square stage holding them all.
    let area: f32 = items.iter().map(|i| i.2 * i.2).sum();
    let widest = items.iter().map(|i| i.2).fold(0.0, f32::max);
    let mut width = (area.sqrt() * 1.15).max(widest).max(64.0);
    loop {
        let (slots, depth) = shelves(&items, width);
        if depth <= width * 1.05 || width > 1900.0 {
            let needed = width.max(depth) + 2.0 * MARGIN;
            let size = ((needed / 32.0).ceil() as u32 * 32).clamp(128, 2048);
            return (slots, size);
        }
        width *= 1.1;
    }
}

/// `items` in rows `width` wide from the stage's margin: the slots and the rows' depth.
fn shelves(items: &[(String, What, f32)], width: f32) -> (Vec<Slot>, f32) {
    let mut slots = Vec::new();
    let (mut x, mut z, mut row) = (0.0f32, 0.0f32, 0.0f32);
    for (key, what, side) in items {
        if x + side > width && x > 0.0 {
            z += row;
            x = 0.0;
            row = 0.0;
        }
        let lattice = |v: f32| ((v - 2.0) / 4.0).round() * 4.0 + 2.0;
        slots.push(Slot {
            key: key.clone(),
            what: what.clone(),
            at: [
                lattice(MARGIN + x + side / 2.0),
                lattice(MARGIN + z + side / 2.0),
            ],
            side: *side,
        });
        x += side;
        row = row.max(*side);
    }
    (slots, z + row)
}

/// A ring of `n` points round (`x`, `z`), for outlines.
fn ring(x: f32, z: f32, r: f32, n: usize) -> Vec<[f32; 2]> {
    (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            [x + r * a.cos(), z + r * a.sin()]
        })
        .collect()
}

/// The stage, made with the editor's tools: water under water pieces and sets, plateaus,
/// kinds, patches, dabs and bases. Soils, grass, wall faces and single pieces are written
/// afterwards ([`finish_stage`]).
fn build_stage(
    tools: &mut canopy_editor::previews::Tools,
    slots: &[Slot],
    size: u32,
) -> Result<()> {
    let mut run = |name: &str, args: Value| -> Result<Value> {
        tools
            .run(name, args.clone())
            .map_err(|e| anyhow!("{name} {args}: {e}"))
    };
    run(
        "create_map",
        json!({"id": STAGE, "name": "Preview stage", "size": size, "biome": BIOME, "folder": FOLDER}),
    )?;
    // A new map's starts go: the stage's main base is its player's own.
    let middle = f64::from(size) / 2.0;
    run(
        "map_remove",
        json!({"map": STAGE, "x": middle, "z": middle, "radius": f64::from(size), "what": ["starts"]}),
    )?;
    for slot in slots {
        let [x, z] = slot.at;
        match &slot.what {
            What::Scenery { water: true, .. } | What::Scatter { water: true, .. } => {
                run(
                    "map_blocks",
                    json!({"map": STAGE, "op": "fill", "points": ring(x, z, slot.side * 0.36, 24), "kind": "deep"}),
                )?;
            }
            // Two levels, so the face shows tall from the game's pitch.
            What::Wall(_) => {
                for _ in 0..2 {
                    run(
                        "map_blocks",
                        json!({"map": STAGE, "op": "raise", "from": [x - 6.0, z - 6.0], "to": [x + 5.9, z + 5.9]}),
                    )?;
                }
            }
            What::Kind(kind) => {
                let name = match kind {
                    BlockKind::Wall => "wall",
                    BlockKind::Rock => "rock",
                    BlockKind::Void => "void",
                    BlockKind::Shallow => "shallow",
                    BlockKind::Deep => "deep",
                    BlockKind::Ice => "ice",
                    _ => "ground",
                };
                run(
                    "map_blocks",
                    json!({"map": STAGE, "op": "paint", "from": [x - 6.0, z - 6.0], "to": [x + 5.9, z + 5.9], "kind": name}),
                )?;
            }
            _ => {}
        }
    }
    for slot in slots {
        let [x, z] = slot.at;
        match &slot.what {
            What::Patch(id) => {
                run(
                    "map_patch",
                    json!({"map": STAGE, "op": "create", "recipe": id, "points": [[x, z]], "radius": PATCH_RADIUS}),
                )?;
            }
            What::Scatter { id, .. } => {
                // Sets of big pieces need a wider dab to fit one.
                for radius in [DAB_RADIUS, 2.0 * DAB_RADIUS, DAB_WIDEST] {
                    let said = run(
                        "map_scatter",
                        json!({"map": STAGE, "op": "scatter", "set": id, "points": [[x, z]], "radius": radius, "density": 0.55}),
                    )?;
                    if said["laid"].as_u64().unwrap_or(0) > 0 {
                        break;
                    }
                }
            }
            What::Base(kind) => {
                let mut args = json!({"map": STAGE, "kind": if *kind == "main" { "main-base" } else { "expansion" }, "x": x, "z": z - 4.0, "turn": "s"});
                if *kind == "main" {
                    args["player"] = json!(1);
                }
                run("map_place", args)?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// The pool's stage: a round pool of deep water in shallows in the middle of a small map.
fn build_pool(tools: &mut canopy_editor::previews::Tools) -> Result<()> {
    let mut run = |name: &str, args: Value| -> Result<Value> {
        tools
            .run(name, args.clone())
            .map_err(|e| anyhow!("{name} {args}: {e}"))
    };
    run(
        "create_map",
        json!({"id": POOL, "name": "Preview pool", "size": 128, "biome": BIOME, "folder": FOLDER}),
    )?;
    run(
        "map_blocks",
        json!({"map": POOL, "op": "fill", "points": ring(64.0, 64.0, 13.0, 32), "kind": "shallow"}),
    )?;
    run(
        "map_blocks",
        json!({"map": POOL, "op": "fill", "points": ring(64.0, 64.0, 9.0, 32), "kind": "deep"}),
    )?;
    Ok(())
}

/// A map package's map, changed by `change` and written back.
fn rewrite(dir: &Path, change: impl FnOnce(&mut canopy_content::map::UtcMap)) -> Result<()> {
    let mut map =
        canopy_content::map::package::load(dir).map_err(|e| anyhow!("{}: {e}", dir.display()))?;
    let package = canopy_content::package::Package::open(dir)?;
    change(&mut map);
    map.landscape = Some(
        serde_json::from_value(json!({"environment": {"hour": 12, "playing": false}}))
            .context("a landscape")?,
    );
    canopy_content::map::package::write(
        &map,
        package.manifest.id.as_str(),
        &package.manifest.version.to_string(),
        dir,
    )?;
    Ok(())
}

/// Sets the cells of `grid` (a map's `u8` grid, halo included) within `half` cells of
/// (`x`, `z`) to `value`.
fn paint(
    grid: &mut Option<canopy_content::map::grid::Grid>,
    span: u32,
    x: f32,
    z: f32,
    half: i32,
    value: u8,
) {
    let span = span as usize;
    let grid = grid.get_or_insert_with(|| canopy_content::map::grid::Grid(vec![0; span * span]));
    if grid.0.len() != span * span {
        grid.0 = vec![0; span * span];
    }
    let halo = canopy_content::map::MAP_HALO as i32;
    let (cx, cz) = (x.floor() as i32 + halo, z.floor() as i32 + halo);
    for gz in cz - half..cz + half {
        for gx in cx - half..cx + half {
            if gx >= 0 && gz >= 0 && (gx as usize) < span && (gz as usize) < span {
                grid.0[gz as usize * span + gx as usize] = value;
            }
        }
    }
}

/// The stage's soils, grass, wall faces and single pieces, written into its package.
fn finish_stage(dir: &Path, slots: &[Slot]) -> Result<()> {
    rewrite(dir, |map| {
        let span = map.authoring.terrain.span();
        for (n, slot) in slots.iter().enumerate() {
            let [x, z] = slot.at;
            let terrain = &mut map.authoring.terrain;
            match &slot.what {
                What::Soil(v) => paint(&mut terrain.ground, span, x, z, 12, *v),
                What::Grass(v) => paint(&mut terrain.grass_cover, span, x, z, 9, *v),
                What::Wall(v) => paint(&mut terrain.walls, span, x, z, 8, *v),
                What::Scenery { id, .. } => {
                    if let Ok(object) = serde_json::from_value(json!({
                        "id": format!("preview.{n}"),
                        "asset": id,
                        "x": x,
                        "z": z,
                        "yaw": 0.6,
                        "scale": 1.0,
                    })) {
                        map.authoring.objects.push(object);
                    }
                }
                _ => {}
            }
        }
    })
}

fn finish_pool(dir: &Path) -> Result<()> {
    rewrite(dir, |_| {})
}

/// A loaded stage and what renders it.
struct Stage {
    loaded: world::Loaded,
    /// The match the stage is loaded as (its presenter drew the live models).
    _game: world::Match,
    renderer: Renderer,
    live: LiveScene,
    capture: Capture,
}

impl Stage {
    fn open(
        gpu: &Gpu,
        paths: &Paths,
        content: Arc<Content>,
        dir: &Path,
        water: Option<&str>,
    ) -> Result<Self> {
        let map = dir.to_string_lossy().to_string();
        let (loaded, mut game) = world::load(
            paths,
            &MatchSpec {
                map: &map,
                hour: Some(12.0),
                players: Some(0),
                crowd: None,
                gallery: false,
                only: None,
                colors: None,
                races: None,
                biome: None,
                atmosphere: None,
                weather: None,
                water,
                human: None,
                content: Some(content),
                encounter: None,
                exploration: None,
                autoplay: false,
            },
        )?;
        let size = [RENDERED, RENDERED];
        let mut renderer = Renderer::new(gpu, CAPTURE_FORMAT, size, loaded.environment.clone());
        renderer.shadows = true;
        renderer.set_quality(gpu, canopy_render::Quality::default());
        renderer.load_world(gpu, &loaded.pack, &loaded.scene.world)?;
        let (newest, _) = sim::present(&game.world, &mut game.presenter, sim::Seat::Observer);
        let mut live = LiveScene::default();
        live.attach_effects(
            &mut renderer,
            gpu,
            &loaded.pack,
            game.presenter.effects.effect_table().clone(),
        );
        live.show(&mut renderer, gpu, &loaded.pack, None, &newest, 1.0);
        gpu.device.poll(wgpu::PollType::wait_indefinitely())?;
        let capture = Capture::new(&gpu.device, size[0], size[1]);
        Ok(Self {
            loaded,
            _game: game,
            renderer,
            live,
            capture,
        })
    }

    /// The surface at (`x`, `z`): the water's where there is water, else the ground's.
    fn ground(&self, x: f32, z: f32) -> f32 {
        let terrain = self.loaded.scene.terrain();
        let ground = terrain.height(x, z);
        terrain.water(x, z).map_or(ground, |w| w.max(ground))
    }

    /// A view framing the square `half` cells round `at`, from its lowest ground to
    /// `above` metres over its highest.
    fn area(&self, at: [f32; 2], half: f32, above: f32) -> CameraView {
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for i in 0..=6 {
            for j in 0..=6 {
                let x = at[0] - half + 2.0 * half * i as f32 / 6.0;
                let z = at[1] - half + 2.0 * half * j as f32 / 6.0;
                let y = self.ground(x, z);
                lo = lo.min(y);
                hi = hi.max(y);
            }
        }
        // A void's abyss would frame the depths: a few metres under the rim are enough.
        lo = lo.max(hi - 3.0);
        framed(
            Vec3::new(at[0] - half, lo, at[1] - half),
            Vec3::new(at[0] + half, hi + above, at[1] + half),
        )
    }

    /// The box round the scenery standing in `slot` (by their models' boxes), with the
    /// ground `r` cells round its middle.
    fn held(&self, slot: &Slot, r: f32) -> (Vec3, Vec3) {
        let [x, z] = slot.at;
        let y = self.ground(x, z);
        let mut min = Vec3::new(x - r, y, z - r);
        let mut max = Vec3::new(x + r, y + 0.3, z + r);
        let half = slot.side / 2.0;
        for s in &self.loaded.scene.world.statics {
            let p = s.transform.w_axis.truncate();
            if (p.x - x).abs() >= half || (p.z - z).abs() >= half {
                continue;
            }
            let Ok(model) = self.loaded.pack.model(&s.model) else {
                continue;
            };
            let b = model.meta.rest_bounds;
            for i in 0..8 {
                let corner = Vec3::new(
                    if i & 1 == 0 { b.min[0] } else { b.max[0] },
                    if i & 2 == 0 { b.min[1] } else { b.max[1] },
                    if i & 4 == 0 { b.min[2] } else { b.max[2] },
                );
                let q = s.transform.transform_point3(corner);
                min = min.min(q);
                max = max.max(q);
            }
        }
        (min, max)
    }

    /// The view of `slot`: what it holds framed.
    fn frame(&self, slot: &Slot) -> CameraView {
        let [x, z] = slot.at;
        match &slot.what {
            // Water pieces are drawn by the water, not as models: the pool's middle.
            What::Scenery { water: true, .. } => self.area(slot.at, 1.6, 0.1),
            What::Scenery { .. } => {
                let (min, max) = self.held(slot, 0.3);
                framed(min, max)
            }
            What::Patch(_) => {
                let (min, max) = self.held(slot, PATCH_RADIUS);
                framed(min, max)
            }
            What::Scatter { .. } => {
                let (min, max) = self.held(slot, DAB_RADIUS);
                framed(min, max)
            }
            What::Soil(_) => self.area(slot.at, 6.0, 0.0),
            What::Grass(_) => self.area(slot.at, 5.0, 0.6),
            // The plateau's face towards the camera.
            What::Wall(_) => self.area([x, z + 5.0], 5.0, 0.5),
            What::Kind(_) => self.area(slot.at, 7.5, 0.5),
            // The hall's spot and its fruit to the south.
            What::Base(_) => self.area([x, z + 7.0], 16.0, 4.0),
        }
    }

    /// The stage seen from `view`, as straight RGBA rows.
    fn picture(&mut self, gpu: &Gpu, view: &CameraView) -> Result<Vec<u8>> {
        let focus = [view.target.x, view.target.z];
        self.live.eye = Some(view.eye);
        self.live.view = Some(view.view_projection);
        let copy = |encoder: &mut wgpu::CommandEncoder| self.capture.copy(encoder);
        // A few frames, so what follows the view (shadows, streamed detail) settles.
        for i in 0..4 {
            self.live.feed_ripples(
                &mut self.renderer,
                &self.loaded.scene,
                i as f32 / 60.0,
                focus,
            );
            let hook: Option<&dyn Fn(&mut wgpu::CommandEncoder)> =
                if i == 3 { Some(&copy) } else { None };
            self.renderer
                .render(gpu, view, i as f32 / 60.0, &self.capture.view, hook);
        }
        gpu.device.poll(wgpu::PollType::wait_indefinitely())?;
        self.capture.read(&gpu.device)
    }
}

/// A view from the game's pitch through the narrow lens, the box `min`–`max` filling
/// [`FILL`] of the picture.
fn framed(min: Vec3, max: Vec3) -> CameraView {
    let pitch = GAME_PITCH_DEGREES.to_radians();
    let fov = FOV_DEGREES.to_radians();
    let back = Vec3::new(0.0, pitch.sin(), pitch.cos());
    let forward = -back;
    let right = forward.cross(Vec3::Y).normalize();
    let up = right.cross(forward);
    let corners: Vec<Vec3> = (0..8)
        .map(|i| {
            Vec3::new(
                if i & 1 == 0 { min.x } else { max.x },
                if i & 2 == 0 { min.y } else { max.y },
                if i & 4 == 0 { min.z } else { max.z },
            )
        })
        .collect();
    let mut target = (min + max) / 2.0;
    let radius = ((max - min).length() / 2.0).max(0.3);
    let mut distance = radius / (fov / 2.0).sin();
    let look = |target: Vec3, distance: f32| {
        CameraView::look_at(
            target + back * distance,
            target,
            fov,
            1.0,
            (distance * 0.05).max(0.05),
            distance * 3.0 + 64.0,
        )
    };
    for _ in 0..8 {
        let view = look(target, distance);
        let (mut lo, mut hi) = (glam::Vec2::splat(f32::MAX), glam::Vec2::splat(f32::MIN));
        for c in &corners {
            let p = view.view_projection * c.extend(1.0);
            let ndc = p.xy() / p.w.max(1e-4);
            lo = lo.min(ndc);
            hi = hi.max(ndc);
        }
        let middle = (lo + hi) / 2.0;
        let extent = ((hi - lo) / 2.0).max_element().max(1e-3);
        let half = distance * (fov / 2.0).tan();
        target += right * middle.x * half + up * middle.y * half;
        distance *= extent / FILL;
    }
    look(target, distance)
}

/// The median colour of a picture's middle quarter (sRGB values).
fn median(image: &[u8]) -> [f32; 3] {
    let side = RENDERED as usize;
    let mut channels: [Vec<u8>; 3] = Default::default();
    for y in side / 4..side * 3 / 4 {
        for x in side / 4..side * 3 / 4 {
            let p = &image[(y * side + x) * 4..][..4];
            for c in 0..3 {
                channels[c].push(p[c]);
            }
        }
    }
    let mut out = [0.0; 3];
    for c in 0..3 {
        channels[c].sort_unstable();
        out[c] = f32::from(channels[c][channels[c].len() / 2]);
    }
    out
}

/// Writes `image` (straight RGBA at [`RENDERED`]) as `<out>/<key>.jpg` at [`WRITTEN`];
/// its size in bytes.
fn save(out: &Path, key: &str, image: &[u8]) -> Result<u64> {
    let full = image::RgbaImage::from_raw(RENDERED, RENDERED, image.to_vec())
        .context("a picture of the stage")?;
    let small = image::imageops::resize(
        &full,
        WRITTEN,
        WRITTEN,
        image::imageops::FilterType::Lanczos3,
    );
    let rgb = image::DynamicImage::ImageRgba8(small).to_rgb8();
    let path = out.join(format!("{key}.jpg"));
    std::fs::create_dir_all(path.parent().expect("a folder"))?;
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, QUALITY)
        .encode_image(&rgb)
        .with_context(|| path.display().to_string())?;
    std::fs::write(&path, &bytes)?;
    Ok(bytes.len() as u64)
}
