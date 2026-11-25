//! Renders a tiny test-owned world offscreen and checks the picture's basic invariants.
//! Skipped (passes) on machines without a GPU adapter, and on software adapters (WARP,
//! llvmpipe on CI runners), whose results say nothing about real GPUs.

use canopy_assets::{
    Aabb, AlphaMode, BlobBuilder, DepthStream, EntryKind, GroundContact, IndexFormat, Material,
    MaterialModel, MaterialTextures, ModelMeta, PackWriter, Prototype, Section, TextureAlpha,
    TextureDimension, TextureFormat, TextureMeta, Vertex, VertexColor,
};
use canopy_content::look::BiomeConfig;
use canopy_render::{
    Environment, Gpu, Renderer, World,
    camera::{CameraView, RtsCamera},
    capture::{CAPTURE_FORMAT, Capture},
    device::DeviceOptions,
    statics::StaticInstance,
    terrain::{LayerKind, PAINT_PER_CELL, TerrainDesc, TerrainLayer},
    water::{SurfaceField, UnrealWater, WaterDesc},
};
use glam::{Mat4, Vec3};
use std::path::PathBuf;

const BIOME: &str = r##"{
  "name": "Test",
  "light": { "sunDirection": [0.0, 0.866, 0.5], "sunColor": [1.0, 0.98, 0.94],
    "sunIntensity": 10, "skyColor": [0.5, 0.55, 0.65], "skyIntensity": 1,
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

fn texture_blob(format: TextureFormat, rgba: [u8; 4]) -> Vec<u8> {
    let mut b = BlobBuilder::new();
    let mut mips = Vec::new();
    for size in [4u32, 2, 1] {
        let texels: Vec<u8> = (0..size * size).flat_map(|_| rgba).collect();
        mips.push(b.push(&texels));
    }
    b.finish(
        EntryKind::Texture,
        &TextureMeta {
            format,
            dimension: TextureDimension::D2,
            width: 4,
            height: 4,
            depth: 1,
            source_width: 4,
            source_height: 4,
            alpha: TextureAlpha::Opaque,
            mips,
        },
    )
}

/// A 2 m cube around its origin, with a bright red emissive material.
fn cube_blob() -> Vec<u8> {
    let mut b = BlobBuilder::new();
    let mut vertices = Vec::new();
    let mut indices: Vec<u16> = Vec::new();
    // Six faces, four vertices each; positions quantised in the [-1, 1]×[0, 2]×[-1, 1] box.
    let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
        ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
    ];
    for (n, u, v) in faces {
        let base = vertices.len() as u16;
        for (su, sv) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let p: [f32; 3] = std::array::from_fn(|i| n[i] + u[i] * su + v[i] * sv);
            let q = |c: f32| ((c + 1.0) / 2.0 * 65535.0).round() as u16;
            let l1 = n.iter().map(|c: &f32| c.abs()).sum::<f32>();
            vertices.push(Vertex {
                position: [q(p[0]), q(p[1]), q(p[2]), 0],
                normal: [(n[0] / l1 * 32767.0) as i16, (n[1] / l1 * 32767.0) as i16],
                uv: [0, 0],
            });
        }
        // The z = −1 face of the octahedral map needs the folded encoding; the cube
        // only needs plausible normals, so −z keeps (0, 0) (→ +z) for simplicity.
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    let vertex_span = b.push(&vertices);
    let index_span = b.push(&indices);
    let depth_positions: Vec<[u16; 4]> = vertices.iter().map(|v| v.position).collect();
    let depth_span = b.push(&depth_positions);
    let depth_indices = b.push(&indices);
    let bounds = Aabb {
        min: [-1.0; 3],
        max: [1.0; 3],
    };
    let material = Material {
        name: "red".into(),
        model: MaterialModel::Prop,
        base_color: [0.2, 0.0, 0.0, 1.0],
        emissive: [4.0, 0.0, 0.0],
        roughness: 1.0,
        metalness: 0.0,
        specular: 0.0,
        specular_color: [1.0; 3],
        alpha: AlphaMode::Opaque,
        alpha_cutoff: 0.5,
        double_sided: true,
        casts_shadow: true,
        vertex_color: VertexColor::None,
        painted: false,
        foliage: false,
        backside_lighting: 0.0,
        subsurface: [0.0; 3],
        subsurface_tint: 0.0,
        dithered: false,
        rock: None,
        crown_normal: 0.0,
        snow_surface: false,
        team_color: None,
        normal_scale: 1.0,
        occlusion_strength: 1.0,
        active: None,
        pulse: None,
        uv_scroll: [0.0; 2],
        textures: MaterialTextures::default(),
    };
    let meta = ModelMeta {
        asset: "test.cube".into(),
        rest_bounds: bounds,
        bounds,
        position_min: [-1.0, -1.0, -1.0],
        position_extent: [2.0, 2.0, 2.0],
        uv_min: [0.0; 2],
        uv_extent: [1.0; 2],
        vertex_count: vertices.len() as u32,
        vertices: vertex_span,
        colors: None,
        leaves: None,
        lightmap_uvs: None,
        tangents: None,
        skin: None,
        index_format: IndexFormat::U16,
        indices: index_span,
        sections: vec![Section {
            material: 0,
            first_index: 0,
            index_count: indices.len() as u32,
            base_vertex: 0,
            vertex_count: vertices.len() as u32,
        }],
        depth: DepthStream {
            vertex_count: vertices.len() as u32,
            positions: depth_span,
            skin: None,
            index_format: IndexFormat::U16,
            index_count: indices.len() as u32,
            indices: depth_indices,
            masked: Vec::new(),
        },
        lods: Vec::new(),
        materials: vec![material],
        skeleton: None,
        clips: Vec::new(),
        states: Vec::new(),
        sockets: Vec::new(),
        wind: None,
        plant_height: None,
        ground: GroundContact::Pivot,
        ground_offset: 0.0,
        canopy: false,
        prototype: Prototype::default(),
    };
    b.finish(EntryKind::Model, &meta)
}

fn write_pack() -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let path = std::env::temp_dir().join(format!(
        "canopy-render-test-{}-{}.pack",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let file = std::fs::File::create(&path).unwrap();
    let mut writer = PackWriter::new(std::io::BufWriter::new(file)).unwrap();
    for (name, blob) in [
        (
            "tile/albedo",
            texture_blob(TextureFormat::Rgba8UnormSrgb, [90, 140, 60, 240]),
        ),
        (
            "tile/normal",
            texture_blob(TextureFormat::Rgba8Unorm, [128, 128, 255, 128]),
        ),
        (
            "ripples/normal",
            texture_blob(TextureFormat::Rgba8Unorm, [128, 128, 255, 255]),
        ),
    ] {
        let at = writer.write_blob(&blob).unwrap();
        writer.add_entry(name.into(), EntryKind::Texture, at);
    }
    let at = writer.write_blob(&cube_blob()).unwrap();
    writer.add_entry("cube".into(), EntryKind::Model, at);
    writer.finish([0; 32]).unwrap();
    path
}

fn terrain() -> TerrainDesc {
    let span = 32u32;
    let n = ((span + 1) * (span + 1)) as usize;
    let heights = (0..n)
        .map(|i| {
            let (x, z) = ((i % 33) as f32 - 16.0, (i / 33) as f32 - 16.0);
            (2.0 - (x * x + z * z).sqrt() * 0.2).max(0.0)
        })
        .collect();
    TerrainDesc {
        span,
        origin: -16.0,
        heights,
        water: vec![-17.0; n],
        layers: vec![TerrainLayer {
            kind: LayerKind::Base { tiling: 1.0 },
            albedo: "tile/albedo".into(),
            normal: "tile/normal".into(),
            tint: [1.0; 3],
            frame: canopy_render::terrain::IDENTITY_FRAME,
            mask: vec![0; ((span * PAINT_PER_CELL + 1) as usize).pow(2)],
        }],
        abyss: None,
        caps: None,
        rocks: None,
        grass: None,
        lit: None,
        walkable: None,
        picture: false,
    }
}

/// The one device every test renders with, as the game's renderers share theirs (its kept
/// pipelines too); `None` without a GPU adapter or on a software one.
fn gpu() -> Option<&'static Gpu> {
    static GPU: std::sync::OnceLock<Option<Gpu>> = std::sync::OnceLock::new();
    GPU.get_or_init(|| {
        let Some(gpu) = Gpu::headless(DeviceOptions::default()).unwrap() else {
            eprintln!("no GPU adapter: skipped");
            return None;
        };
        if gpu.adapter.get_info().device_type == wgpu::DeviceType::Cpu {
            eprintln!("software adapter {}: skipped", gpu.name());
            return None;
        }
        Some(gpu)
    })
    .as_ref()
}

#[test]
fn a_tiny_world_renders_without_holes() {
    let Some(gpu) = gpu() else { return };
    let biome: BiomeConfig = serde_json::from_str(BIOME).unwrap();
    biome.validate().unwrap();
    let environment = Environment::new(&biome);
    let (width, height) = (256, 144);
    let mut renderer = Renderer::new(gpu, CAPTURE_FORMAT, [width, height], environment);
    let pack_path = write_pack();
    let pack = canopy_assets::Pack::load(&pack_path).unwrap();
    let world = World {
        terrain: Some(terrain()),
        statics: vec![StaticInstance {
            model: "cube".into(),
            transform: Mat4::from_translation(Vec3::new(0.0, 2.0, 0.0)),
            owner_color: None,
            tint: None,
        }],
        ..Default::default()
    };
    renderer.load_world(gpu, &pack, &world).unwrap();
    let mut camera = RtsCamera::new([0.0, 0.0], None);
    camera.zoom_range = (0.05, 2.0);
    camera.set_zoom(0.3);
    let view: CameraView = camera.view(
        width as f32 / height as f32,
        &canopy_render::camera::FlatGround,
    );
    let capture = Capture::new(&gpu.device, width, height);
    let report = renderer.render(
        gpu,
        &view,
        1.0,
        &capture.view,
        Some(&|encoder| capture.copy(encoder)),
    );
    let pixels = capture.read(&gpu.device).unwrap();
    std::fs::remove_file(&pack_path).ok();
    if let Ok(out) = std::env::var("CANOPY_TEST_SHOT") {
        image::save_buffer(out, &pixels, width, height, image::ExtendedColorType::Rgba8).unwrap();
    }

    assert_eq!(
        report.passes,
        [
            "cull",
            "skin",
            "shadow",
            "forward",
            "simulate",
            "distortion",
            "effects",
            "sight",
            "post",
            "world_ui",
            "ui"
        ]
    );
    assert!(report.draws >= 4, "{report:?}");
    assert!(report.terrain_chunks == 1);
    let texels: Vec<[u8; 4]> = pixels
        .chunks_exact(4)
        .map(|c| [c[0], c[1], c[2], c[3]])
        .collect();
    // Every pixel is written and opaque; nothing is black (NaNs and holes come out black).
    assert!(texels.iter().all(|t| t[3] == 255));
    let black = texels
        .iter()
        .filter(|t| t[0] < 4 && t[1] < 4 && t[2] < 4)
        .count();
    assert_eq!(black, 0, "{black} black pixels");
    // The emissive cube (red, toned towards pink by the tone curve) covers the middle of
    // the view; lit ground surrounds it.
    let red = texels
        .iter()
        .filter(|t| t[0] > 200 && t[0] > t[1] + 80)
        .count();
    let green = texels.iter().filter(|t| t[1] > t[0] && t[1] > t[2]).count();
    assert!(red > 200, "cube coverage {red}");
    assert!(green > 1000, "ground coverage {green}");
    // The cube stands in the middle: the centre column crosses it.
    let column = (0..height).map(|y| texels[(y * width + width / 2) as usize]);
    assert!(column.filter(|t| t[0] > 200 && t[0] > t[1] + 80).count() > 10);

    // A building foundation on the mound's flank, its base above the falling ground:
    // the pad and bank draw (and cast a shadow) without holes.
    renderer.set_foundations(
        gpu,
        &[canopy_render::terrain::foundations::Foundation {
            center: [6.0, 4.0],
            half: [3.0, 2.0],
            base: 1.2,
        }],
    );
    let with = renderer.render(
        gpu,
        &view,
        1.0,
        &capture.view,
        Some(&|encoder| capture.copy(encoder)),
    );
    let pixels = capture.read(&gpu.device).unwrap();
    assert_eq!(with.foundations, 1);
    // it draws, and casts a shadow
    assert!(with.draws > report.draws, "{with:?}");
    let black = pixels
        .chunks_exact(4)
        .filter(|t| t[0] < 4 && t[1] < 4 && t[2] < 4)
        .count();
    assert_eq!(black, 0, "{black} black pixels with a foundation");
}

/// A basin west of the mound: bed −1 at the far west rising to the shore, water at 0.
fn lake() -> TerrainDesc {
    let mut t = terrain();
    for (i, h) in t.heights.iter_mut().enumerate() {
        let x = (i % 33) as f32 - 16.0;
        if x < -2.0 {
            *h = (-1.0 + (x + 16.0) * 0.08).min(*h);
        }
    }
    t.water = vec![0.0; t.heights.len()];
    t
}

#[test]
fn a_tiny_lake_renders_with_its_water_and_every_post_effect() {
    let Some(gpu) = gpu() else { return };
    let mut biome: BiomeConfig = serde_json::from_str(BIOME).unwrap();
    biome.bloom.strength = 0.3;
    biome.validate().unwrap();
    let environment = Environment::new(&biome);
    let (width, height) = (256, 144);
    let mut renderer = Renderer::new(gpu, CAPTURE_FORMAT, [width, height], environment);
    let pack_path = write_pack();
    let pack = canopy_assets::Pack::load(&pack_path).unwrap();
    let terrain = lake();
    // Red goes first through the water, so what lies under it turns blue-green.
    let unreal = UnrealWater {
        absorption: [1.2, 0.18, 0.28],
        scattering: [0.03, 0.04, 0.035],
        anisotropy: 0.1,
        refraction_near: 1.1,
        refraction_far: 1.02,
        refraction_distance: 50.0,
        roughness: 0.02,
        fresnel_roughness: 0.1,
        specular: 0.255,
        ripples: "ripples/normal".into(),
        ripple_near: 4.0,
        ripple_far: 25.0,
        ripple_far_start: 50.0,
        ripple_far_length: 100.0,
        ripple_strength: 0.25,
        distant_strength: [0.25, 0.3],
        distant_power: 9.0,
        ripple_speed: 0.6,
        bend: 0.2,
        glow: [0.0, 0.0, 0.0, 1.0],
    };
    let world = World {
        water: Some(WaterDesc {
            unreal,
            flow: Vec::new(),
        }),
        terrain: Some(terrain.clone()),
        ..Default::default()
    };
    renderer.load_world(gpu, &pack, &world).unwrap();
    let mut camera = RtsCamera::new([-6.0, 0.0], None);
    camera.zoom_range = (0.05, 2.0);
    camera.set_zoom(0.3);
    let view: CameraView = camera.view(width as f32 / height as f32, &terrain);
    // The west of the view is the lake.
    assert!(terrain.water(-12.0, 0.0) > terrain.walk(-12.0, 0.0, 0));

    let capture = Capture::new(&gpu.device, width, height);
    let shoot = |renderer: &mut Renderer| {
        let report = renderer.render(
            gpu,
            &view,
            2.0,
            &capture.view,
            Some(&|encoder| capture.copy(encoder)),
        );
        let pixels: Vec<[u8; 4]> = capture
            .read(&gpu.device)
            .unwrap()
            .chunks_exact(4)
            .map(|c| [c[0], c[1], c[2], c[3]])
            .collect();
        (report, pixels)
    };
    let (report, pixels) = shoot(&mut renderer);
    if let Ok(out) = std::env::var("CANOPY_TEST_LAKE") {
        let bytes: Vec<u8> = pixels.iter().flatten().copied().collect();
        image::save_buffer(out, &bytes, width, height, image::ExtendedColorType::Rgba8).unwrap();
    }
    assert_eq!(
        report.passes,
        [
            "cull",
            "skin",
            "shadow",
            "forward",
            "scene_copy",
            "water",
            "simulate",
            "distortion",
            "effects",
            "bloom",
            "sight",
            "post",
            "world_ui",
            "ui"
        ]
    );
    assert!(
        report.water.cells > 0 && report.water.draws > 0,
        "{report:?}"
    );
    let black = |p: &[[u8; 4]]| {
        p.iter()
            .filter(|t| t[0] < 4 && t[1] < 4 && t[2] < 4)
            .count()
    };
    assert_eq!(black(&pixels), 0);
    assert!(pixels.iter().all(|t| t[3] == 255));
    // The west half is water: darker and bluer than the dry ground in the east.
    let mean = |x0: u32, x1: u32| {
        let mut sum = [0f32; 3];
        let mut n = 0.0;
        for y in height / 3..height * 2 / 3 {
            for x in x0..x1 {
                let t = pixels[(y * width + x) as usize];
                for c in 0..3 {
                    sum[c] += f32::from(t[c]);
                }
                n += 1.0;
            }
        }
        sum.map(|v| v / n)
    };
    // The west is under water: the same bed drawn dry is redder.
    let water = mean(4, width / 5);
    renderer.set_without(gpu, canopy_render::audit::NO_WATER);
    let (dry_report, dry_pixels) = shoot(&mut renderer);
    renderer.set_without(gpu, 0);
    assert_eq!(dry_report.water.draws, report.water.draws);
    let dry = {
        let mut sum = [0f32; 3];
        let mut n = 0.0;
        for y in height / 3..height * 2 / 3 {
            for x in 4..width / 5 {
                let t = dry_pixels[(y * width + x) as usize];
                for c in 0..3 {
                    sum[c] += f32::from(t[c]);
                }
                n += 1.0;
            }
        }
        sum.map(|v| v / n)
    };
    assert!(
        water[0] / water[2].max(1.0) < dry[0] / dry[2].max(1.0) * 0.95,
        "water {water:?} dry {dry:?}"
    );

    // Half render scale: the same picture at the output size, no holes.
    renderer.set_quality(
        gpu,
        canopy_render::Quality {
            render_scale: 0.5,
            ..Default::default()
        },
    );
    assert_eq!(renderer.scene_size(), [width / 2, height / 2]);
    let (_, half) = shoot(&mut renderer);
    assert_eq!(black(&half), 0);
    let difference: f32 = pixels
        .iter()
        .zip(&half)
        .map(|(a, b)| {
            (0..3)
                .map(|c| (f32::from(a[c]) - f32::from(b[c])).abs())
                .sum::<f32>()
        })
        .sum::<f32>()
        / (pixels.len() * 3) as f32;
    assert!(difference < 12.0, "mean difference {difference}");
    std::fs::remove_file(&pack_path).ok();
}

/// The game UI pass draws the HUD's quads over the finished frame and blends them in
/// sRGB space through the capture's non-sRGB view, as the old browser HUD did (D33).
#[test]
fn the_ui_pass_composites_the_hud_in_srgb_space() {
    let Some(gpu) = gpu() else { return };
    let biome: BiomeConfig = serde_json::from_str(BIOME).unwrap();
    let environment = Environment::new(&biome);
    let (width, height) = (64, 32);
    let mut renderer = Renderer::new(gpu, CAPTURE_FORMAT, [width, height], environment);
    let capture = Capture::new(&gpu.device, width, height);
    let view: CameraView =
        RtsCamera::new([0.0, 0.0], None).view(2.0, &canopy_render::camera::FlatGround);
    let shoot = |renderer: &mut Renderer| {
        renderer.render(gpu, &view, 0.0, &capture.view, Some(&|e| capture.copy(e)));
        capture.read(&gpu.device).unwrap()
    };
    let background = shoot(&mut renderer);
    let mut list = canopy_ui::DrawList {
        viewport: [width, height],
        ..Default::default()
    };
    let quad = |x: f32, alpha: u8| {
        canopy_ui::Quad::new(
            canopy_ui::QuadKind::Shape,
            canopy_ui::Rect::new(x, 0.0, 32.0, 32.0),
            canopy_ui::Color::rgba(255, 0, 0, alpha),
        )
    };
    list.quads = vec![quad(0.0, 255), quad(32.0, 128)];
    list.batches = vec![canopy_ui::Batch {
        texture: None,
        scissor: None,
        quads: 0..2,
    }];
    list.atlas.size = 64;
    let ui = renderer.ui_mut(gpu);
    ui.submit(gpu, &list);
    ui.set_target(Some(capture.ui_view.clone()));
    let hud = shoot(&mut renderer);
    let at = |pixels: &[u8], x: usize, y: usize| {
        let i = (y * width as usize + x) * 4;
        [pixels[i], pixels[i + 1], pixels[i + 2]]
    };
    assert_eq!(at(&hud, 16, 16), [255, 0, 0]);
    let under = at(&background, 48, 16);
    let over = at(&hud, 48, 16);
    let mix = |c: u8, d: u8| {
        (f32::from(c) * (1.0 - 128.0 / 255.0) + f32::from(d) * 128.0 / 255.0).round()
    };
    let expected = [mix(under[0], 255), mix(under[1], 0), mix(under[2], 0)];
    for i in 0..3 {
        assert!(
            (f32::from(over[i]) - expected[i]).abs() <= 2.0,
            "{over:?} vs {expected:?} over {under:?}"
        );
    }
    // Without a new HUD frame the pass draws nothing.
    assert_eq!(at(&shoot(&mut renderer), 16, 16), at(&background, 16, 16));
}

/// Effects, the fog of war, the world UI and the HUD images on the tiny world: each
/// changes the picture where it should.
#[test]
fn effects_fog_world_ui_and_hud_images_render() {
    use canopy_render::{
        PortraitSubject,
        actors::ActorInstance,
        effects::EffectFrame,
        fog::FogCells,
        world_ui::{OverlayVertex, WorldUiFrame, overlay},
    };
    let Some(gpu) = gpu() else { return };
    let biome: BiomeConfig = serde_json::from_str(BIOME).unwrap();
    let environment = Environment::new(&biome);
    let (width, height) = (256, 144);
    let mut renderer = Renderer::new(gpu, CAPTURE_FORMAT, [width, height], environment);
    let pack_path = write_pack();
    let pack = canopy_assets::Pack::load(&pack_path).unwrap();
    let world = World {
        terrain: Some(terrain()),
        actor_models: vec!["cube".into()],
        ..Default::default()
    };
    renderer.load_world(gpu, &pack, &world).unwrap();
    renderer.bake_minimap(gpu, 32, [0.0, 0.0, 32.0], 64);
    renderer.set_portrait(
        gpu,
        Some(PortraitSubject {
            instance: ActorInstance::rest(0, Mat4::IDENTITY),
            building: false,
            close: false,
            framing: None,
        }),
        64,
    );
    let mut camera = RtsCamera::new([0.0, 0.0], None);
    camera.zoom_range = (0.05, 2.0);
    camera.set_zoom(0.3);
    let view = camera.view(
        width as f32 / height as f32,
        &canopy_render::camera::FlatGround,
    );
    let capture = Capture::new(&gpu.device, width, height);
    let shoot = |renderer: &mut Renderer| {
        let report = renderer.render(
            gpu,
            &view,
            1.0,
            &capture.view,
            Some(&|encoder| capture.copy(encoder)),
        );
        (report, capture.read(&gpu.device).unwrap())
    };
    let luminance = |pixels: &[u8], x0: u32, y0: u32, x1: u32, y1: u32| {
        let mut sum = 0.0;
        for y in y0..y1 {
            for x in x0..x1 {
                let i = ((y * width + x) * 4) as usize;
                sum += f64::from(pixels[i]) + f64::from(pixels[i + 1]) + f64::from(pixels[i + 2]);
            }
        }
        sum / f64::from((x1 - x0) * (y1 - y0) * 3)
    };
    let (report, plain) = shoot(&mut renderer);
    assert!(report.passes.contains(&"minimap") && report.passes.contains(&"portrait"));
    let centre = (
        width / 2 - 10,
        height / 2 - 10,
        width / 2 + 10,
        height / 2 + 10,
    );
    let before = luminance(&plain, centre.0, centre.1, centre.2, centre.3);

    // A burst of one big white sprite over the middle brightens it.
    let graph: canopy_fx::Graph = serde_json::from_value(serde_json::json!({
        "nodes": [
            {"id": "spawn", "kind": "spawner", "inputs": {"count": 1, "life": [5, 5]}},
            {"id": "size", "kind": "sizeOverLife", "inputs": {"size": [6, 6]}},
            {"id": "draw", "kind": "billboard"}
        ],
        "wires": [
            {"from": "spawn.out", "to": "size.in"},
            {"from": "size.out", "to": "draw.in"}
        ]
    }))
    .unwrap();
    let program = canopy_fx::check(&canopy_fx::flow::expand(&graph, None).unwrap()).unwrap();
    let layer = canopy_fx::compile::compile(&program, &[]);
    renderer.load_effect_programs(&[&layer.wgsl]);
    let sprite_at = |height: f32| {
        use canopy_render::graph_fx::{GraphDraw, GraphLayerUniform, GraphMode, GraphStep};
        let mut emitter = Mat4::from_translation(Vec3::new(0.0, height, 0.0)).to_cols_array_2d();
        emitter[3][3] = 1.0;
        let mut frame = EffectFrame::default();
        frame.graph.clear_pool.push((0, 64 * layer.stride));
        frame.graph.clear_parts.push((0, 64));
        frame.graph.steps.push(GraphStep {
            program: 0,
            layer: GraphLayerUniform {
                effect_time: 1.0 / 60.0,
                dt: 1.0 / 60.0,
                capacity: 64,
                stride: layer.stride,
                spawn_count: 1,
                renderers: 1,
                running: 1,
                emitter,
                team: [1.0; 4],
                ..GraphLayerUniform::default()
            },
        });
        frame.graph.draws.push(GraphDraw {
            cue: 1,
            texture: None,
            mode: GraphMode::Camera,
            additive: true,
            distort: false,
            soft: 0.0,
            flipbook: [1, 1],
            crossfade: false,
            core: 0.0,
            ramp: [[0.0; 4]; canopy_render::graph_fx::RAMP_KEYS],
            ramp_keys: 0,
            softness: 0.1,
            aspect: 1.0,
            taper: 1.0,
            render_base: 0,
            renderer: 0,
            renderers: 1,
            particles: 64,
        });
        frame
    };
    renderer.set_effects(&mut sprite_at(3.0));
    let (report, lit) = shoot(&mut renderer);
    assert!(report.effects.draws >= 1, "{:?}", report.effects);
    let after = luminance(&lit, centre.0, centre.1, centre.2, centre.3);
    assert!(after > before + 20.0, "effects {before} → {after}");

    // Effects read the scene's depth: the same sprite under the ground does not show.
    renderer.set_effects(&mut sprite_at(-20.0));
    let (_, hidden) = shoot(&mut renderer);
    let under = luminance(&hidden, centre.0, centre.1, centre.2, centre.3);
    assert!(
        (under - before).abs() < 2.0,
        "buried effect {before} → {under}"
    );
    renderer.set_effects(&mut EffectFrame::default());

    // A red overlay quad lands where it says, over everything.
    let mut ui = WorldUiFrame::default();
    let v = |x: f32, y: f32| OverlayVertex {
        position: [x, y],
        color: [1.0, 0.0, 0.0, 1.0],
        kind: [overlay::SOLID, 0, 0, 0],
        ..Default::default()
    };
    ui.quad([v(10.0, 10.0), v(30.0, 10.0), v(30.0, 30.0), v(10.0, 30.0)]);
    renderer.set_world_ui(&mut ui);
    let (_, marked) = shoot(&mut renderer);
    let i = ((20 * width + 20) * 4) as usize;
    assert!(
        marked[i] > 240 && marked[i + 1] < 20,
        "{:?}",
        &marked[i..i + 4]
    );
    renderer.set_world_ui(&mut WorldUiFrame::default());

    // Unexplored everywhere: the ground goes dark in the fog of war's colour; in sight
    // everywhere it is as before where the map is (the map covers x, z ≥ 0 here).
    let cells = vec![0u8; 64 * 64];
    renderer.set_fog(
        gpu,
        Some(FogCells {
            size: 64,
            cells: &cells,
            changed: None,
        }),
    );
    let (_, dark) = shoot(&mut renderer);
    if let Ok(out) = std::env::var("CANOPY_TEST_FOG") {
        image::save_buffer(out, &dark, width, height, image::ExtendedColorType::Rgba8).unwrap();
    }
    let mean = |p: &[u8]| {
        p.chunks_exact(4)
            .map(|t| f64::from(t[0]) + f64::from(t[1]) + f64::from(t[2]))
            .sum::<f64>()
            / (p.len() / 4) as f64
    };
    let seen = vec![2u8; 64 * 64];
    renderer.set_fog(
        gpu,
        Some(FogCells {
            size: 64,
            cells: &seen,
            changed: None,
        }),
    );
    let (_, bright) = shoot(&mut renderer);
    assert!(
        mean(&dark) < mean(&bright) * 0.5,
        "fogged {} in sight {}",
        mean(&dark),
        mean(&bright)
    );
    renderer.set_fog(gpu, None);

    // The HUD images.
    let read = |texture: &wgpu::Texture| {
        let image = Capture::new(&gpu.device, 64, 64);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        image.copy_from(&mut encoder, texture);
        gpu.queue.submit([encoder.finish()]);
        image.read(&gpu.device).unwrap()
    };
    let minimap = read(renderer.minimap_texture().unwrap());
    let lit = minimap
        .chunks_exact(4)
        .filter(|t| t[0] > 20 || t[1] > 20 || t[2] > 20)
        .count();
    assert!(lit > 1000, "minimap {lit}");
    let portrait = read(renderer.portrait_texture().unwrap());
    let covered = portrait.chunks_exact(4).filter(|t| t[3] > 200).count();
    assert!(covered > 200, "portrait coverage {covered}");
    assert_eq!(portrait[3], 0, "the portrait's corner is transparent");
    std::fs::remove_file(&pack_path).ok();
}
