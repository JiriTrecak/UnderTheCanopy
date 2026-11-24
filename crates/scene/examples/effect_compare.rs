//! Renders every effect of two cooked packs side by side and measures how far they differ:
//! the proof that converting the old layer shapes to graphs kept their look.
//!
//! ```sh
//! cargo run --release -p canopy-scene --example effect_compare -- \
//!     --old target/cooked-old/canopy.pack --new target/cooked-new/canopy.pack \
//!     --status <uses.json> --out <dir> [--only <id prefix>]
//! ```
//!
//! Each effect plays from the caster's place 8 m west to the target at the middle of a
//! flat zinc stage, alone, from its start, and is captured from the game's camera at three
//! moments of its life with the old table, again with another seed (the noise floor of
//! its randomness), and with the new table. `<dir>` gets `scores.csv`, a sheet per effect
//! (rows: moments; columns: old, new) and `index.html`.

use canopy_assets::{EffectTable, Pack};
use canopy_render::{
    Environment, Gpu, Renderer, World,
    actors::ActorInstance,
    camera::{FlatGround, RtsCamera},
    capture::{CAPTURE_FORMAT, Capture},
    device::DeviceOptions,
    effects::EffectFrame,
    environment::BiomeConfig,
    terrain::{LayerKind, PAINT_PER_CELL, TerrainDesc, TerrainLayer},
};
use canopy_scene::effects::{
    CueView, EffectSnapshot, ROOT_LIFT, Ride, frame::EffectEvaluator, seconds_ticks,
};
use glam::{Quat, Vec3};
use std::{collections::BTreeSet, fmt::Write, path::PathBuf, sync::Arc};

const W: u32 = 320;
const H: u32 = 200;
const STAGE: [u8; 3] = [0x18, 0x18, 0x1b];
/// Seconds between the frames simulated up to a picture.
const FRAME: f32 = 1.0 / 30.0;

const BIOME: &str = r##"{
  "name": "Stage",
  "light": { "sunDirection": [0.35, 0.8, 0.45], "sunColor": [1.0, 0.98, 0.94],
    "sunIntensity": 3, "skyColor": [0.5, 0.52, 0.58], "skyIntensity": 0.6,
    "lowerColor": [0.2, 0.2, 0.2], "exposure": 1,
    "shadowCascades": { "resolution": 1024, "exponent": 3, "transition": 0.1 },
    "fogOfWar": { "color": [0.05, 0.05, 0.06], "ring": 0.09, "noiseTile": 10,
      "strengthMultiplier": 1, "strengthSum": 0 } },
  "bloom": { "strength": 0, "threshold": 1, "knee": 0.1, "radius": 1 },
  "terrain": {
    "soil": { "albedo": "a", "normal": "n", "tiling": 1, "blend": -1 },
    "grass": { "albedo": "a", "normal": "n", "tiling": 1, "blend": 0.5 },
    "dirt": { "albedo": "a", "normal": "n", "tiling": 1, "blend": 0.5 },
    "waterbed": { "albedo": "a", "normal": "n", "tiling": 1, "blend": -1 },
    "stones": { "albedo": "a", "normal": "n", "tiling": 1, "blend": 0.5 },
    "rock": { "albedo": "a", "normal": "n", "tiling": 1, "blend": -1 } },
  "water": "w",
  "groundCover": { "radius": 1.3, "strength": 0.8 }
}"##;

fn stage() -> TerrainDesc {
    let span = 64u32;
    let n = ((span + 1) * (span + 1)) as usize;
    let grid = "asset.terrain.editor-stage-grid";
    TerrainDesc {
        span,
        origin: -32.0,
        heights: vec![0.0; n],
        water: vec![-40.0; n],
        layers: vec![TerrainLayer {
            kind: LayerKind::Base {
                tiling: 1.0 / (16.0 * 0.08),
            },
            albedo: canopy_scene::terrain::tile_entry(grid, 1),
            normal: canopy_scene::terrain::tile_entry(&format!("{grid}-normal"), 1),
            tint: [1.0; 3],
            frame: canopy_render::terrain::IDENTITY_FRAME,
            mask: vec![0; ((span * PAINT_PER_CELL + 1) as usize).pow(2)],
        }],
        shade: None,
        overlay: None,
        abyss: None,
        caps: None,
        rocks: None,
        grass: None,
        lit: None,
        walkable: None,
        picture: false,
    }
}

struct Args {
    old: PathBuf,
    new: PathBuf,
    status: BTreeSet<String>,
    out: PathBuf,
    only: Option<String>,
}

fn args() -> Args {
    let mut a = std::env::args().skip(1);
    let (mut old, mut new, mut status, mut out, mut only) = (None, None, None, None, None);
    while let Some(arg) = a.next() {
        let v = a.next().expect("a value");
        match arg.as_str() {
            "--old" => old = Some(v.into()),
            "--new" => new = Some(v.into()),
            "--status" => status = Some(v),
            "--out" => out = Some(v.into()),
            "--only" => only = Some(v),
            other => panic!("unknown option {other}"),
        }
    }
    let status = status.map_or_else(BTreeSet::new, |path| {
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        json["status"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect()
    });
    Args {
        old: old.expect("--old"),
        new: new.expect("--new"),
        status,
        out: out.expect("--out"),
        only,
    }
}

/// The models of both tables' layers, in the order the world loads them.
fn models(tables: &[&EffectTable]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in tables {
        for l in t.effects.iter().flat_map(|e| &e.layers) {
            if let Some(m) = &l.model
                && !out.contains(&m.model)
            {
                out.push(m.model.clone());
            }
        }
    }
    out
}

const TARGET: Vec3 = Vec3::new(0.0, 0.0, 0.0);
const CASTER: Vec3 = Vec3::new(-8.0, 0.0, 0.0);

/// The cues of every layer of `effect` played at the target from the caster, as the
/// director starts them for an ability event (no delivery).
fn cues(
    table: &EffectTable,
    effect: usize,
    seed: u32,
    persistent: bool,
    model_of: &dyn Fn(&str, Option<&str>) -> Option<(u32, Option<(u16, f32)>)>,
) -> Vec<CueView> {
    let e = &table.effects[effect];
    e.layers
        .iter()
        .enumerate()
        .filter(|(_, l)| l.primitive != canopy_assets::Primitive::Sound)
        .map(|(i, l)| {
            let lift = Vec3::Y * l.height;
            let ride = l.rides.and_then(|r| e.layers.get(usize::from(r))).map(|r| Ride {
                layer: l.rides.unwrap(),
                start: seconds_ticks(r.start),
                duration: seconds_ticks(r.duration),
                offset: Vec3::from_array(r.offset),
                spread: r.spread.unwrap_or(1.0),
            });
            CueView {
                id: 1 + effect as u32 * 64 + i as u32,
                effect: effect as u16,
                layer: i as u16,
                seed,
                start: seconds_ticks(l.start),
                finite_end: None,
                status_lifetime: persistent,
                duration: seconds_ticks(l.duration),
                size: l.size,
                spread: l.spread,
                duration_from: false,
                root: (if l.at_source { CASTER } else { TARGET })
                    + Vec3::from_array(l.offset)
                    + Vec3::Y * ROOT_LIFT,
                rotation: Quat::IDENTITY,
                hidden: false,
                origin: CASTER + lift,
                destination: TARGET + lift,
                flight: None,
                team: Some([0.9, 0.25, 0.2]),
                trail: None,
                model: l.model.as_ref().and_then(|m| {
                    model_of(&m.model, m.animation.as_ref().map(|a| a.0.as_str()))
                }),
                ride,
                ride_end: None,
                history: None,
            }
        })
        .collect()
}

/// Seconds an effect shows for: its layers' ends (with a tail), or a few seconds of a
/// looping or held one.
fn span(table: &EffectTable, effect: usize, persistent: bool) -> f32 {
    let e = &table.effects[effect];
    if persistent || e.looping {
        return 3.0;
    }
    e.layers
        .iter()
        .map(|l| l.start + l.duration + l.emitter.as_ref().map_or(0.0, |m| m.lifetime))
        .fold(0.2f32, f32::max)
        .min(6.0)
}

struct Shooter {
    gpu: Gpu,
    renderer: Renderer,
    capture: Capture,
    view: canopy_render::CameraView,
    eye: Vec3,
}

impl Shooter {
    fn shoot(&mut self, frame: &mut EffectFrame, models: &[ActorInstance]) -> Vec<u8> {
        self.renderer.set_effects(frame);
        self.renderer.set_actors(models);
        let capture = &self.capture;
        self.renderer.render(
            &self.gpu,
            &self.view,
            1.0,
            &capture.view,
            Some(&|encoder| capture.copy(encoder)),
        );
        capture.read(&self.gpu.device).unwrap()
    }

    fn load(&mut self, pack: &Pack, evaluator: &EffectEvaluator) {
        self.renderer
            .load_effect_textures(&self.gpu, pack, evaluator.textures());
        self.renderer.load_effect_curves(&self.gpu, evaluator.curves());
        self.renderer
            .load_effect_programs(&evaluator.graph_programs());
    }

    /// The effect's pictures at `moments` (seconds).
    fn play(
        &mut self,
        table: &Arc<EffectTable>,
        effect: usize,
        cues: Vec<CueView>,
        moments: &[f32],
    ) -> Vec<Vec<u8>> {
        let mut evaluator = EffectEvaluator::new(table.clone());
        let snapshot = EffectSnapshot {
            cues,
            ..EffectSnapshot::default()
        };
        let _ = effect;
        let mut out = Vec::new();
        let mut now = 0.0f32;
        for &t in moments {
            // The frames before it, as a game shows them (graphs simulate as they go).
            while now + FRAME < t {
                now += FRAME;
                let mut frame = EffectFrame::default();
                let mut models = Vec::new();
                evaluator.frame(
                    None,
                    &snapshot,
                    0.0,
                    seconds_ticks(now),
                    Some(self.eye),
                    &mut frame,
                    &mut models,
                );
                self.renderer.set_effects(&mut frame);
                self.renderer.simulate_effects(&self.gpu);
            }
            now = t;
            let mut frame = EffectFrame::default();
            let mut models = Vec::new();
            evaluator.frame(
                None,
                &snapshot,
                0.0,
                seconds_ticks(t),
                Some(self.eye),
                &mut frame,
                &mut models,
            );
            out.push(self.shoot(&mut frame, &models));
        }
        // Let the particles left behind go before the next effect.
        let mut frame = EffectFrame::default();
        let mut models = Vec::new();
        evaluator.frame(
            None,
            &EffectSnapshot::default(),
            0.0,
            seconds_ticks(moments.last().copied().unwrap_or(0.0) + 30.0),
            Some(self.eye),
            &mut frame,
            &mut models,
        );
        self.shoot(&mut frame, &models);
        out
    }
}

/// Linear light of an sRGB byte.
fn lin(c: u8) -> f32 {
    canopy_colour::srgb8_to_linear(c)
}

/// How far two pictures differ where either shows the effect, and how much either shows
/// it, summed over 4 × 4 blocks (so a sprite a texel to one side does not count).
fn difference(a: &[u8], b: &[u8], background: &[u8]) -> (f32, f32) {
    let block = 4;
    let (bw, bh) = (W / block, H / block);
    let cell = |img: &[u8], bx: u32, by: u32| -> [f32; 3] {
        let mut s = [0.0; 3];
        for y in by * block..(by + 1) * block {
            for x in bx * block..(bx + 1) * block {
                let i = ((y * W + x) * 4) as usize;
                for c in 0..3 {
                    s[c] += lin(img[i + c]);
                }
            }
        }
        s.map(|v| v / (block * block) as f32)
    };
    let (mut diff, mut signal) = (0.0, 0.0);
    for by in 0..bh {
        for bx in 0..bw {
            let (pa, pb, pg) = (cell(a, bx, by), cell(b, bx, by), cell(background, bx, by));
            for c in 0..3 {
                diff += (pa[c] - pb[c]).abs();
                signal += (pa[c] - pg[c]).abs().max((pb[c] - pg[c]).abs());
            }
        }
    }
    (diff, signal)
}

fn share((diff, signal): (f32, f32)) -> f32 {
    if signal < 0.5 { 0.0 } else { diff / signal }
}

/// A sheet: one row per moment, old on the left and new on the right, on the zinc stage.
fn sheet(rows: &[(Vec<u8>, Vec<u8>)]) -> image::RgbaImage {
    let pad = 6;
    let width = 2 * W + 3 * pad;
    let height = rows.len() as u32 * (H + pad) + pad;
    let mut img = image::RgbaImage::from_pixel(
        width,
        height,
        image::Rgba([STAGE[0], STAGE[1], STAGE[2], 255]),
    );
    for (r, (old, new)) in rows.iter().enumerate() {
        for (c, pic) in [old, new].into_iter().enumerate() {
            let (ox, oy) = (pad + c as u32 * (W + pad), pad + r as u32 * (H + pad));
            for y in 0..H {
                for x in 0..W {
                    let i = ((y * W + x) * 4) as usize;
                    img.put_pixel(
                        ox + x,
                        oy + y,
                        image::Rgba([pic[i], pic[i + 1], pic[i + 2], 255]),
                    );
                }
            }
        }
    }
    img
}

fn main() {
    let args = args();
    std::fs::create_dir_all(&args.out).unwrap();
    let old_pack = Pack::load(&args.old).expect("old pack");
    let new_pack = Pack::load(&args.new).expect("new pack");
    let old = Arc::new(old_pack.effects().expect("old effects"));
    let new = Arc::new(new_pack.effects().expect("new effects"));
    let gpu = Gpu::headless(DeviceOptions::default())
        .unwrap()
        .expect("a GPU");
    let biome: BiomeConfig = serde_json::from_str(BIOME).unwrap();
    let mut renderer = Renderer::new(&gpu, CAPTURE_FORMAT, [W, H], Environment::new(&biome));
    let actor_models = models(&[&old, &new]);
    let world = World {
        terrain: Some(stage()),
        actor_models: actor_models.clone(),
        ..Default::default()
    };
    renderer.load_world(&gpu, &new_pack, &world).unwrap();
    let mut camera = RtsCamera::new([-2.0, 0.0], None);
    camera.set_zoom(0.55);
    let view = camera.view(W as f32 / H as f32, &FlatGround);
    let eye = view.eye;
    let capture = Capture::new(&gpu.device, W, H);
    let mut shooter = Shooter {
        gpu,
        renderer,
        capture,
        view,
        eye,
    };
    let model_of = |name: &str, clip: Option<&str>| -> Option<(u32, Option<(u16, f32)>)> {
        let index = actor_models.iter().position(|m| m == name)? as u32;
        let clip = clip.and_then(|c| {
            let meta = new_pack.model(name).ok()?.meta;
            meta.clips
                .iter()
                .position(|k| k.name == c)
                .map(|i| (i as u16, meta.clips[i].duration))
        });
        Some((index, clip))
    };
    // Effects that had old layers, as the old table names them.
    let ids: Vec<(usize, usize)> = old
        .effects
        .iter()
        .enumerate()
        .filter(|(_, e)| e.layers.iter().any(|l| l.graph.is_none()))
        .filter(|(_, e)| args.only.as_ref().is_none_or(|p| e.id.starts_with(p)))
        .filter_map(|(i, e)| new.find(&e.id).map(|j| (i, j)))
        .collect();
    eprintln!("{} effects", ids.len());
    let background = shooter.shoot(&mut EffectFrame::default(), &[]);
    // The old table, twice (two seeds), then the new one.
    let mut evaluator = EffectEvaluator::new(old.clone());
    shooter.load(&old_pack, &evaluator);
    let mut moments_of = Vec::new();
    let mut old_pictures = Vec::new();
    let mut noise_pictures = Vec::new();
    for &(i, _) in &ids {
        let persistent = args.status.contains(&old.effects[i].id);
        let s = span(&old, i, persistent);
        let moments = vec![(s * 0.12).max(0.05), s * 0.4, s * 0.8];
        let a = cues(&old, i, 12345, persistent, &model_of);
        let b = cues(&old, i, 777, persistent, &model_of);
        old_pictures.push(shooter.play(&old, i, a, &moments));
        noise_pictures.push(shooter.play(&old, i, b, &moments));
        moments_of.push(moments);
    }
    evaluator = EffectEvaluator::new(new.clone());
    shooter.load(&new_pack, &evaluator);
    let mut csv = String::from("effect,moment,seconds,difference,noise,flagged\n");
    let mut html = String::from(
        "<!doctype html><meta charset=utf-8><title>Effects: old | new</title>\
         <style>body{background:#18181b;color:#d4d4d8;font:13px system-ui;margin:16px}\
         img{max-width:100%}h2{font-size:14px;margin:24px 0 4px}.flag{color:#fb923c}</style>\
         <h1>Old layers | converted graphs</h1>",
    );
    for (k, &(i, j)) in ids.iter().enumerate() {
        let id = &old.effects[i].id;
        let persistent = args.status.contains(id);
        let cues = cues(&new, j, 12345, persistent, &model_of);
        let pictures = shooter.play(&new, j, cues, &moments_of[k]);
        // Over the effect's life: the difference as a share of its light, against the
        // difference two seeds of the old effect make.
        let (mut diff, mut noise, mut signal) = (0.0, 0.0, 0.0);
        for (m, t) in moments_of[k].iter().enumerate() {
            let d = difference(&old_pictures[k][m], &pictures[m], &background);
            let n = difference(&old_pictures[k][m], &noise_pictures[k][m], &background);
            diff += d.0;
            noise += n.0;
            signal += d.1;
            let _ = writeln!(csv, "{id},{m},{t:.2},{:.3},{:.3}", share(d), share(n));
        }
        let worst = share((diff, signal));
        let noise = share((noise, signal));
        let flagged = worst > (noise * 2.0 + 0.1).max(0.25);
        let _ = writeln!(csv, "{id},all,,{worst:.3},{noise:.3},{}", u8::from(flagged));
        let rows: Vec<(Vec<u8>, Vec<u8>)> = old_pictures[k]
            .iter()
            .cloned()
            .zip(pictures)
            .collect();
        let file = format!("{}.png", id.replace('.', "_"));
        sheet(&rows).save(args.out.join(&file)).unwrap();
        let _ = write!(
            html,
            "<h2 class={}>{id} · difference {worst:.2}</h2><img src=\"{file}\">",
            if flagged { "flag" } else { "ok" }
        );
        eprintln!("{id}: {worst:.3}{}", if flagged { " FLAG" } else { "" });
    }
    std::fs::write(args.out.join("scores.csv"), csv).unwrap();
    std::fs::write(args.out.join("index.html"), html).unwrap();
}
