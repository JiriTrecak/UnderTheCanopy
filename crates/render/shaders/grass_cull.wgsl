// Grass blades of the patches in view (terrain/grass.rs): one workgroup per 8 × 8-cell
// patch, one thread per cell. Each cell places its candidates where a hash of the cell and
// the candidate's number puts them, keeps those its painted grass holds, thins them with
// distance (the last ones first, so nothing pops) and appends the blades in view, each
// with the ground's colour at its root, to the list the forward pass draws.
//
// Edges are organic: a candidate reads its kind a little away from where it stands (a
// smooth noise and its own jitter), and the grass thins and shortens over about a cell
// where painted cells meet unpainted ones.

struct Kind {
    // height min, height max, width, density
    size: vec4f,
    // linear colour, root share
    color: vec4f,
    // linear tip colour, variation
    tip: vec4f,
    // lean, wind, clump, mix share
    motion: vec4f,
    // mix kind (0 none), 0, 0, 0
    extra: vec4u,
}

struct Params {
    planes: array<vec4f, 6>,
    // xyz: the eye; w: blades the list holds
    eye: vec4f,
    // x: distance the grass starts thinning, y: where none is left, z: pixels per metre
    // at one metre, w: the quality's density
    lod: vec4f,
    // x: world x and z of vertex 0, y: cells per side, z: kinds, w: 0
    grid: vec4f,
    // x: patches in view
    counts: vec4u,
}

struct Blade {
    root: vec3f,
    // the ground's colour at the root (sqrt-encoded rgb, 8 bits each)
    color: u32,
    // the direction the blade leans, radians
    angle: f32,
    height: f32,
    width: f32,
    // kind (8 bits), brightness (8 bits), sway phase (16 bits)
    info: u32,
}

const PATCH: u32 = 8u;
const FLAT: u32 = 0x80u;
const KIND_MASK: u32 = 0x0fu;
// Blade width never under this share of a pixel (thin blades shimmer away).
const MIN_PIXELS: f32 = 0.7;
// Cells away a blade may read its kind (grass.rs `REACH`).
const REACH: i32 = 2;

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<uniform> kinds: array<Kind, 15>;
@group(0) @binding(2) var cells: texture_2d<u32>;
@group(0) @binding(3) var heights: texture_2d<f32>;
@group(0) @binding(4) var ground_color: texture_2d<f32>;
@group(0) @binding(5) var linear_sampler: sampler;
@group(0) @binding(6) var<storage, read> patches: array<u32>;
@group(0) @binding(7) var<storage, read_write> blades: array<Blade>;
// draw arguments (vertex count, instances, first vertex, first instance), then the count
@group(0) @binding(8) var<storage, read_write> args: array<atomic<u32>, 8>;
// the grass's share per vertex (grass.rs `GrassDesc::weight`)
@group(0) @binding(9) var share_map: texture_2d<f32>;

fn pcg(v: u32) -> u32 {
    let state = v * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

fn next(seed: ptr<function, u32>) -> f32 {
    *seed = pcg(*seed);
    return f32(*seed >> 8u) / 16777216.0;
}

fn lattice(i: vec2i) -> f32 {
    return f32(pcg(u32(i.x) * 1597334677u ^ pcg(u32(i.y))) >> 8u) / 16777216.0;
}

fn value_noise(p: vec2f) -> f32 {
    let i = vec2i(floor(p));
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    let a = lattice(i);
    let b = lattice(i + vec2i(1, 0));
    let c = lattice(i + vec2i(0, 1));
    let d = lattice(i + vec2i(1, 1));
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}

fn cell_at(c: vec2i) -> u32 {
    let last = i32(params.grid.y) - 1;
    return textureLoad(cells, clamp(c, vec2i(0), vec2i(last)), 0).r;
}

fn kind_at(xz: vec2f) -> u32 {
    return cell_at(vec2i(floor(xz - params.grid.x))) & KIND_MASK;
}

fn height_at(v: vec2i) -> f32 {
    let last = i32(params.grid.y);
    return textureLoad(heights, clamp(v, vec2i(0), vec2i(last)), 0).r;
}

// The grass's share at `xz`, between its vertices.
fn share(xz: vec2f) -> f32 {
    let uv = (xz - params.grid.x + 0.5) / (params.grid.y + 1.0);
    return textureSampleLevel(share_map, linear_sampler, uv, 0.0).r;
}

// The ground the grass stands on: the terrain's own triangles (split from (x + 1, z) to
// (x, z + 1)), but flat at its highest corner where a wall's top covers the cell.
fn ground_height(xz: vec2f) -> f32 {
    let g = xz - params.grid.x;
    let cell = vec2i(floor(g));
    let f = g - floor(g);
    let a = height_at(cell);
    let b = height_at(cell + vec2i(1, 0));
    let c = height_at(cell + vec2i(0, 1));
    let d = height_at(cell + vec2i(1, 1));
    if ((cell_at(cell) & FLAT) != 0u) {
        return max(max(a, b), max(c, d));
    }
    if (f.x + f.y <= 1.0) {
        return a + (b - a) * f.x + (c - a) * f.y;
    }
    return d + (c - d) * (1.0 - f.x) + (b - d) * (1.0 - f.y);
}

fn in_view(center: vec3f, radius: f32) -> bool {
    for (var i = 0u; i < 6u; i++) {
        let p = params.planes[i];
        if (dot(p.xyz, center) + p.w < -radius) {
            return false;
        }
    }
    return true;
}

// How `cell_blades` finds where its blades go.
// Each tuft takes its room from the list's count as it comes (the order varies by run).
const APPEND: u32 = 0u;
// Nothing is written: only the blades the cell would place are counted.
const COUNT: u32 = 1u;
// The cell's blades go one after another from `base`.
const AT_BASE: u32 = 2u;

@compute @workgroup_size(8, 8)
fn place(@builtin(workgroup_id) group: vec3u, @builtin(local_invocation_id) local: vec3u) {
    cell_blades(group.x, local.xy, APPEND, 0u);
}

var<workgroup> cell_counts: array<u32, 64>;
var<workgroup> patch_base: u32;

// `place` with the blades in the same order on every run (repeatable captures; slower): one
// workgroup takes the patches in turn, counts each cell's blades, and gives each cell its
// room after the cells before it.
@compute @workgroup_size(8, 8)
fn place_ordered(@builtin(local_invocation_index) lane: u32, @builtin(local_invocation_id) local: vec3u) {
    for (var group = 0u; group < params.counts.x; group++) {
        cell_counts[lane] = cell_blades(group, local.xy, COUNT, 0u);
        workgroupBarrier();
        if (lane == 0u) {
            var total = 0u;
            for (var i = 0u; i < 64u; i++) {
                let n = cell_counts[i];
                cell_counts[i] = total;
                total += n;
            }
            patch_base = atomicAdd(&args[4], total);
        }
        workgroupBarrier();
        cell_blades(group, local.xy, AT_BASE, patch_base + cell_counts[lane]);
        workgroupBarrier();
    }
}

// Places the blades of cell `local` of patch `group` (see `APPEND`, `COUNT`, `AT_BASE`);
// returns how many it placed or would place.
fn cell_blades(group: u32, local: vec2u, mode: u32, base: u32) -> u32 {
    var placed = 0u;
    if (group >= params.counts.x) {
        return placed;
    }
    let packed = patches[group];
    let cell = vec2i(vec2u(packed & 0xffffu, packed >> 16u) * PATCH + local);
    if (cell.x >= i32(params.grid.y) || cell.y >= i32(params.grid.y)) {
        return placed;
    }
    // The kind with the most tufts that may reach the cell sets its candidates.
    var most = 0.0;
    for (var dz = -REACH; dz <= REACH; dz++) {
        for (var dx = -REACH; dx <= REACH; dx++) {
            let k = cell_at(cell + vec2i(dx, dz)) & KIND_MASK;
            if (k != 0u) {
                most = max(most, tufts_per_metre(kinds[k - 1u]));
            }
        }
    }
    if (most <= 0.0) {
        return placed;
    }
    let origin = params.grid.x;
    let corner = vec2f(cell) + origin;
    let centre = vec3f(corner.x + 0.5, height_at(cell), corner.y + 0.5);
    // Thinned with distance: the first candidates stay longest.
    let distance = length(centre - params.eye.xyz);
    let keep = (1.0 - smoothstep(params.lod.x, params.lod.y, distance)) * params.lod.w;
    let wanted = most * keep;
    let count = u32(ceil(wanted));
    let last_share = wanted - floor(wanted);
    let pixels_per_metre = params.lod.z / max(distance, 1.0);
    let capacity = u32(params.eye.w);
    for (var i = 0u; i < count; i++) {
        var seed = pcg(u32(cell.x) ^ pcg(u32(cell.y) ^ pcg(i * 0x9e3779b9u)));
        // A tuft anywhere in the cell.
        let at = corner + vec2f(next(&seed), next(&seed));
        // Its kind and share, read a little away: a broad wander (edges meander over a few
        // metres), a finer one and the tuft's own jitter.
        let broad = vec2f(value_noise(at * 0.42), value_noise(at * 0.42 + vec2f(17.3, 5.1))) - 0.5;
        let fine = vec2f(value_noise(at * 1.7 + vec2f(3.1, 8.4)), value_noise(at * 1.7 + vec2f(11.9, 2.6))) - 0.5;
        let jitter = vec2f(next(&seed), next(&seed)) - 0.5;
        let read_at = at + broad * 2.6 + fine * 0.8;
        var k = kind_at(read_at + jitter * 0.5);
        let density_roll = next(&seed);
        let fringe_roll = next(&seed);
        let mix_roll = next(&seed);
        let tone = next(&seed);
        if (k == 0u) {
            continue;
        }
        var kind = kinds[k - 1u];
        if (density_roll * most >= tufts_per_metre(kind)) {
            continue;
        }
        // Thinner and shorter as its share fades towards an edge, unevenly, and in big
        // soft patches across a field.
        let fringe = clamp(share(read_at) + (value_noise(at * 0.9 + vec2f(7.7, 3.3)) - 0.5) * 0.3, 0.0, 1.0);
        let patchy = mix(0.55, 1.0, smoothstep(0.2, 0.75, value_noise(at * 0.16 + vec2f(23.0, 71.0))));
        if (fringe_roll > fringe * patchy * 1.15) {
            continue;
        }
        // Another kind mixed in, a whole tuft of it.
        if (kind.extra.x != 0u && mix_roll < kind.motion.w) {
            k = kind.extra.x;
            kind = kinds[k - 1u];
        }
        let blades_here = blades_per_tuft(kind);
        // Taller and shorter swathes across a field, short at its fringe.
        let swathe = mix(0.7, 1.2, value_noise(at * 0.3 + vec2f(41.0, 13.0)));
        var scale = swathe * mix(0.3, 1.0, sqrt(fringe)) * mix(0.75, 1.0, patchy);
        if (i + 1u == count && last_share > 0.0) {
            scale *= last_share;
        }
        let tallest = kind.size.y * scale;
        let root_height = ground_height(at);
        if (!in_view(vec3f(at.x, root_height + tallest * 0.5, at.y), tallest * 0.8 + 0.3)) {
            continue;
        }
        var first = base + placed;
        if (mode == APPEND) {
            first = atomicAdd(&args[4], blades_here);
        }
        placed += blades_here;
        if (mode == COUNT) {
            continue;
        }
        if (first >= capacity) {
            return placed;
        }
        let uv = (at - origin) / params.grid.y;
        let ground = textureSampleLevel(ground_color, linear_sampler, uv, 0.0).rgb;
        let color = pack4x8unorm(vec4f(sqrt(max(ground, vec3f(0.0))), 0.0));
        let width = max(kind.size.z, MIN_PIXELS / pixels_per_metre);
        // The tuft's blades from one root, fanning out.
        let spread = 0.03 + 0.1 * kind.motion.z;
        let turn = next(&seed) * 6.2831853;
        for (var b = 0u; b < min(blades_here, capacity - first); b++) {
            let around = turn + (f32(b) + next(&seed) * 0.7) * 6.2831853 / f32(blades_here);
            let out = vec2f(cos(around), sin(around));
            let xz = at + out * spread * sqrt(next(&seed));
            var blade: Blade;
            blade.root = vec3f(xz.x, ground_height(xz), xz.y);
            blade.color = color;
            // Leaning away from the tuft's heart, a little off.
            blade.angle = around + (next(&seed) - 0.5) * 0.9;
            blade.height = mix(kind.size.x, kind.size.y, next(&seed)) * scale;
            blade.width = width;
            let blade_tone = clamp(tone + (next(&seed) - 0.5) * 0.3, 0.0, 1.0);
            blade.info = k | (u32(blade_tone * 255.0) << 8u) | (u32(next(&seed) * 65535.0) << 16u);
            blades[first + b] = blade;
        }
    }
    return placed;
}

// Blades a tuft of `kind` holds: one when evenly spread, up to eight in tight tufts.
fn blades_per_tuft(kind: Kind) -> u32 {
    return 1u + u32(round(kind.motion.z * 7.0));
}

fn tufts_per_metre(kind: Kind) -> f32 {
    return kind.size.w / f32(blades_per_tuft(kind));
}

// The draw's instance count: the blades placed, at most the list's size.
@compute @workgroup_size(1)
fn finish() {
    atomicStore(&args[1], min(atomicLoad(&args[4]), u32(params.eye.w)));
}
