// Terrain: vertex-pulled chunks with stitched levels of detail, and the layered ground
// (old `sourceTerrainShader`: base, tiled height-blended layers, atlas corner tiles,
// biplanar cliffs), at most four layers per pixel. Building foundations (D44): the pad
// and bank under each building, shaded as the ground they stand on.

const CHUNK: u32 = 32u;
const NO_LAYER: u32 = 255u;
const KIND_BASE: u32 = 0u;
const KIND_TILED: u32 = 1u;
const KIND_ATLAS: u32 = 2u;
const KIND_CLIFF: u32 = 3u;
const NONE: u32 = 0xffffu;

struct Layer {
    // kind, albedo, normal, occlusion (array layers; NONE when absent)
    kind: vec4u,
    // tiled: tiling, blend, edge, breakup. atlas: columns, rows, atlas slot, 0.
    // cliff: start slope, full slope, vertical size, 0
    params: vec4f,
    // rgb tint, a: painted
    tint: vec4f,
    // tiled: fade (metres, the mask carries it), 1 with painted edges, 0, 0
    soft: vec4f,
    // atlas: the tile per corner mask. Tiled with painted edges: the first row holds the
    // texture cells' slot, the sheet's albedo layer, and the lip's height and shadow as bits.
    corners: array<vec4u, 4>,
}

struct TerrainInfo {
    // origin, span, vertices, 1 / vertices
    grid: vec4f,
    // texture cells: start x, start z, cell size; w: layer-list cell offset
    cells: vec4f,
    // texture cells x, z; layer count; the first cliff kit's rock albedo layer + 1 (0: no
    // kit on the map)
    counts: vec4u,
    // painted ground: corner x, z, 1 / width, 1 / depth (zero width: none)
    overlay: vec4f,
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
@group(1) @binding(2) var masks: texture_2d_array<f32>;
@group(1) @binding(3) var atlas_cells: texture_2d_array<u32>;
@group(1) @binding(4) var selection: texture_2d<u32>;
@group(1) @binding(5) var albedo_tiles: texture_2d_array<f32>;
@group(1) @binding(6) var normal_tiles: texture_2d_array<f32>;
@group(1) @binding(7) var occlusion_tiles: texture_2d_array<f32>;
@group(1) @binding(8) var clamp_sampler: sampler;
@group(1) @binding(9) var tile_sampler: sampler;
@group(1) @binding(10) var<uniform> terrain: TerrainInfo;
@group(1) @binding(11) var overlay_image: texture_2d<f32>;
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

fn density(w: f32, height: f32, blend: f32) -> f32 {
    return smoothstep(0.0, 1.0, clamp((w + (height - 0.5) * 0.55 - 0.5) / max(blend, 0.00001) + 0.5, 0.0, 1.0));
}

// Tangent frame of the height-field normal: x → world x, y → world z, z → normal.
fn ground_basis(n: vec3f) -> mat3x3f {
    let b = normalize(cross(vec3f(1.0, 0.0, 0.0), n));
    let t = normalize(cross(n, b));
    return mat3x3f(t, b, n);
}

// Painted edges (a tiled layer's `edges`, Warcraft III's corner tiles): how much of the
// ground at `xz` the layer covers, from its sheet's tile for the texture cell's corner
// mask (tile `m` at column m % 4, row m / 4). `soft` widens the read (in metres), for the
// smooth shape of the lip; the read stays inside the tile, so neighbouring tiles of the
// sheet never bleed in.
fn edge_cover(layer: Layer, xz: vec2f, soft: f32) -> f32 {
    let size = terrain.cells.z;
    let grid = (xz - terrain.cells.xy) / size;
    let cell = vec2i(floor(grid));
    if (any(cell < vec2i(0)) || any(cell >= vec2i(terrain.counts.xy))) {
        return 0.0;
    }
    let code = textureLoad(atlas_cells, vec2u(cell), layer.corners[0].x, 0).r;
    let corners = code & 15u;
    if (corners == 0u) {
        return 0.0;
    }
    if (corners == 15u) {
        return 1.0;
    }
    let reach = max(soft / size, 1.0 / 256.0);
    let local = clamp(fract(grid), vec2f(reach * 0.5), vec2f(1.0 - reach * 0.5));
    let uv = (vec2f(f32(corners % 4u), f32(corners / 4u)) + local) / 4.0;
    let d = vec2f(reach / 4.0, 0.0);
    return textureSampleGrad(albedo_tiles, tile_sampler, uv, layer.corners[0].y, d, d.yx).a;
}

// A layer's painted lip at `xz`: x its sharp coverage, yz the slope of the raised lip
// (rise per metre along world x and z), w the shadow it throws on the ground beside it.
// Only sharp reads, a few taps each: a softened read would have to stay clear of its
// tile's border and leave the shape cut square there.
fn edge_lip(layer: Layer, xz: vec2f, pixel: f32) -> vec4f {
    let height = bitcast<f32>(layer.corners[0].z);
    let shadow = bitcast<f32>(layer.corners[0].w);
    let cover = edge_cover(layer, xz, pixel);
    // The lip's shape: the coverage's change over a rounded bank about its height wide.
    let e = clamp(height * 0.3, max(pixel, 0.05), 0.5);
    var hx = 0.0;
    var hz = 0.0;
    for (var k = 1; k <= 2; k++) {
        let d = e * f32(k);
        hx += (edge_cover(layer, xz + vec2f(d, 0.0), pixel) - edge_cover(layer, xz - vec2f(d, 0.0), pixel)) / f32(k);
        hz += (edge_cover(layer, xz + vec2f(0.0, d), pixel) - edge_cover(layer, xz - vec2f(0.0, d), pixel)) / f32(k);
    }
    let slope = vec2f(hx, hz) / (3.0 * e) * height;
    // Its shadow: how much of the way towards the sun, as far as the lip's height reaches
    // at the sun's angle, the layer covers (within EDGE_SHADOW_REACH, terrain/mod.rs).
    let sun = frame.sun_direction.xyz;
    let flat = length(sun.xz);
    var shade = 0.0;
    if (flat > 0.001 && shadow > 0.0 && cover < 1.0) {
        let reach = min(height * flat / max(sun.y, 0.25), 1.4);
        let towards = sun.xz / flat;
        // Taps close enough together that the falloff shows no copies of the outline (only
        // pixels by a painted edge run them).
        var held = 0.0;
        for (var k = 0; k < 14; k++) {
            held += edge_cover(layer, xz + towards * reach * (f32(k) + 0.5) / 14.0, pixel);
        }
        shade = shadow * smoothstep(0.0, 0.8, held / 14.0) * (1.0 - cover);
    }
    return vec4f(cover, slope, shade);
}

fn corner_tile(layer: Layer, mask: u32) -> u32 {
    let v = layer.corners[mask / 4u];
    return v[mask % 4u];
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

// A cliff layer over `g` by `alpha`: its wall texture projected on the two vertical
// planes that face `normal` most.
fn cliff_over(
    g0: Ground,
    layer: Layer,
    world: vec3f,
    base_normal: vec3f,
    dx: vec2f,
    dy: vec2f,
    height_dx: f32,
    height_dy: f32,
    alpha: f32,
) -> Ground {
    var g = g0;
    let xz = world.xz;
    let size = terrain.cells.z;
    let vertical = layer.params.z;
    let signs = select(vec2f(-1.0), vec2f(1.0), base_normal.xz >= vec2f(0.0));
    let blend_x = abs(base_normal.x) / max(abs(base_normal.x) + abs(base_normal.z), 0.0001);
    let uv_x = vec2f(-xz.y * signs.x / size, world.y / vertical);
    let uv_z = vec2f(xz.x * signs.y / size, world.y / vertical);
    let ddx_x = vec2f(-dx.y * signs.x / size, height_dx / vertical);
    let ddy_x = vec2f(-dy.y * signs.x / size, height_dy / vertical);
    let ddx_z = vec2f(dx.x * signs.y / size, height_dx / vertical);
    let ddy_z = vec2f(dy.x * signs.y / size, height_dy / vertical);
    let ax = sample_tile(layer.kind.y, 0u, uv_x, ddx_x, ddy_x);
    let az = sample_tile(layer.kind.y, 0u, uv_z, ddx_z, ddy_z);
    let nx = sample_tile(layer.kind.z, 1u, uv_x, ddx_x, ddy_x).rgb * 2.0 - 1.0;
    let nz = sample_tile(layer.kind.z, 1u, uv_z, ddx_z, ddy_z).rgb * 2.0 - 1.0;
    let ox = occlusion_of(layer, uv_x, ddx_x, ddy_x);
    let oz = occlusion_of(layer, uv_z, ddx_z, ddy_z);
    let wall_normal = normalize(mix(
        vec3f(nz.x * signs.y, nz.y, nz.z * signs.y),
        vec3f(nx.z * signs.x, nx.y, -nx.x * signs.x),
        blend_x,
    ));
    let local_normal = transpose(ground_basis(base_normal)) * wall_normal;
    var wall = mix(az, ax, blend_x);
    wall = vec4f(wall.rgb * layer.tint.rgb, wall.a);
    g.ar = mix(g.ar, wall, alpha);
    g.nh = mix(g.nh, vec4f(local_normal * 0.5 + 0.5, 0.5), alpha);
    g.om = mix(g.om, mix(oz, ox, blend_x), alpha);
    g.painted = mix(g.painted, layer.tint.a, alpha);
    return g;
}

// How much of the sky reaches the ground under a closed sward.
const UNDER_GRASS_OCCLUSION: f32 = 0.4;

// The composited ground at `world` (with the screen derivatives of its position) on a
// surface facing `base_normal`: the cell's layers in order, cliffs gated by its slope.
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
    let vertices = terrain.grid.z;
    // Which layers and how much of each: read at `at` (the place itself, but for a wall's
    // top, which is the ground of the cell behind it); the textures at the place.
    let mask_uv = (at - origin + 0.5) / vertices;
    let slope = length(base_normal.xz) / max(base_normal.y, 0.0001);
    let span = u32(terrain.grid.y);
    let cell = vec2u(clamp(floor(at - origin - terrain.cells.w), vec2f(0.0), vec2f(f32(span - 1u))));
    let slots = textureLoad(selection, cell, 0);
    // Where a layer with breakup reads its paint (computed once, on first need).
    var warp = vec2f(0.0);
    var fray = 0.0;
    var warped = false;

    var g: Ground;
    g.ar = vec4f(0.5, 0.5, 0.5, 1.0);
    g.nh = vec4f(0.5, 0.5, 1.0, 0.5);
    g.om = vec2f(1.0, 0.0);
    g.painted = 0.0;
    g.cover = 0.0;

    for (var s = 0u; s < 4u; s++) {
        let id = slots[s];
        if (id == NO_LAYER) {
            break;
        }
        let layer = terrain.layers[id];
        let kind = layer.kind.x;
        let floor_slot = s == 0u;
        // A tiled layer that covers the cell needs no weight; one with none here adds
        // nothing, so its tiles are not read.
        let covers = kind == KIND_BASE || (kind == KIND_TILED && floor_slot);
        var weight0 = 1.0;
        // The weight as painted (and faded), before the fray: a fading layer mixes in by it.
        var plain = 1.0;
        if (!covers) {
            var uv = mask_uv;
            if (kind == KIND_TILED && layer.params.w > 0.0) {
                if (!warped) {
                    warp = edge_warp(at);
                    fray = edge_fray(at);
                    warped = true;
                }
                let amount = min(layer.params.w, 1.0);
                uv = mask_uv + warp * amount / vertices;
                // Through the transition the paint thins out in specks, not as a gradient.
                let w = textureSampleLevel(masks, clamp_sampler, uv, id, 0.0).r;
                plain = w;
                weight0 = clamp(w + fray * amount * w * (1.0 - w) * 4.0, 0.0, 1.0);
            } else {
                weight0 = textureSampleLevel(masks, clamp_sampler, uv, id, 0.0).r;
                plain = weight0;
            }
        }

        // Painted edges: the sheet's coverage is the layer's weight, its lip tilts the
        // layer's normal, and its shadow darkens the ground beside it.
        var lip = vec4f(0.0);
        let edged = kind == KIND_TILED && layer.soft.y > 0.5 && !covers;
        if (edged) {
            let pixel = max(length(dx), length(dy));
            lip = edge_lip(layer, xz, pixel);
            weight0 = lip.x;
            plain = lip.x;
            g.ar = vec4f(g.ar.rgb * (1.0 - lip.w), g.ar.a);
        }
        if (kind == KIND_BASE || kind == KIND_TILED) {
            if (!covers && max(weight0, plain) <= 0.0) {
                continue;
            }
            let scale = layer.params.x * 0.08;
            let uv = xz * scale;
            var lar = sample_tile(layer.kind.y, 0u, uv, dx * scale, dy * scale);
            var lnh = sample_tile(layer.kind.z, 1u, uv, dx * scale, dy * scale);
            lar = vec4f(lar.rgb * layer.tint.rgb, lar.a);
            if (edged) {
                // The lip's slope bends the layer's own normal (x along world x, y along z).
                let n = normalize(vec3f((lnh.rgb * 2.0 - 1.0).xy - lip.yz, max(lnh.b * 2.0 - 1.0, 0.2)));
                lnh = vec4f(n * 0.5 + 0.5, lnh.a);
            }
            if (covers) {
                g.ar = lar;
                g.nh = lnh;
                g.om = vec2f(1.0, 0.0);
                g.painted = 0.0;
                g.cover = select(1.0, 0.0, kind == KIND_BASE);
                continue;
            }
            let blend = layer.params.y;
            let edge = layer.params.z;
            let breakup = layer.params.w;
            let weight = weight0;
            lar = vec4f(lar.rgb * mix(1.0, clamp((weight - 0.25) / 0.75, 0.0, 1.0), edge), lar.a);
            var k: f32;
            if (blend >= 0.0) {
                k = clamp(((lnh.a + 0.5) * weight - g.nh.a + 0.25) / max(blend, 0.00001), 0.0, 1.0);
            } else {
                k = clamp((1.0 - lnh.a) + (weight - (1.0 - lnh.a)) * (1.0 - blend), 0.0, 1.0);
            }
            if (breakup > 0.0) {
                k = density(weight, lnh.a, blend);
            }
            if (layer.soft.x > 0.0) {
                // A fading layer (D125 soft edges): where it is faint the whole layer, its
                // texture and relief, lies over what is under it at its weight, so its
                // pattern stays readable however faint; from about 40 % the height blend
                // takes over, breaking the dense middle up along the texture's height.
                k = mix(plain, k, smoothstep(0.4, 0.75, plain));
            }
            g.ar = mix(g.ar, lar, k);
            g.nh = mix(g.nh, vec4f(lnh.rgb, select(0.5, lnh.a, blend >= 0.0)), k);
            g.om = mix(g.om, vec2f(1.0, 0.0), k);
            g.painted = mix(g.painted, 0.0, k);
            g.cover = mix(g.cover, 1.0, k);
        } else if (kind == KIND_ATLAS) {
            let cols = layer.params.x;
            let rows = layer.params.y;
            let slot = u32(layer.params.z);
            let size = terrain.cells.z;
            let grid = (xz - terrain.cells.xy) / size;
            let cell_index = vec2i(floor(grid));
            let local = fract(grid);
            let in_grid = all(cell_index >= vec2i(0)) && all(cell_index < vec2i(terrain.counts.xy));
            var code = 0u;
            var full_tile = 0u;
            if (in_grid) {
                let data = textureLoad(atlas_cells, vec2u(cell_index), slot, 0);
                code = data.r;
                full_tile = data.g;
            }
            let corners = code & 15u;
            let full = (code & 16u) != 0u || corners == 15u || floor_slot;
            if (corners == 0u && weight0 <= 0.0 && !full) {
                continue;
            }
            var tile = full_tile;
            if (!full && corners != 0u) {
                tile = corner_tile(layer, corners);
            }
            let dims = vec2f(cols, rows);
            let image_cell = vec2f(f32(tile % u32(cols)), floor(f32(tile) / cols));
            let gdx = dx / size / dims;
            let gdy = dy / size / dims;
            let footprint = max(length(gdx * 1024.0), length(gdy * 1024.0));
            let inset = min(vec2f(max(0.5, ceil(footprint))) / 1024.0, 0.4 / dims);
            let uv = clamp((image_cell + local) / dims, image_cell / dims + inset, (image_cell + 1.0) / dims - inset);
            var lar = sample_tile(layer.kind.y, 0u, uv, gdx, gdy);
            lar = vec4f(lar.rgb * layer.tint.rgb, lar.a);
            let lnh = sample_tile(layer.kind.z, 1u, uv, gdx, gdy);
            let lom = occlusion_of(layer, uv, gdx, gdy);
            var alpha = lnh.a;
            if (full) {
                alpha = 1.0;
            } else if (corners == 0u) {
                alpha = weight0;
            }
            g.ar = mix(g.ar, lar, alpha);
            g.nh = mix(g.nh, vec4f(lnh.rgb, 0.5), alpha);
            g.om = mix(g.om, lom, alpha);
            g.painted = mix(g.painted, layer.tint.a, alpha);
            g.cover = mix(g.cover, 1.0, alpha);
        } else if (kind == KIND_CLIFF) {
            if (weight0 <= 0.0) {
                continue;
            }
            let alpha = weight0 * smoothstep(layer.params.x, layer.params.y, slope);
            if (alpha <= 0.0) {
                continue;
            }
            g = cliff_over(g, layer, world, base_normal, dx, dy, height_dx, height_dy, alpha);
        }
    }

    // The map's painted ground over every layer (premultiplied alpha), before lighting.
    if (terrain.overlay.z > 0.0) {
        let uv = (world.xz - terrain.overlay.xy) * terrain.overlay.zw;
        if (all(uv >= vec2f(0.0)) && all(uv <= vec2f(1.0))) {
            let o = textureSampleGrad(overlay_image, clamp_sampler, uv, dx * terrain.overlay.zw, dy * terrain.overlay.zw);
            g.ar = vec4f(o.rgb + g.ar.rgb * (1.0 - o.a), g.ar.a);
        }
    }

    // Under grass the ground takes its blades' colour, as far as the sward closes (grass.rs
    // `under`), and the sky reaches it less, so a sward reads as one carpet: lit in the
    // sun, deep in the shade.
    if (terrain.under.x != 0u) {
        let first = terrain.under.x - 1u;
        let share = textureSampleLevel(masks, clamp_sampler, mask_uv, first + 3u, 0.0).r;
        if (share > 0.0) {
            let c = vec3f(
                textureSampleLevel(masks, clamp_sampler, mask_uv, first, 0.0).r,
                textureSampleLevel(masks, clamp_sampler, mask_uv, first + 1u, 0.0).r,
                textureSampleLevel(masks, clamp_sampler, mask_uv, first + 2u, 0.0).r,
            );
            g.ar = vec4f(mix(g.ar.rgb, c * c, share), g.ar.a);
            g.om.x = g.om.x * mix(1.0, UNDER_GRASS_OCCLUSION, share);
        }
    }
    return g;
}

// The sheer ground behind a cliff kit's pieces: the share of a triangle's normal that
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
    // Behind a cliff kit's pieces the ground falls as one sheer sheet under the wall's top
    // (`behind_walls` in the generator), and the ground's texture would run stretched down
    // it. There it is the kit's rock deep in shadow, its texture laid across the sheet, so
    // whatever shows between two pieces reads as a crevice in the rock, never a flat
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

// --- Building foundations (D44, `terrain/foundations.rs`) -----------------------------

// The terrain surface as its triangles draw it (diagonal from (x + 1, z) to (x, z + 1)).
fn ground_height(xz: vec2f) -> f32 {
    let span = terrain.grid.y;
    let g = clamp(xz - terrain.grid.x, vec2f(0.0), vec2f(span));
    let cell = min(floor(g), vec2f(span - 1.0));
    let f = g - cell;
    let i = vec2u(cell);
    let b = height_at(i.x + 1u, i.y);
    let c = height_at(i.x, i.y + 1u);
    if (f.x + f.y <= 1.0) {
        let a = height_at(i.x, i.y);
        return a + (b - a) * f.x + (c - a) * f.y;
    }
    let d = height_at(i.x + 1u, i.y + 1u);
    return d + (c - d) * (1.0 - f.x) + (b - d) * (1.0 - f.y);
}

struct FoundationRecord {
    // centre x, z; half width, depth
    rect: vec4f,
    // x: base height
    base: vec4f,
}

@group(2) @binding(1) var<storage, read> foundations: array<FoundationRecord>;

// Must match `terrain/foundations.rs`.
const SIDE_SEGMENTS: u32 = 14u;
const CORNER_STEPS: u32 = 6u;
const SIDE_SPOKES: u32 = 20u;
const SPOKES: u32 = 80u;
const BANDS: u32 = 8u;
const BANK_VERTICES: u32 = 3840u;
const HALF_PI: f32 = 1.5707964;
const LIFT: f32 = 0.05;
const TOE_SINK: f32 = 0.02;
const MIN_BANK: f32 = 0.4;
const BATTER: f32 = 2.4;
const MAX_BANK: f32 = 5.0;
const CORNER_SHARE: f32 = 0.4;
const MAX_CORNER: f32 = 3.0;

// How the bank's width varies along the rim (`foundations::ragged`).
fn ragged(edge: vec2f, center: vec2f) -> f32 {
    let s = edge.x + edge.y;
    let phase = center.x * 0.37 + center.y * 0.61;
    return 1.0 + 0.2 * sin(0.45 * s + phase) + 0.1 * sin(1.1 * s + 1.7 * phase);
}

// The radius of the rim's rounded corners.
fn corner_radius(f: FoundationRecord) -> f32 {
    return min(CORNER_SHARE * min(f.rect.z, f.rect.w), MAX_CORNER);
}

struct Spoke {
    edge: vec2f,
    out: vec2f,
}

// Spoke `k` around the rim (the footprint with rounded corners): a point on it and the
// outward direction. Each side has its straight samples, then the corner's arc.
fn spoke(f: FoundationRecord, k: u32) -> Spoke {
    let side = (k / SIDE_SPOKES) % 4u;
    let j = k % SIDE_SPOKES;
    var corners = array<vec2f, 4>(vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0));
    let r = corner_radius(f);
    let inner = f.rect.zw - vec2f(r);
    let ca = f.rect.xy + corners[side] * inner;
    let cb = f.rect.xy + corners[(side + 1u) % 4u] * inner;
    var turn = (f32(side) - 1.0) * HALF_PI;
    var s: Spoke;
    if (j <= SIDE_SEGMENTS) {
        s.out = vec2f(cos(turn), sin(turn));
        s.edge = mix(ca, cb, f32(j) / f32(SIDE_SEGMENTS)) + s.out * r;
    } else {
        turn += HALF_PI * f32(j - SIDE_SEGMENTS) / f32(CORNER_STEPS);
        s.out = vec2f(cos(turn), sin(turn));
        s.edge = cb + s.out * r;
    }
    return s;
}

// The bank's width at a rim point.
fn bank_width(f: FoundationRecord, edge: vec2f) -> f32 {
    let drop = max(f.base.x - LIFT - ground_height(edge), 0.0);
    return clamp(max(MIN_BANK, drop * BATTER) * ragged(edge, f.rect.xy), MIN_BANK, MAX_BANK);
}

// A point of the pad or bank along spoke `s`: `u` < 0 lies on the pad, 0 is the rim, 1
// the toe, where the bank meets the ground tangentially.
fn bank_point(f: FoundationRecord, s: Spoke, width: f32, u: f32) -> vec3f {
    let top = f.base.x - LIFT;
    let p = s.edge + s.out * width * u;
    if (u <= 0.0) {
        return vec3f(p.x, top, p.y);
    }
    let t = smoothstep(0.0, 1.0, min(u, 1.0));
    return vec3f(p.x, mix(top, ground_height(p) - TOE_SINK, t), p.y);
}

struct FoundationVertex {
    world: vec3f,
    normal: vec3f,
    // 0 on the pad and at the rim, 1 at the toe
    toe: f32,
}

fn foundation_vertex(vid: u32, inst: u32) -> FoundationVertex {
    let f = foundations[inst];
    var v: FoundationVertex;
    if (vid >= BANK_VERTICES) {
        // The pad: a fan from the centre to the rim.
        let i = vid - BANK_VERTICES;
        let k = (i / 3u + select(0u, 1u, i % 3u == 2u)) % SPOKES;
        var p = f.rect.xy;
        if (i % 3u != 0u) {
            p = spoke(f, k).edge;
        }
        v.world = vec3f(p.x, f.base.x - LIFT, p.y);
        v.normal = vec3f(0.0, 1.0, 0.0);
        v.toe = 0.0;
        return v;
    }
    let quad = vid / 6u;
    var corners = array<vec2u, 6>(
        vec2u(0u, 0u), vec2u(0u, 1u), vec2u(1u, 0u),
        vec2u(1u, 0u), vec2u(0u, 1u), vec2u(1u, 1u),
    );
    let o = corners[vid % 6u];
    let k = (quad / BANDS + o.x) % SPOKES;
    let u = f32(quad % BANDS + o.y) / f32(BANDS);
    let s = spoke(f, k);
    let w = bank_width(f, s.edge);
    v.world = bank_point(f, s, w, u);
    v.toe = u;
    // Smooth normals: central differences across the rings (onto the pad at the rim, so
    // the shoulder is lit as the pad) and the neighbouring spokes.
    let du = 0.5 / f32(BANDS);
    let down = bank_point(f, s, w, u + du) - bank_point(f, s, w, u - du);
    let sa = spoke(f, (k + 1u) % SPOKES);
    let sb = spoke(f, (k + SPOKES - 1u) % SPOKES);
    var along = bank_point(f, sa, bank_width(f, sa.edge), u) - bank_point(f, sb, bank_width(f, sb.edge), u);
    if (dot(along.xz, along.xz) < 1e-6) {
        along = vec3f(-s.out.y, 0.0, s.out.x);
    }
    var n = normalize(cross(along, down));
    if (n.y < 0.0) {
        n = -n;
    }
    v.normal = n;
    return v;
}

struct FoundationOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) toe: f32,
}

@vertex
fn vs_foundation(@builtin(vertex_index) vid: u32, @builtin(instance_index) inst: u32) -> FoundationOut {
    let v = foundation_vertex(vid, inst);
    var out: FoundationOut;
    out.world = v.world;
    out.normal = v.normal;
    out.toe = v.toe;
    out.clip = frame.view_proj * vec4f(v.world, 1.0);
    return out;
}

@vertex
fn vs_foundation_shadow(@builtin(vertex_index) vid: u32, @builtin(instance_index) inst: u32) -> @builtin(position) vec4f {
    return frame.view_proj * vec4f(foundation_vertex(vid, inst).world, 1.0);
}

// The pad and the mound are the ground itself: the terrain's composite at the same place
// (its layers, world-space mapping and cliff rule exactly as the terrain's there), lit
// with the mound's normal, which turns into the terrain's towards the toe so the two
// meet without a seam.
@fragment
fn fs_foundation(in: FoundationOut) -> SceneOut {
    let world = in.world;
    let ground_normal = terrain_normal(world.xz);
    let dx = dpdx(world);
    let dy = dpdy(world);
    let g = ground_at(world, world.xz, ground_normal, dx.xz, dy.xz, dx.y, dy.y);
    let bank = normalize(in.normal);
    var n = normalize(mix(bank, ground_normal, smoothstep(0.55, 1.0, in.toe)));
    n = normalize(vec3f(n.x, max(n.y, 0.05), n.z));
    let tangent = 2.0 * (g.nh.rgb - 0.50196) * vec3f(1.0, 1.0, 0.55);
    var surface: Surface;
    surface.position = world;
    surface.normal = normalize(ground_basis(n) * tangent);
    surface.albedo = g.ar.rgb;
    surface.roughness = g.ar.a;
    surface.metalness = g.om.y;
    surface.occlusion = g.om.x;
    surface.backside = 0.0;
    surface.specular = 1.0 - g.painted;
    surface.model = LIGHT_STANDARD;
    let view = normalize(frame.eye.xyz - world);
    let color = surface_light(surface, view, in.clip.xy);
    return scene_out(vec4f(color, 1.0), world);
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

// --- Cliff kit rock (`terrain/rocks.rs`) ----------------------------------------------

struct RockInfo {
    // 1 / tile, 1 / band, roughness, paint depth
    params: vec4f,
    // the rock texture's albedo and normal layers in the tile arrays (NONE: no normal),
    // z unused, w 1 when the pieces carry their own colour
    tiles: vec4u,
    // the rock's top colour (linear) and how much of it its up-facing rock takes (0: a
    // little lighter than the rock itself)
    top: vec4f,
    // the faces' grade: a gain and a saturation on the rock's own colour
    grade: vec4f,
}

@group(2) @binding(2) var<uniform> rock: RockInfo;

// How far behind the cells' edge rock near the edge reads the plateau's ground (as a wall's
// top does): past the cell the wall crosses, whose low side is the ground at the wall's foot.
const ROCK_GROUND_SAMPLE: f32 = 1.1;
// How much lighter a kit's up-facing rock is than its faces where the kit names no top
// colour.
const ROCK_TOP_LIFT: f32 = 1.12;
// How up-facing kit rock (its lit normal's y) takes its top colour and the ground's paint:
// none below the first, all above the second, a little on the slopes between.
const ROCK_UP: vec2f = vec2f(0.35, 0.95);

struct RockOut {
    // invariant: the occlusion prepass and the forward pass place it exactly alike
    @builtin(position) @invariant clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    // Out over the drop (x, z), and metres behind the piece's lip.
    @location(2) out_behind: vec3f,
    @location(3) below: f32,
    @location(4) tint: vec3f,
    @location(5) uv: vec2f,
    @location(6) rough: f32,
    @location(7) @interpolate(flat) layers: u32,
    // A lip slab's ground line (D185, `RockEdge`): four points of the wall's curve, how far
    // out past it the ground's line lies at each, and the metres across which its top fades
    // from the ground to its stone (0: no slab).
    @location(8) @interpolate(flat) line0: vec4f,
    @location(9) @interpolate(flat) line1: vec4f,
    @location(10) @interpolate(flat) reach: vec4f,
    @location(11) @interpolate(flat) fade: f32,
}

// What an instance's `layers` says beside its three tile layers (`terrain/rocks.rs`).
const ROCK_TEXTURED: u32 = 0x1000000u;
const ROCK_NORMAL: u32 = 0x2000000u;
const ROCK_OCCLUSION: u32 = 0x4000000u;
const ROCK_ROUGHNESS: u32 = 0x8000000u;
const ROCK_FLIPPED: u32 = 0x10000000u;

// The kit's grade of its rock's own colour (`RockLook::face`): a gain and a saturation.
fn rock_grade(c: vec3f) -> vec3f {
    let gray = dot(c, vec3f(0.2126, 0.7152, 0.0722));
    return mix(vec3f(gray), c, rock.grade.y) * rock.grade.x;
}

// A piece instance's transform (rows of a 3×4) applied to a model point.
fn rock_place(p: vec3f, r0: vec4f, r1: vec4f, r2: vec4f) -> vec3f {
    let q = vec4f(p, 1.0);
    return vec3f(dot(r0, q), dot(r1, q), dot(r2, q));
}

// The wall's top surface under a lip slab at `x` (D185): its height there, and how it
// rises along x and z; from the four points of its curve (`line0`, `line1`) and the wall's
// top at each (`tops`), at the nearest point of the curve, so every slab of a wall lies on
// the one surface: level on a plateau, falling with a ramp's side.
fn slab_surface(x: vec2f, line0: vec4f, line1: vec4f, tops: vec4f) -> vec3f {
    let p = array<vec2f, 4>(line0.xy, line0.zw, line1.xy, line1.zw);
    let h = array<f32, 4>(tops.x, tops.y, tops.z, tops.w);
    var best = 1e9;
    var out = vec3f(h[0], 0.0, 0.0);
    for (var k = 0; k < 3; k++) {
        let ab = p[k + 1] - p[k];
        let len2 = max(dot(ab, ab), 1e-6);
        let raw = dot(x - p[k], ab) / len2;
        let t = clamp(raw, 0.0, 1.0);
        let d = length(x - (p[k] + ab * t));
        if (d < best) {
            best = d;
            let rise = ab * ((h[k + 1] - h[k]) / len2);
            // Past the first or last point the surface goes on as it falls there (a ramp's
            // foot keeps falling past its last point).
            let along = select(t, raw, (k == 0 && raw < 0.0) || (k == 2 && raw > 1.0));
            out = vec3f(mix(h[k], h[k + 1], along), rise.x, rise.y);
        }
    }
    return out;
}

// Where a rock kit's lip slab's vertex stands (D185; `params.w`, its fade, is set only for
// slabs), and whether it was planed: the upper half of the model lies flat on the wall's
// top `top` wherever it stood above it; the lower half keeps under that top, so the slab's
// underside never comes up into its top where the wall's top turns (a ramp's head or foot).
fn slab_planed(position: vec3f, height: f32, top: f32, params: vec4f) -> vec2f {
    if (params.w <= 0.0) {
        return vec2f(height, 0.0);
    }
    if (position.y * params.y > 0.5 * params.x) {
        return vec2f(min(height, top), select(0.0, 1.0, height > top));
    }
    return vec2f(min(height, top - SLAB_UNDER), 0.0);
}

// Metres a lip slab's underside keeps under the wall's top.
const SLAB_UNDER: f32 = 0.06;

@vertex
fn vs_rock(
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) tint: vec3f,
    @location(3) uv: vec2f,
    @location(4) r0: vec4f,
    @location(5) r1: vec4f,
    @location(6) r2: vec4f,
    @location(7) params: vec4f,
    @location(8) layers: u32,
    @location(9) line0: vec4f,
    @location(10) line1: vec4f,
    @location(11) reach: vec4f,
    @location(12) tops: vec4f,
) -> RockOut {
    var out: RockOut;
    var world = rock_place(position, r0, r1, r2);
    // A rock kit's lip slab (D185; `params.w`, its fade, set only for slabs) is planed just
    // under the wall's top: whatever of any model stands above lies flat there, facing up, so
    // the terrain is the ground up to its edge and the slab's top runs on past it.
    let surface = slab_surface(world.xz, line0, line1, tops);
    let laid = slab_planed(position, world.y, surface.x, params);
    world.y = laid.x;
    let planed = laid.y > 0.5;
    // Normals by the transform's cofactors (its inverse transpose, up to scale), turned
    // back where it turns the model inside out.
    let a = vec3f(r0.x, r1.x, r2.x);
    let b = vec3f(r0.y, r1.y, r2.y);
    let c = vec3f(r0.z, r1.z, r2.z);
    let side = select(1.0, -1.0, dot(a, cross(b, c)) < 0.0);
    out.world = world;
    out.normal = normalize(cross(b, c) * normal.x + cross(c, a) * normal.y + cross(a, b) * normal.z) * side;
    if (planed) {
        // The wall's top surface: level, or falling with a ramp's side.
        out.normal = normalize(vec3f(-surface.y, 1.0, -surface.z));
    }
    out.out_behind = vec3f(normalize(c.xz + vec2f(1e-6, 0.0)), -position.z);
    out.below = params.x - position.y * params.y;
    out.tint = tint;
    out.uv = uv;
    out.rough = params.z;
    out.layers = layers;
    out.line0 = line0;
    out.line1 = line1;
    out.reach = reach;
    out.fade = params.w;
    out.clip = frame.view_proj * vec4f(world, 1.0);
    return out;
}

struct RockShadowOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) @interpolate(flat) line0: vec4f,
    @location(2) @interpolate(flat) line1: vec4f,
    @location(3) @interpolate(flat) reach: vec4f,
    @location(4) @interpolate(flat) fade: f32,
}

@vertex
fn vs_rock_shadow(
    @location(0) position: vec3f,
    @location(4) r0: vec4f,
    @location(5) r1: vec4f,
    @location(6) r2: vec4f,
    @location(7) params: vec4f,
    @location(9) line0: vec4f,
    @location(10) line1: vec4f,
    @location(11) reach: vec4f,
    @location(12) tops: vec4f,
) -> RockShadowOut {
    var world = rock_place(position, r0, r1, r2);
    let top = slab_surface(world.xz, line0, line1, tops).x;
    world.y = slab_planed(position, world.y, top, params).x;
    var out: RockShadowOut;
    out.clip = frame.view_proj * vec4f(world, 1.0);
    out.world = world;
    out.line0 = line0;
    out.line1 = line1;
    out.reach = reach;
    out.fade = params.w;
    return out;
}

// A lip slab casts a shadow only where it reaches out past the wall's edge, over the drop:
// lying on the ground behind it, it would only shade itself and its neighbours.
@fragment
fn fs_rock_shadow(in: RockShadowOut) {
    if (in.fade > 0.0 && slab_cover(in.line0, in.line1, in.reach, in.fade, in.world).y < 0.0) {
        discard;
    }
    // Nor does a face rock from behind its wall's line.
    if (in.fade == 0.0 && face_hidden(in.line0, in.line1, in.world)) {
        discard;
    }
}

// A cliff kit's rock. A piece with baked textures is shaded from them as scenery rock is
// (`lib/material.wgsl`): base colour, normal map in the frame its coordinates span, the
// occlusion and roughness image. A piece without is its own colour with the kit's rock
// texture as grain, mapped by world height and triplanar across. Either way its flat top
// is the ground: the terrain's own material where it lies (`ground_at`, read behind the
// edge near the lip as a wall's top is), so the ground runs on over the rock, which shows
// only on a thin, frayed band along its lip, on its bevel and on its faces (D144).
// The rock's own surface (before its top's colour and the ground's paint), with what its
// shading goes on to need.
struct RockSurface {
    surface: Surface,
    detail: f32,
    inside: f32,
    dx: vec3f,
    dy: vec3f,
}

fn rock_surface(in: RockOut, facing: bool) -> RockSurface {
    let world = in.world;
    // A mirrored instance's triangles face the other way round.
    let front = facing != ((in.layers & ROCK_FLIPPED) != 0u);
    // An open shell's inside, seen through its open edge, shades as the side facing us.
    let geo = select(-1.0, 1.0, front) * normalize(in.normal);
    // Every derivative up here: which path a piece takes is not uniform over the screen.
    let dx = dpdx(world);
    let dy = dpdy(world);
    let uv_dx = dpdx(in.uv);
    let uv_dy = dpdy(in.uv);
    // An inside is a hollow: dark, as a crevice would be.
    let inside = select(0.35, 1.0, front);
    var surface: Surface;
    surface.position = world;
    surface.roughness = in.rough;
    surface.metalness = 0.0;
    surface.backside = 0.0;
    surface.specular = 1.0;
    surface.model = LIGHT_STANDARD;
    // The rock's own detail (its texture against its mean), which shows through the colours
    // laid over its top.
    var detail = 1.0;
    if ((in.layers & ROCK_TEXTURED) != 0u) {
        let texel = textureSampleGrad(albedo_tiles, tile_sampler, in.uv, in.layers & 0xffu, uv_dx, uv_dy).rgb;
        // Against its neighbourhood (a mip level of some 32 texels), not the whole image,
        // whose empty margins would darken the mean and light every top.
        let mean = textureSampleLevel(albedo_tiles, tile_sampler, in.uv, in.layers & 0xffu, 5.0).rgb;
        let luma = vec3f(0.2126, 0.7152, 0.0722);
        detail = clamp(dot(texel, luma) / max(dot(mean, luma), 0.01), 0.6, 1.4);
        var n = geo;
        if ((in.layers & ROCK_NORMAL) != 0u) {
            let normal_map = textureSampleGrad(normal_tiles, tile_sampler, in.uv, (in.layers >> 8u) & 0xffu, uv_dx, uv_dy).xyz * 2.0 - 1.0;
            // The cotangent frame of `shade_material`: red along −t, green along b.
            let dp2perp = cross(dy, geo);
            let dp1perp = cross(geo, dx);
            let t = dp2perp * uv_dx.x + dp1perp * uv_dy.x;
            let b = dp2perp * uv_dx.y + dp1perp * uv_dy.y;
            let inv = inverseSqrt(max(max(dot(t, t), dot(b, b)), 1e-12));
            n = normalize(mat3x3f(-t * inv, b * inv, geo) * normal_map);
        }
        var occlusion = 1.0;
        if ((in.layers & (ROCK_OCCLUSION | ROCK_ROUGHNESS)) != 0u) {
            let orm = textureSampleGrad(occlusion_tiles, tile_sampler, in.uv, (in.layers >> 16u) & 0xffu, uv_dx, uv_dy);
            if ((in.layers & ROCK_OCCLUSION) != 0u) {
                occlusion = orm.r;
            }
            if ((in.layers & ROCK_ROUGHNESS) != 0u) {
                surface.roughness = in.rough * orm.g;
            }
        }
        surface.normal = n;
        surface.albedo = rock_grade(in.tint * texel) * inside;
        surface.occlusion = occlusion * inside;
    } else {
        let side = select(vec2f(-1.0), vec2f(1.0), geo.xz >= vec2f(0.0));
        let blend_x = smoothstep(0.3, 0.7, abs(geo.x) / max(abs(geo.x) + abs(geo.z), 0.0001));
        let blend_y = smoothstep(0.55, 0.9, abs(geo.y));
        let across = rock.params.x;
        let band = rock.params.y;
        let uv_x = vec2f(-world.z * side.x * across, -world.y * band);
        let uv_z = vec2f(world.x * side.y * across, -world.y * band);
        let uv_y = world.xz * across;
        let dx_x = vec2f(-dx.z * side.x * across, -dx.y * band);
        let dy_x = vec2f(-dy.z * side.x * across, -dy.y * band);
        let dx_z = vec2f(dx.x * side.y * across, -dx.y * band);
        let dy_z = vec2f(dy.x * side.y * across, -dy.y * band);
        let ax = rock.tiles.x;
        let a_x = sample_tile(ax, 0u, uv_x, dx_x, dy_x);
        let a_z = sample_tile(ax, 0u, uv_z, dx_z, dy_z);
        let a_y = sample_tile(ax, 0u, uv_y, dx.xz * across, dy.xz * across);
        var n_x = vec3f(0.0, 0.0, 1.0);
        var n_z = vec3f(0.0, 0.0, 1.0);
        if (rock.tiles.y != NONE) {
            n_x = sample_tile(rock.tiles.y, 1u, uv_x, dx_x, dy_x).xyz * 2.0 - 1.0;
            n_z = sample_tile(rock.tiles.y, 1u, uv_z, dx_z, dy_z).xyz * 2.0 - 1.0;
        }
        // The rock is the pieces' own colour (albedo × baked occlusion, COLOR_0): shape
        // and shadow carry it. The rock texture adds only a fine, low-contrast grain
        // around its mean, and the height a faint, wide drift of colour; no bands. Pieces
        // without colour take the texture as it is.
        let texture = mix(mix(a_z, a_x, blend_x), a_y, blend_y).rgb;
        var albedo = texture;
        if (rock.tiles.w == 1u) {
            let mean = sample_tile(ax, 0u, uv_z, vec2f(64.0), vec2f(64.0)).rgb;
            let grain = dot(texture, vec3f(0.2126, 0.7152, 0.0722)) / max(dot(mean, vec3f(0.2126, 0.7152, 0.0722)), 0.01);
            let drift = 1.0 + 0.05 * sin(world.y * 0.35 + noise2(world.xz * 0.05) * 3.0);
            albedo = in.tint * mix(1.0, clamp(grain, 0.5, 1.6), 0.22) * drift;
        }
        // The images' across and up on each plane, added to the model's own normal.
        let on_x = vec3f(0.0, n_x.y, -n_x.x * side.x);
        let on_z = vec3f(n_z.x * side.y, n_z.y, 0.0);
        // Faint: the rock's grain, not its texture's bands.
        let n = normalize(geo + mix(on_z, on_x, blend_x) * (1.0 - blend_y) * select(0.5, 0.15, rock.tiles.w == 1u));
        // High and low read apart: the rock darkens down the drop, lit at the top.
        // Ledges facing up catch the light: warmer and brighter than the faces under them.
        let fall = mix(1.0, 0.72, smoothstep(0.6, 8.0, in.below)) * mix(1.0, 1.25, smoothstep(0.35, 0.8, geo.y));
        surface.normal = n;
        surface.albedo = rock_grade(albedo) * fall * inside;
        surface.occlusion = inside;
    }
    return RockSurface(surface, detail, inside, dx, dy);
}

// How much of a lip slab is the ground at `world` (D185): all of it on the ground's side of
// its line (the wall's curve, four points of it, moved out by `reach` there, back where it
// is negative), none past it, across `fade` metres centred on it.
// And how far past the wall's curve itself `world` lies (negative behind it, over the
// plateau's own ground).
fn slab_cover(line0: vec4f, line1: vec4f, reach: vec4f, fade: f32, world: vec3f) -> vec2f {
    let p = array<vec2f, 4>(line0.xy, line0.zw, line1.xy, line1.zw);
    let r = array<f32, 4>(reach.x, reach.y, reach.z, reach.w);
    let x = world.xz;
    var best = 1e9;
    var past = 0.0;
    var line = 0.0;
    for (var k = 0; k < 3; k++) {
        let ab = p[k + 1] - p[k];
        let t = clamp(dot(x - p[k], ab) / max(dot(ab, ab), 1e-6), 0.0, 1.0);
        let q = p[k] + ab * t;
        let d = length(x - q);
        if (d < best) {
            best = d;
            let n = normalize(vec2f(-ab.y, ab.x) + vec2f(1e-7, 0.0));
            line = select(-d, d, dot(x - q, n) >= 0.0);
            past = line - mix(r[k], r[k + 1], t);
        }
    }
    let half = max(fade, 0.01) * 0.5;
    return vec2f(1.0 - smoothstep(-half, half, past), line);
}

// Whether a rock kit's face rock is left out at `world` (D185): behind its wall's line (the
// four points it carries, when it carries any), on the ground's side, where it lies under
// the ground, so nothing of it ever shows through the plateau or a ramp.
fn face_hidden(line0: vec4f, line1: vec4f, world: vec3f) -> bool {
    if (distance(line0.xy, line1.zw) < 1e-3) {
        return false;
    }
    return slab_cover(line0, line1, vec4f(0.0), 1.0, world).y < -FACE_BEHIND;
}

// Metres behind its wall's line from which a face rock is left out.
const FACE_BEHIND: f32 = 0.05;

// Whether a lip slab is left out at `cover` (`slab_cover`): wholly the ground, over the
// plateau's own ground (past the wall's edge it is drawn, as the ground, over the drop).
fn slab_hidden(cover: vec2f) -> bool {
    return cover.x >= SLAB_HIDDEN && cover.y < -SLAB_EDGE;
}

// Where a lip slab is this much the ground it is not drawn: the ground under it shows.
const SLAB_HIDDEN: f32 = 0.995;
// Metres behind the wall's curve from which a lip slab may be left out (the wall's top
// reaches its edge there).
const SLAB_EDGE: f32 = 0.15;

@fragment
fn fs_rock(in: RockOut, @builtin(front_facing) facing: bool) -> SceneOut {
    let world = in.world;
    let own = rock_surface(in, facing);
    var surface = own.surface;
    let detail = own.detail;
    let inside = own.inside;
    let dx = own.dx;
    let dy = own.dy;
    // Colour only, in three layers, the rock's own shape, maps and light kept under them
    // (D144): the rock; over its up-facing facets the kit's lighter top colour; over that
    // the ground painted there (any layer over the base ground), its colour from above,
    // by how much it covers, so its soft edge crosses the pieces as one line.
    var up = smoothstep(ROCK_UP.x, ROCK_UP.y, surface.normal.y);
    let view = normalize(frame.eye.xyz - world);
    if (rock.tiles.z == 2u && face_hidden(in.line0, in.line1, world)) {
        discard;
    }
    if (terrain.under.z != 0u) {
        // The debug mesh view: lip slabs red (where they are drawn), the rest blue.
        let slab_view = rock.tiles.z == 1u;
        if (slab_view && slab_hidden(slab_cover(in.line0, in.line1, in.reach, in.fade, world))) {
            discard;
        }
        surface.albedo = select(vec3f(0.2, 0.3, 0.9), vec3f(0.9, 0.2, 0.15), slab_view);
        return scene_out(vec4f(surface_light(surface, view, in.clip.xy), 1.0), world);
    }
    // A rock kit's lip slabs (`RockTops::Ground`): the ground over them up to their ground's
    // line (the wall's curve, out or back by the lip's jut), fading to their own stone
    // across `edge.w` metres centred on it. On the ground's side all of a slab is the
    // ground, its rounded rims too, so no outline shows.
    let slab = rock.tiles.z == 1u;
    var reach = 1.0;
    if (slab) {
        let cover = slab_cover(in.line0, in.line1, in.reach, in.fade, world);
        if (slab_hidden(cover)) {
            discard;
        }
        reach = cover.x;
        up = max(up, reach);
    }
    // A rock kit's face rocks and rubble (D185, `RockTops::Bare`) keep their own stone.
    if (up <= 0.0 || rock.tiles.z == 2u) {
        return scene_out(vec4f(surface_light(surface, view, in.clip.xy), 1.0), world);
    }
    // A kit of pieces: its top colour, then any ground layer painted there.
    if (!slab) {
        let top = select(surface.albedo * ROCK_TOP_LIFT, rock.top.rgb * detail * inside, rock.top.w > 0.0);
        surface.albedo = mix(surface.albedo, top, up * select(1.0, rock.top.w, rock.top.w > 0.0));
    }
    let behind = in.out_behind.z;
    // Near the lip the ground is read behind the cell the wall crosses.
    // (A lip slab's top: the ground right under it, as the ground beside it reads it.)
    let at = select(world.xz - in.out_behind.xy * max(ROCK_GROUND_SAMPLE - behind, 0.0), world.xz, slab);
    let vertical = vec3f(0.0, 1.0, 0.0);
    // A lip slab's top is lit as the ground under it (a ramp's side pitched as the ramp).
    let base = select(vertical, terrain_normal(world.xz), slab);
    let g = ground_at(world, at, base, dx.xz, dy.xz, dx.y, dy.y);
    let paint = select(g.cover, 1.0, slab) * up * reach;
    surface.albedo = mix(surface.albedo, g.ar.rgb * detail * inside, paint);
    surface.roughness = mix(surface.roughness, g.ar.a, paint);
    // An up-facing top is lit as the terrain beside it is, its normals turning to
    // the ground's where the ground is painted over it, its own hollows kept; the faces
    // keep the rock's light. A painted top differs from the floor only by its cracks.
    var ground = surface;
    let tangent = 2.0 * (g.nh.rgb - 0.50196) * vec3f(1.0, 1.0, 0.55);
    let ground_normal = normalize(ground_basis(base) * tangent);
    // A lip slab's top is lit as the ground itself, none of its own tilt or relief kept.
    let painted_normal = select(normalize(ground_normal + (surface.normal - vertical)), ground_normal, slab);
    ground.normal = normalize(mix(surface.normal, painted_normal, paint));
    ground.metalness = g.om.y * paint;
    // A slab's own baked hollows go where the ground covers it; a piece's stay under it.
    ground.occlusion = select(surface.occlusion * mix(1.0, g.om.x, paint), mix(surface.occlusion, g.om.x, paint), slab);
    ground.specular = mix(1.0, 1.0 - g.painted, paint);
    ground.model = LIGHT_STANDARD;
    var color = surface_light(ground, view, in.clip.xy);
    if (up < 1.0) {
        color = mix(surface_light(surface, view, in.clip.xy), color, up);
    }
    return scene_out(vec4f(color, 1.0), world);
}

// Into the occlusion prepass (occlusion.rs): the rock's own normal and the view depth.
// A lip slab on the ground's side is the ground there: not drawn, or flat, so no rim shows.
@fragment
fn fs_rock_occlusion(in: RockOut, @builtin(front_facing) facing: bool) -> OcclusionOut {
    var normal = rock_surface(in, facing).surface.normal;
    if (rock.tiles.z == 2u && face_hidden(in.line0, in.line1, in.world)) {
        discard;
    }
    if (rock.tiles.z == 1u) {
        let cover = slab_cover(in.line0, in.line1, in.reach, in.fade, in.world);
        if (slab_hidden(cover)) {
            discard;
        }
        normal = normalize(mix(normal, vec3f(0.0, 1.0, 0.0), cover.x));
    }
    return occlusion_out(normal, in.world);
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
