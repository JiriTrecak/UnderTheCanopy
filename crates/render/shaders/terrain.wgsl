// Terrain: vertex-pulled chunks with stitched levels of detail, and the painted ground
// (D188): the biome's layers by their painted weights, height blended and normalised as
// Unreal's landscape layers, at most four layers per pixel; the walls' flat tops, and the
// ground drawn from above (its colour for the grass roots and the light bake, its material
// picture). The foundations (foundations.wgsl) and the kits' rock (rocks.wgsl) follow it in
// the one module (terrain/gpu.rs `TERRAIN_WGSL`).

const CHUNK: u32 = 32u;
const NO_LAYER: u32 = 255u;
const KIND_BASE: u32 = 0u;
const KIND_TILED: u32 = 1u;
const NONE: u32 = 0xffffu;

struct Layer {
    // kind, albedo, normal (array layers; NONE when absent), 0
    kind: vec4u,
    // tiling, height blend (Unreal's: 2 w - 1 + blend x height; 0 or less blends by
    // weight alone), edge, breakup
    params: vec4f,
    // rgb tint, a: 0
    tint: vec4f,
    // the texture's turn on the ground (cosine, sine) and its offset in repeats
    frame: vec4f,
}

struct TerrainInfo {
    // origin, span, vertices, 1 / vertices
    grid: vec4f,
    // paint samples per side, samples per cell, 1 / samples per side, 0
    paint: vec4f,
    // 0, 0, layer count, the first cliff kit's rock albedo layer + 1 (0: no kit on the map)
    counts: vec4u,
    // x: the first of the four ground-under-grass mask slices + 1 (0: no grass)
    under: vec4u,
    layers: array<Layer, 64>, // MAX_LAYERS
}

struct Chunk {
    // x | z << 16
    position: u32,
    // lod | −x << 8 | +x << 16 | −z << 24 … +z in `extra`
    levels: u32,
    extra: u32,
    pad: u32,
}

@group(1) @binding(0) var heights: texture_2d<f32>;
@group(1) @binding(1) var normals: texture_2d<f32>;
// the layers' painted weights, one slice each, at the paint's samples
@group(1) @binding(2) var masks: texture_2d_array<f32>;
// the ground under the grass (grass.rs `under`), at the vertices
@group(1) @binding(3) var under_grass: texture_2d_array<f32>;
@group(1) @binding(4) var selection: texture_2d<u32>;
@group(1) @binding(5) var albedo_tiles: texture_2d_array<f32>;
@group(1) @binding(6) var normal_tiles: texture_2d_array<f32>;
@group(1) @binding(7) var occlusion_tiles: texture_2d_array<f32>;
@group(1) @binding(8) var clamp_sampler: sampler;
@group(1) @binding(9) var tile_sampler: sampler;
@group(1) @binding(10) var<uniform> terrain: TerrainInfo;
@group(2) @binding(0) var<storage, read> chunks: array<Chunk>;

fn height_at(x: u32, z: u32) -> f32 {
    let last = u32(terrain.grid.y);
    return textureLoad(heights, vec2u(min(x, last), min(z, last)), 0).r;
}

struct VsOut {
    // invariant: the occlusion prepass and the forward pass place it exactly alike
    @builtin(position) @invariant clip: vec4f,
    @location(0) world: vec3f,
}

// Height along a chunk edge shared with a coarser neighbour: on the neighbour's straight
// edge between its vertices.
fn stitched(fixed: u32, along: u32, start: u32, coarse: u32, on_x: bool) -> f32 {
    let local = along - start;
    let rem = local % coarse;
    let a = start + local - rem;
    let b = a + coarse;
    let t = f32(rem) / f32(coarse);
    if (on_x) {
        return mix(height_at(a, fixed), height_at(b, fixed), t);
    }
    return mix(height_at(fixed, a), height_at(fixed, b), t);
}

fn chunk_vertex(vid: u32, inst: u32) -> vec3f {
    let c = chunks[inst];
    let cx = c.position & 0xffffu;
    let cz = c.position >> 16u;
    let lod = c.levels & 0xffu;
    let left = (c.levels >> 8u) & 0xffu;
    let right = (c.levels >> 16u) & 0xffu;
    let top = (c.levels >> 24u) & 0xffu;
    let bottom = c.extra & 0xffu;
    let step = 1u << lod;
    let n = CHUNK >> lod;
    let i = vid % (n + 1u);
    let j = vid / (n + 1u);
    let x0 = cx * CHUNK;
    let z0 = cz * CHUNK;
    let gx = x0 + i * step;
    let gz = z0 + j * step;
    var h = height_at(gx, gz);
    if (i == 0u && left > lod) {
        h = stitched(gx, gz, z0, 1u << left, false);
    } else if (i == n && right > lod) {
        h = stitched(gx, gz, z0, 1u << right, false);
    }
    if (j == 0u && top > lod) {
        h = stitched(gz, gx, x0, 1u << top, true);
    } else if (j == n && bottom > lod) {
        h = stitched(gz, gx, x0, 1u << bottom, true);
    }
    let origin = terrain.grid.x;
    return vec3f(origin + f32(gx), h, origin + f32(gz));
}

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, @builtin(instance_index) inst: u32) -> VsOut {
    let world = chunk_vertex(vid, inst);
    var out: VsOut;
    out.world = world;
    out.clip = frame.view_proj * vec4f(world, 1.0);
    return out;
}

// The ground in the sun's map, at a coarser level than drawn: each vertex at the lowest
// fine height within its triangles' reach, so the coarse surface never stands above the
// real one. Over a drop it would (a level's corners reaching out past a wall along a
// diagonal) and cast a staircase of teeth beside the wall's own straight shadow.
@vertex
fn vs_shadow(@builtin(vertex_index) vid: u32, @builtin(instance_index) inst: u32) -> @builtin(position) vec4f {
    var world = chunk_vertex(vid, inst);
    let lod = chunks[inst].levels & 0xffu;
    let reach = i32(1u << lod);
    let at = vec2i(world.xz - terrain.grid.x);
    let last = i32(terrain.grid.y);
    for (var dz = -reach; dz <= reach; dz++) {
        for (var dx = -reach; dx <= reach; dx++) {
            let p = clamp(at + vec2i(dx, dz), vec2i(0), vec2i(last));
            world.y = min(world.y, height_at(u32(p.x), u32(p.y)));
        }
    }
    return frame.view_proj * vec4f(world, 1.0);
}

// --- Noise (old `terrainNoise`) ------------------------------------------------------

fn hash2(p0: vec2f) -> f32 {
    var p = fract(p0 * vec2f(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
}

fn value_noise(p: vec2f) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    let a = hash2(i);
    let b = hash2(i + vec2f(1.0, 0.0));
    let c = hash2(i + vec2f(0.0, 1.0));
    let d = hash2(i + vec2f(1.0, 1.0));
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}

fn noise2(p: vec2f) -> f32 {
    return value_noise(p) * 0.65 + value_noise(p * 2.03 + vec2f(5.2, 1.3)) * 0.35;
}

// How far a painted edge wanders (D125, a layer's `breakup`): the paint is read at a place
// moved by world-space noise in three octaves (about 3 m, 1.1 m and 0.4 m across), so the
// line between painted cells meanders and frays instead of stepping cell by cell. One
// field for every layer, so neighbouring paints keep meeting; at most `EDGE_REACH` metres
// at a breakup of 1, which the cells' layer lists cover (`select_layers`).
const EDGE_REACH: f32 = 0.95;

fn edge_warp(p: vec2f) -> vec2f {
    let a = vec2f(value_noise(p * 0.33), value_noise(p * 0.33 + vec2f(31.7, 47.1))) - 0.5;
    let b = vec2f(value_noise(p * 0.9 + vec2f(7.3, 2.9)), value_noise(p * 0.9 + vec2f(13.1, 71.3))) - 0.5;
    let c = vec2f(value_noise(p * 2.5 + vec2f(3.7, 9.1)), value_noise(p * 2.5 + vec2f(57.3, 5.9))) - 0.5;
    return clamp((a * 1.1 + b * 0.6 + c * 0.3) * 1.6, vec2f(-1.0), vec2f(1.0)) * EDGE_REACH;
}

// Fine specks (about 0.5 m and 0.2 m across), −0.5 to 0.5, that fray a painted edge's
// transition so it thins out like sparse grass rather than fading as a gradient.
fn edge_fray(p: vec2f) -> f32 {
    return value_noise(p * 2.1 + vec2f(11.3, 3.1)) * 0.6 + value_noise(p * 5.3 + vec2f(1.9, 23.7)) * 0.4 - 0.5;
}

// Tangent frame of the height-field normal: x → world x, y → world z, z → normal.
fn ground_basis(n: vec3f) -> mat3x3f {
    let b = normalize(cross(vec3f(1.0, 0.0, 0.0), n));
    let t = normalize(cross(n, b));
    return mat3x3f(t, b, n);
}

struct Ground {
    ar: vec4f,
    nh: vec4f,
    om: vec2f,
    painted: f32,
    // How much of it is painted over the biome's base ground (the cells' own layers).
    cover: f32,
}

fn sample_tile(array_index: u32, tex: u32, uv: vec2f, dx: vec2f, dy: vec2f) -> vec4f {
    if (tex == 0u) {
        return textureSampleGrad(albedo_tiles, tile_sampler, uv, array_index, dx, dy);
    } else if (tex == 1u) {
        return textureSampleGrad(normal_tiles, tile_sampler, uv, array_index, dx, dy);
    }
    return textureSampleGrad(occlusion_tiles, tile_sampler, uv, array_index, dx, dy);
}

fn occlusion_of(layer: Layer, uv: vec2f, dx: vec2f, dy: vec2f) -> vec2f {
    if (layer.kind.w == NONE) {
        return vec2f(1.0, 0.0);
    }
    return sample_tile(layer.kind.w, 2u, uv, dx, dy).rg;
}

// The height field's normal at `xz`.
fn terrain_normal(xz: vec2f) -> vec3f {
    let mask_uv = (xz - terrain.grid.x + 0.5) / terrain.grid.z;
    return normalize(textureSampleLevel(normals, clamp_sampler, mask_uv, 0.0).xyz);
}

// How much of the sky reaches the ground under a closed sward.
const UNDER_GRASS_OCCLUSION: f32 = 0.4;

// The composited ground at `world` (with the screen derivatives of its position) on a
// surface facing `base_normal` (D188): the cell's layers by their painted weights (the base
// takes what the others leave), each raised by its texture's height as Unreal's height
// blend does (`2 w - 1 + blend x height`), then normalised.
fn ground_at(
    world: vec3f,
    at: vec2f,
    base_normal: vec3f,
    dx: vec2f,
    dy: vec2f,
    height_dx: f32,
    height_dy: f32,
) -> Ground {
    let xz = world.xz;
    let origin = terrain.grid.x;
    // Which layers and how much of each: read at `at` (the place itself, but for a wall's
    // top, which is the ground of the cell behind it); the textures at the place.
    let paint_uv = ((at - origin) * terrain.paint.y + 0.5) * terrain.paint.z;
    let span = u32(terrain.grid.y);
    let cell = vec2u(clamp(floor(at - origin), vec2f(0.0), vec2f(f32(span - 1u))));
    let slots = textureLoad(selection, cell, 0);
    // Where a layer with breakup reads its paint (computed once, on first need).
    var warp = vec2f(0.0);
    var fray = 0.0;
    var warped = false;

    // The painted weights of the cell's layers; the base (slot 0) takes the rest.
    var weights = array<f32, 4>(0.0, 0.0, 0.0, 0.0);
    var painted = 0.0;
    for (var s = 1u; s < 4u; s++) {
        let id = slots[s];
        if (id == NO_LAYER) {
            break;
        }
        let layer = terrain.layers[id];
        var uv = paint_uv;
        var w: f32;
        if (layer.params.w > 0.0) {
            if (!warped) {
                warp = edge_warp(at);
                fray = edge_fray(at);
                warped = true;
            }
            let amount = min(layer.params.w, 1.0);
            uv = paint_uv + warp * amount * terrain.paint.y * terrain.paint.z;
            // Through the transition the paint thins out in specks, not as a gradient.
            let raw = textureSampleLevel(masks, clamp_sampler, uv, id, 0.0).r;
            w = clamp(raw + fray * amount * raw * (1.0 - raw) * 4.0, 0.0, 1.0);
        } else {
            w = textureSampleLevel(masks, clamp_sampler, uv, id, 0.0).r;
        }
        weights[s] = w;
        painted += w;
    }
    weights[0] = max(1.0 - painted, 0.0);

    var g: Ground;
    var ar = vec4f(0.0);
    var nh = vec4f(0.0);
    var total = 0.0;
    var base_share = 0.0;
    for (var s = 0u; s < 4u; s++) {
        let id = slots[s];
        if (id == NO_LAYER) {
            break;
        }
        let w = weights[s];
        if (w <= 0.0) {
            continue;
        }
        let layer = terrain.layers[id];
        let scale = layer.params.x * 0.08;
        // the texture turned and moved on the ground (Unreal's layer rotation), its
        // normal's slopes turned back into the ground's frame
        let turn = mat2x2f(layer.frame.xy, vec2f(-layer.frame.y, layer.frame.x));
        let uv = turn * (xz * scale) + layer.frame.zw;
        var lar = sample_tile(layer.kind.y, 0u, uv, turn * (dx * scale), turn * (dy * scale));
        var lnh = sample_tile(layer.kind.z, 1u, uv, turn * (dx * scale), turn * (dy * scale));
        lnh = vec4f(transpose(turn) * (lnh.xy - 0.50196) + 0.50196, lnh.zw);
        // A thin fringe of paint darkens by its `edge`.
        let edge = layer.params.z;
        lar = vec4f(lar.rgb * layer.tint.rgb * mix(1.0, clamp((w - 0.25) / 0.75, 0.0, 1.0), edge), lar.a);
        let blend = layer.params.y;
        var k = w;
        if (blend > 0.0) {
            k = clamp(2.0 * w - 1.0 + blend * lnh.a, 0.0001, 1.0);
        }
        ar += lar * k;
        nh += lnh * k;
        total += k;
        if (s == 0u) {
            base_share = k;
        }
    }
    total = max(total, 0.0001);
    g.ar = ar / total;
    g.nh = vec4f(normalize((nh.rgb / total) * 2.0 - 1.0) * 0.5 + 0.5, nh.a / total);
    g.om = vec2f(1.0, 0.0);
    g.painted = 0.0;
    g.cover = 1.0 - base_share / total;

    // Under grass the ground takes its blades' colour, as far as the sward closes (grass.rs
    // `under`), and the sky reaches it less, so a sward reads as one carpet: lit in the
    // sun, deep in the shade.
    if (terrain.under.x != 0u) {
        let first = terrain.under.x - 1u;
        let mask_uv = (at - origin + 0.5) / terrain.grid.z;
        let share = textureSampleLevel(under_grass, clamp_sampler, mask_uv, first + 3u, 0.0).r;
        if (share > 0.0) {
            let c = vec3f(
                textureSampleLevel(under_grass, clamp_sampler, mask_uv, first, 0.0).r,
                textureSampleLevel(under_grass, clamp_sampler, mask_uv, first + 1u, 0.0).r,
                textureSampleLevel(under_grass, clamp_sampler, mask_uv, first + 2u, 0.0).r,
            );
            g.ar = vec4f(mix(g.ar.rgb, c * c, share), g.ar.a);
            g.om.x = g.om.x * mix(1.0, UNDER_GRASS_OCCLUSION, share);
        }
    }
    return g;
}

// The sheer ground behind a rock kit's rocks: the share of a triangle's normal that
// points up below which it is all backing and above which none (66° and 60° of slope),
// how dark the kit's rock is there (a crevice's), and the metres its texture tiles over.
const BACKING_SLOPE: vec2f = vec2f(0.4, 0.5);
const BACKING_SHADE: f32 = 0.3;
const BACKING_TILE: f32 = 4.0;

// The debug mesh view (`CANOPY_SHOW_MESH`): how near `world` lies to an edge of the ground's
// cells or their split (each cell's two triangles meet on its (x + 1, z)–(x, z + 1)
// diagonal), 1 on a line, 0 away from one.
fn mesh_lines(world: vec3f) -> f32 {
    let f = fract(world.xz - vec2f(terrain.grid.x));
    let w = max(fwidth(world.xz), vec2f(1e-4)) * 1.2;
    let grid = max(1.0 - smoothstep(0.0, w.x, min(f.x, 1.0 - f.x)), 1.0 - smoothstep(0.0, w.y, min(f.y, 1.0 - f.y)));
    let diagonal = 1.0 - smoothstep(0.0, (w.x + w.y) * 0.7, abs(f.x + f.y - 1.0));
    return max(grid, diagonal);
}

@fragment
fn fs_main(in: VsOut) -> SceneOut {
    let frag = in.clip;
    let world = in.world;
    let base_normal = terrain_normal(world.xz);
    let dx = dpdx(world.xz);
    let dy = dpdy(world.xz);
    let height_dx = dpdx(world.y);
    let height_dy = dpdy(world.y);
    let g = ground_at(world, world.xz, base_normal, dx, dy, height_dx, height_dy);
    let tangent = 2.0 * (g.nh.rgb - 0.50196) * vec3f(1.0, 1.0, 0.55);
    let normal = normalize(ground_basis(base_normal) * tangent);
    var surface: Surface;
    surface.position = world;
    surface.normal = normal;
    surface.albedo = g.ar.rgb;
    surface.roughness = g.ar.a;
    surface.metalness = g.om.y;
    surface.occlusion = g.om.x;
    surface.backside = 0.0;
    surface.specular = 1.0 - g.painted;
    surface.model = LIGHT_STANDARD;
    // Behind a rock kit's rocks the ground falls as one sheer sheet under the wall's top
    // (`behind_walls` in the generator), and the ground's texture would run stretched down
    // it. There it is the kit's rock deep in shadow, its texture laid across the sheet, so
    // whatever shows between two rocks reads as a crevice in the rock, never a flat
    // plane. The sheet is told by the triangle's own slope: the generator leaves no other
    // ground that steep, and none of the sheet above the rock before it (D159).
    let face = cross(dpdx(world), dpdy(world));
    let backing = (1.0 - smoothstep(BACKING_SLOPE.x, BACKING_SLOPE.y, abs(face.y) / max(length(face), 1e-9)))
        * select(0.0, 1.0, terrain.counts.w != 0u);
    let across = normalize(vec2f(-face.z, face.x) + vec2f(1e-6, 0.0));
    let sheet_uv = vec2f(dot(world.xz, across), -world.y) / BACKING_TILE;
    let sheet_dx = dpdx(sheet_uv);
    let sheet_dy = dpdy(sheet_uv);
    if (backing > 0.0) {
        let rock = textureSampleGrad(albedo_tiles, tile_sampler, sheet_uv, max(terrain.counts.w, 1u) - 1u, sheet_dx, sheet_dy).rgb;
        let out = normalize(face) * select(-1.0, 1.0, face.y >= 0.0);
        surface.normal = normalize(mix(surface.normal, out, backing));
        surface.albedo = mix(surface.albedo, rock * BACKING_SHADE, backing);
        surface.roughness = mix(surface.roughness, 1.0, backing);
        surface.metalness = surface.metalness * (1.0 - backing);
        surface.occlusion = mix(surface.occlusion, BACKING_SHADE, backing);
        surface.specular = surface.specular * (1.0 - backing);
    }
    // The debug view of the backing (`CANOPY_SHOW_BACKING`): pure magenta, unlit.
    if (terrain.under.y != 0u && backing > 0.0) {
        return scene_out(vec4f(8.0, 0.0, 8.0, 1.0), world);
    }
    if (terrain.under.z != 0u) {
        surface.albedo = mix(vec3f(0.25, 0.3, 0.25), vec3f(1.0), mesh_lines(world));
        surface.metalness = 0.0;
    }
    // the ground's baked light (D186); the sheet behind a kit's rock keeps the probes'
    if (backing <= 0.0) {
        surface = with_ground_light(surface);
    }
    let view = normalize(frame.eye.xyz - world);
    // A void draws no ground: only its abyss.
    let color = mix(surface_light(surface, view, frag.xy), frame.abyss.rgb, void_ground(world));
    return scene_out(vec4f(color, 1.0), world);
}

// Into the occlusion prepass (occlusion.rs): `fs_main`'s shading normal and the view depth.
@fragment
fn fs_occlusion(in: VsOut) -> OcclusionOut {
    let world = in.world;
    let base_normal = terrain_normal(world.xz);
    let dx = dpdx(world.xz);
    let dy = dpdy(world.xz);
    let height_dx = dpdx(world.y);
    let height_dy = dpdy(world.y);
    let face = cross(dpdx(world), dpdy(world));
    let g = ground_at(world, world.xz, base_normal, dx, dy, height_dx, height_dy);
    let tangent = 2.0 * (g.nh.rgb - 0.50196) * vec3f(1.0, 1.0, 0.55);
    var normal = normalize(ground_basis(base_normal) * tangent);
    let backing = (1.0 - smoothstep(BACKING_SLOPE.x, BACKING_SLOPE.y, abs(face.y) / max(length(face), 1e-9)))
        * select(0.0, 1.0, terrain.counts.w != 0u);
    if (backing > 0.0) {
        let out = normalize(face) * select(-1.0, 1.0, face.y >= 0.0);
        normal = normalize(mix(normal, out, backing));
    }
    return occlusion_out(normal, world);
}

// --- Wall tops (D125, `WallCaps`) ------------------------------------------------------

struct CapOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) at: vec2f,
}

@vertex
fn vs_cap(@location(0) position: vec3f, @location(1) at: vec2f) -> CapOut {
    var out: CapOut;
    out.world = position;
    out.at = at;
    out.clip = frame.view_proj * vec4f(position, 1.0);
    return out;
}

// A wall's top is the ground behind it: its layers and paint read there, its textures
// mapped where it lies, lit as the ground it covers stood before the wall sank it (flat
// on a plateau, D125; pitched along a ramp's side), so the ground runs to the wall's edge
// without a seam.
@fragment
fn fs_cap(in: CapOut) -> SceneOut {
    let world = in.world;
    let dx = dpdx(world);
    let dy = dpdy(world);
    // Lit as the ground it covers (the ground as it stood before the wall sank it), so the
    // top and the ground beside it are one surface.
    let ground_normal = terrain_normal(world.xz);
    let g = ground_at(world, in.at, ground_normal, dx.xz, dy.xz, dx.y, dy.y);
    let tangent = 2.0 * (g.nh.rgb - 0.50196) * vec3f(1.0, 1.0, 0.55);
    var surface: Surface;
    surface.position = world;
    surface.normal = normalize(ground_basis(ground_normal) * tangent);
    surface.albedo = g.ar.rgb;
    surface.roughness = g.ar.a;
    surface.metalness = g.om.y;
    surface.occlusion = g.om.x;
    surface.backside = 0.0;
    surface.specular = 1.0 - g.painted;
    surface.model = LIGHT_STANDARD;
    if (terrain.under.z != 0u) {
        surface.albedo = mix(vec3f(0.6, 0.1, 0.6), vec3f(0.0), mesh_lines(world));
        surface.metalness = 0.0;
    }
    // the ground's baked light behind the wall, where its ground is read (D186)
    surface.position = vec3f(in.at.x, world.y, in.at.y);
    surface = with_ground_light(surface);
    surface.position = world;
    let view = normalize(frame.eye.xyz - world);
    let color = surface_light(surface, view, in.clip.xy);
    return scene_out(vec4f(color, 1.0), world);
}

// Into the occlusion prepass (occlusion.rs): `fs_cap`'s shading normal and the view depth.
@fragment
fn fs_cap_occlusion(in: CapOut) -> OcclusionOut {
    let world = in.world;
    let dx = dpdx(world);
    let dy = dpdy(world);
    // Lit as the ground it covers (the ground as it stood before the wall sank it), so the
    // top and the ground beside it are one surface.
    let ground_normal = terrain_normal(world.xz);
    let g = ground_at(world, in.at, ground_normal, dx.xz, dy.xz, dx.y, dy.y);
    let tangent = 2.0 * (g.nh.rgb - 0.50196) * vec3f(1.0, 1.0, 0.55);
    return occlusion_out(normalize(ground_basis(ground_normal) * tangent), world);
}

// --- The ground's colour from above (grass roots, `terrain/grass.rs`) -----------------

struct BakeOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
}

// One triangle over the whole target: uv (0, 0) is the terrain's vertex 0, v along z.
@vertex
fn vs_bake(@builtin(vertex_index) v: u32) -> BakeOut {
    let uv = vec2f(f32((v << 1u) & 2u), f32(v & 2u));
    var out: BakeOut;
    out.uv = uv;
    out.clip = vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    return out;
}

// The composited ground's albedo (its layers and painted cells, before light).
@fragment
fn fs_bake(in: BakeOut) -> @location(0) vec4f {
    let xz = terrain.grid.x + in.uv * terrain.grid.y;
    let world = vec3f(xz.x, ground_height(xz), xz.y);
    let g = ground_at(world, xz, terrain_normal(xz), dpdx(xz), dpdy(xz), 0.0, 0.0);
    return vec4f(g.ar.rgb, 1.0);
}

// The ground's material as a picture from above (landscape.rs `GroundPicture::for_terrain`),
// for rock that takes the ground under it: a texel's place is its world position modulo the
// terrain's span, as the landscape's ring (`frame.wgsl ground_picture_at`). Its colour
// (sRGB-encoded) and specular (Unreal's, 0.5 the usual); its normal's two level components,
// its roughness, and 1: ground drawn.
struct PictureOut {
    @location(0) colour: vec4f,
    @location(1) normal: vec4f,
}

@fragment
fn fs_picture(in: BakeOut) -> PictureOut {
    let span = terrain.grid.y;
    let origin = terrain.grid.x;
    let along = in.uv * span;
    let q = along - origin;
    let xz = origin + q - span * floor(q / span);
    let world = vec3f(xz.x, ground_height(xz), xz.y);
    let base_normal = terrain_normal(xz);
    let g = ground_at(world, xz, base_normal, dpdx(along), dpdy(along), 0.0, 0.0);
    let tangent = 2.0 * (g.nh.rgb - 0.50196) * vec3f(1.0, 1.0, 0.55);
    let n = normalize(ground_basis(base_normal) * tangent);
    var out: PictureOut;
    out.colour = vec4f(srgb_encode(g.ar.rgb), 0.5 * (1.0 - g.painted));
    out.normal = vec4f(n.xz * 0.5 + 0.5, g.ar.a, 1.0);
    return out;
}
