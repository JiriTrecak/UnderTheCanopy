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
    // tiled: fade (metres, the mask carries it), 0, 0, 0
    soft: vec4f,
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
    layers: array<Layer, 32>,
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
    @builtin(position) clip: vec4f,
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

        if (kind == KIND_BASE || kind == KIND_TILED) {
            if (!covers && max(weight0, plain) <= 0.0) {
                continue;
            }
            let scale = layer.params.x * 0.08;
            let uv = xz * scale;
            var lar = sample_tile(layer.kind.y, 0u, uv, dx * scale, dy * scale);
            let lnh = sample_tile(layer.kind.z, 1u, uv, dx * scale, dy * scale);
            lar = vec4f(lar.rgb * layer.tint.rgb, lar.a);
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
// and how dark the kit's rock is there.
const BACKING_SLOPE: vec2f = vec2f(0.4, 0.5);
const BACKING_SHADE: f32 = 0.3;

@fragment
fn fs_main(in: VsOut) -> SceneOut {
    let frag = in.clip;
    let world = in.world;
    let base_normal = terrain_normal(world.xz);
    let g = ground_at(world, world.xz, base_normal, dpdx(world.xz), dpdy(world.xz), dpdx(world.y), dpdy(world.y));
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
    surface.model = LIGHT_GROUND;
    // Behind a cliff kit's pieces the ground falls as one sheer sheet under the wall's top
    // (`behind_walls` in the generator), and the ground's texture would run stretched down
    // it. There it is the kit's rock in shadow (its texture's mean, darkened), so whatever
    // shows between two pieces reads as a crevice. The sheet is told by the triangle's own
    // slope: no sculpted ground is that steep.
    let face = cross(dpdx(world), dpdy(world));
    let backing = (1.0 - smoothstep(BACKING_SLOPE.x, BACKING_SLOPE.y, abs(face.y) / max(length(face), 1e-9)))
        * select(0.0, 1.0, terrain.counts.w != 0u);
    if (backing > 0.0) {
        let rock = textureSampleLevel(albedo_tiles, tile_sampler, vec2f(0.5), max(terrain.counts.w, 1u) - 1u, 16.0).rgb;
        let out = normalize(face) * select(-1.0, 1.0, face.y >= 0.0);
        surface.normal = normalize(mix(surface.normal, out, backing));
        surface.albedo = mix(surface.albedo, rock * BACKING_SHADE, backing);
        surface.roughness = mix(surface.roughness, 1.0, backing);
        surface.metalness = surface.metalness * (1.0 - backing);
        surface.occlusion = mix(surface.occlusion, BACKING_SHADE, backing);
        surface.specular = surface.specular * (1.0 - backing);
    }
    let view = normalize(frame.eye.xyz - world);
    // A void draws no ground: only its abyss.
    let color = mix(surface_light(surface, view, frag.xy), frame.abyss.rgb, void_ground(world));
    return scene_out(vec4f(color, 1.0), world);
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
    surface.model = LIGHT_GROUND;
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
// mapped where it lies, lit as the top itself lies (flat on a plateau, where the ground
// under it sinks towards the drop, D125; pitched along a ramp's side), so the ground runs
// to the wall's edge without a seam.
@fragment
fn fs_cap(in: CapOut) -> SceneOut {
    let world = in.world;
    let dx = dpdx(world);
    let dy = dpdy(world);
    let across = cross(dx, dy);
    var ground_normal = vec3f(0.0, 1.0, 0.0);
    if dot(across, across) > 0.0 {
        ground_normal = normalize(across * sign(across.y + 1e-12));
    }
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
    surface.model = LIGHT_GROUND;
    let view = normalize(frame.eye.xyz - world);
    let color = surface_light(surface, view, in.clip.xy);
    return scene_out(vec4f(color, 1.0), world);
}

// --- Cliff kit rock (`terrain/rocks.rs`) ----------------------------------------------

struct RockInfo {
    // 1 / tile, 1 / band, roughness, paint depth
    params: vec4f,
    // the rock texture's albedo and normal layers in the tile arrays (NONE: no normal),
    // the frost share's bits, 1 when the pieces carry their own colour
    tiles: vec4u,
}

@group(2) @binding(2) var<uniform> rock: RockInfo;

// The most of the plateau's ground a plate's back takes: dust, never a cover.
const PLATE_DUST: f32 = 0.45;
// How up-facing kit rock must be for the ground painted under it to run over it: none
// below the first, all above the second (normal's y).
const OVER_FLAT: vec2f = vec2f(0.8, 0.95);

// How much longer a plain face's texture runs down the face than across it.
const SHEET_DRAW: f32 = 0.15;
// How much lighter a plain face is than the pieces' mean colour, which carries their baked
// hollows.
const SHEET_LIFT: f32 = 3.4;

struct RockOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) at: vec2f,
    @location(3) below: f32,
    @location(4) occlusion: f32,
    @location(5) tint: vec3f,
    @location(6) uv: vec2f,
    @location(7) rough: f32,
    @location(8) dust: f32,
    @location(9) @interpolate(flat) layers: u32,
}

// What a rock vertex's `layers` says beside its three tile layers (`terrain/rocks.rs`).
const ROCK_TEXTURED: u32 = 0x1000000u;
const ROCK_NORMAL: u32 = 0x2000000u;
const ROCK_OCCLUSION: u32 = 0x4000000u;
const ROCK_ROUGHNESS: u32 = 0x8000000u;
const ROCK_PLATE: u32 = 0x10000000u;
const ROCK_SHEET: u32 = 0x20000000u;

@vertex
fn vs_rock(
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) at: vec2f,
    @location(3) below: f32,
    @location(4) occlusion: f32,
    @location(5) tint: vec3f,
    @location(6) uv: vec2f,
    @location(7) rough: f32,
    @location(8) dust: f32,
    @location(9) layers: u32,
) -> RockOut {
    var out: RockOut;
    out.world = position;
    out.normal = normal;
    out.at = at;
    out.below = below;
    out.occlusion = occlusion;
    out.tint = tint;
    out.uv = uv;
    out.rough = rough;
    out.dust = dust;
    out.layers = layers;
    out.clip = frame.view_proj * vec4f(position, 1.0);
    return out;
}

@vertex
fn vs_rock_shadow(
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) at: vec2f,
    @location(3) below: f32,
    @location(4) occlusion: f32,
) -> @builtin(position) vec4f {
    return frame.view_proj * vec4f(position, 1.0);
}

// A cliff kit's rock. A piece with baked textures is shaded from them as scenery rock is
// (`lib/material.wgsl`): base colour, normal map in the frame its coordinates span, the
// occlusion and roughness image. A piece without is its own colour with the kit's rock
// texture as grain, mapped by world height and triplanar across. Either way rock near the
// wall's top takes the plateau's ground, read behind the edge as a wall's top is
// (`fs_cap`): its paint over the lip of a piece whose top is ground, a faint dusting on
// the back of a plate.
@fragment
fn fs_rock(in: RockOut, @builtin(front_facing) front: bool) -> SceneOut {
    let world = in.world;
    // An open shell's inside, seen through its open edge, shades as the side facing us.
    let geo = select(-1.0, 1.0, front) * normalize(in.normal);
    // Every derivative up here: which path a piece takes is not uniform over the screen.
    let dx = dpdx(world);
    let dy = dpdy(world);
    let uv_dx = dpdx(in.uv);
    let uv_dy = dpdy(in.uv);
    // An inside is a hollow: dark, as a crevice would be.
    let inside = select(0.35, 1.0, front);
    let frost = frost_amount() * bitcast<f32>(rock.tiles.z);
    var surface: Surface;
    surface.position = world;
    surface.roughness = in.rough;
    surface.metalness = 0.0;
    surface.backside = 0.0;
    surface.specular = 1.0;
    surface.model = LIGHT_STANDARD;
    if ((in.layers & ROCK_TEXTURED) != 0u) {
        let texel = textureSampleGrad(albedo_tiles, tile_sampler, in.uv, in.layers & 0xffu, uv_dx, uv_dy).rgb;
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
        surface.albedo = frosted(in.tint * texel, n, world, frost) * inside;
        surface.occlusion = occlusion * inside;
    } else {
        let side = select(vec2f(-1.0), vec2f(1.0), geo.xz >= vec2f(0.0));
        let blend_x = smoothstep(0.3, 0.7, abs(geo.x) / max(abs(geo.x) + abs(geo.z), 0.0001));
        let blend_y = smoothstep(0.55, 0.9, abs(geo.y));
        let across = rock.params.x;
        let band = rock.params.y;
        var uv_x = vec2f(-world.z * side.x * across, -world.y * band);
        var uv_z = vec2f(world.x * side.y * across, -world.y * band);
        let uv_y = world.xz * across;
        var dx_x = vec2f(-dx.z * side.x * across, -dx.y * band);
        var dy_x = vec2f(-dy.z * side.x * across, -dy.y * band);
        var dx_z = vec2f(dx.x * side.y * across, -dx.y * band);
        var dy_z = vec2f(dy.x * side.y * across, -dy.y * band);
        // A tall wall's plain face: the texture stood on end and drawn out down the
        // face, wandering as it falls, so its strata are streaks and never courses.
        let sheet = (in.layers & ROCK_SHEET) != 0u;
        if (sheet) {
            let wander = 0.6 * noise2(vec2f(world.y * 0.19, (world.x - world.z) * 0.11));
            uv_x = vec2f(uv_x.y * SHEET_DRAW, uv_x.x + wander);
            uv_z = vec2f(uv_z.y * SHEET_DRAW, uv_z.x + wander);
            dx_x = vec2f(dx_x.y * SHEET_DRAW, dx_x.x);
            dy_x = vec2f(dy_x.y * SHEET_DRAW, dy_x.x);
            dx_z = vec2f(dx_z.y * SHEET_DRAW, dx_z.x);
            dy_z = vec2f(dy_z.y * SHEET_DRAW, dy_z.x);
        }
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
        if (sheet) {
            // The pieces' faces' colour (`tint`; white: the texture's own) with the
            // texture's grain at half strength, under broad streaks and blotches of value.
            let mean = sample_tile(ax, 0u, uv_z, vec2f(64.0), vec2f(64.0)).rgb;
            let grain = dot(texture, vec3f(0.2126, 0.7152, 0.0722)) / max(dot(mean, vec3f(0.2126, 0.7152, 0.0722)), 0.01);
            // The pieces' colours carry their baked hollows; a sheet's hollows are its own.
            let base = select(in.tint * SHEET_LIFT, mean, all(in.tint > vec3f(0.99)));
            let streak = noise2(vec2f((world.x + 0.7 * world.z) * 0.55, world.y * 0.07));
            let blotch = noise2(vec2f((0.7 * world.x - world.z) * 0.06, world.y * 0.045) + vec2f(17.0, 5.0));
            albedo = base * mix(1.0, clamp(grain, 0.4, 1.8), 0.2) * mix(0.74, 1.1, streak) * mix(0.8, 1.1, blotch);
        } else if (rock.tiles.w == 1u) {
            let mean = sample_tile(ax, 0u, uv_z, vec2f(64.0), vec2f(64.0)).rgb;
            let grain = dot(texture, vec3f(0.2126, 0.7152, 0.0722)) / max(dot(mean, vec3f(0.2126, 0.7152, 0.0722)), 0.01);
            let drift = 1.0 + 0.05 * sin(world.y * 0.35 + noise2(world.xz * 0.05) * 3.0);
            albedo = in.tint * mix(1.0, clamp(grain, 0.5, 1.6), 0.22) * drift;
        }
        // The images' across and up on each plane, added to the model's own normal.
        var on_x = vec3f(0.0, n_x.y, -n_x.x * side.x);
        var on_z = vec3f(n_z.x * side.y, n_z.y, 0.0);
        if (sheet) {
            on_x = vec3f(0.0, -n_x.x, n_x.y * side.x);
            on_z = vec3f(-n_z.y * side.y, -n_z.x, 0.0);
        }
        // Faint: the rock's grain, not its texture's bands.
        let n = normalize(geo + mix(on_z, on_x, blend_x) * (1.0 - blend_y) * select(0.5, 0.15, rock.tiles.w == 1u && !sheet));
        // High and low read apart: the rock darkens down the drop, lit at the top.
        // Ledges facing up catch the light: warmer and brighter than the faces under them.
        let fall = mix(1.0, select(0.72, 0.92, sheet), smoothstep(0.6, 8.0, in.below)) * mix(1.0, 1.25, smoothstep(0.35, 0.8, geo.y));
        surface.normal = n;
        surface.albedo = frosted(albedo, n, world, frost) * mix(0.45, 1.0, in.occlusion) * fall * inside;
        surface.occlusion = in.occlusion * inside;
    }
    // The plateau's ground on its up-facing rock near the top.
    // Its edge frays with noise, so the paint ends in an irregular line, not a band.
    let fray = noise2(world.xz * 1.7) - 0.5;
    let fray_fine = noise2(world.xz * 5.3 + vec2f(3.1, 7.7)) - 0.5;
    let facing_up = smoothstep(0.2, 0.6, geo.y + 0.3 * fray_fine);
    var paint = 0.0;
    if ((in.layers & ROCK_PLATE) != 0u) {
        // A plate is rock to its back, where the ground ends on it as dust: thin, held
        // by its hollows and cracks and shed by whatever stands higher.
        let reach = clamp(in.dust * (1.0 + 1.2 * fray) + 0.5 * fray_fine * in.dust, 0.0, 1.0);
        let settled = 1.0 - smoothstep(0.0, 0.16, -in.below + 0.05 * fray);
        let cracks = 1.0 - surface.occlusion;
        paint = PLATE_DUST * reach * facing_up * clamp(0.35 + 0.65 * settled + cracks, 0.0, 1.0);
    } else {
        let depth = max(rock.params.w, 0.01);
        let reach = depth * (1.0 + 0.9 * fray + 0.35 * fray_fine);
        // A top standing proud of the plateau is rock: the sand thins onto it.
        let proud = smoothstep(0.02, 0.14, -in.below + 0.06 * fray);
        paint = facing_up * (1.0 - smoothstep(reach * 0.6, reach, in.below)) * (1.0 - proud);
    }
    // Painting over the edge: where the cells under the rock are painted (any layer over
    // the biome's base ground), that ground runs over its flat top, as the terrain draws
    // it there, fading over the bevel with a frayed edge and never on a face, so the rim
    // still reads; unpainted cells leave the rock bare.
    let up = vec3f(0.0, 1.0, 0.0);
    var g: Ground;
    if (facing_up > 0.0) {
        g = ground_at(world, in.at, up, dx.xz, dy.xz, dx.y, dy.y);
        let flat = smoothstep(OVER_FLAT.x, OVER_FLAT.y, geo.y + 0.15 * fray + 0.08 * fray_fine);
        paint = max(paint, g.cover * flat);
    }
    if (paint > 0.0) {
        let tangent = 2.0 * (g.nh.rgb - 0.50196) * vec3f(1.0, 1.0, 0.55);
        let ground_normal = normalize(ground_basis(up) * tangent);
        // Tilted with the rock where it rounds over the lip.
        let tilted = normalize(ground_normal + (geo - up));
        surface.albedo = mix(surface.albedo, g.ar.rgb, paint);
        surface.normal = normalize(mix(surface.normal, tilted, paint));
        surface.roughness = mix(surface.roughness, g.ar.a, paint);
        surface.metalness = g.om.y * paint;
        surface.occlusion = mix(surface.occlusion, g.om.x, paint);
        surface.specular = mix(1.0, 1.0 - g.painted, paint);
        if (paint > 0.5) {
            surface.model = LIGHT_GROUND;
        }
    }
    let view = normalize(frame.eye.xyz - world);
    let color = surface_light(surface, view, in.clip.xy);
    return scene_out(vec4f(color, 1.0), world);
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
