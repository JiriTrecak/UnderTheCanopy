// Water (renderer §4.6, D126): the surface of the map's water. What lies under it, the
// bed, walls standing into it, wading units, is seen through it by `scene_out`
// (frame.wgsl), which darkens every opaque surface under the level along the view
// towards the water's body colour: the water's real depth, behind the surface. This
// shader draws only what the surface adds over it, blended with premultiplied alpha:
// the reflection (the profile's sky with drifting clouds, or the shared woodland cube,
// and the banks and walls standing over the water, found by marching the reflected ray
// against the distance to the banks), weighted by Fresnel and roughened by small waves
// (a baked wave-slope texture, carried along the current by a flow map), the sun's
// highlight and its sparkle on the ripples, caustics on the bed, the pale shallows and
// the dark line at a bank's foot, foam or scum along banks, cloudy patches and floating
// motes, the unit wakes from the ripple field, and frozen water's ice (D132). The wind
// (D171): its cat's-paws drift over the open water as patches of fine ripples that catch
// the sky in soft streaks, the water by the banks and under the walls stays glassy, and
// the waves bend what the water mirrors, so walls and plants waver in it, breaking into
// soft vertical streaks where the surface is rough.

struct WaterInfo {
    // origin (world x/z of vertex 0), cells per side, vertices per side, 0
    grid: vec4f,
    // ripple field: min x, min z, 1 / span, 0
    ripples: vec4f,
    // The view-projection of the frame the mirror holds (water/mirror.rs)
    mirrored: mat4x4f,
    // x: 1 when the mirror holds a frame, y: its last level
    mirror: vec4f,
}

@group(1) @binding(0) var levels: texture_2d<f32>;
// Per vertex: water above the bed, the distance to the nearest bank (metres), its height.
@group(1) @binding(1) var depths: texture_2d<f32>;
@group(1) @binding(2) var flow_map: texture_2d<f32>;
@group(1) @binding(3) var hash_map: texture_2d<f32>;
@group(1) @binding(4) var caustics: texture_2d<f32>;
@group(1) @binding(5) var ripple_field: texture_2d<f32>;
@group(1) @binding(6) var reflection: texture_cube<f32>;
// The same table as `water_profiles` (frame.wgsl), which the vertex stage cannot see.
@group(1) @binding(7) var<storage, read> profiles: array<WaterProfile>;
@group(1) @binding(8) var<uniform> water: WaterInfo;
@group(1) @binding(9) var clamp_linear: sampler;
// Small waves: a tiling field of surface slopes (rg), mipmapped.
@group(1) @binding(10) var wave_slopes: texture_2d<f32>;
// The last frame at half size and smaller, its view depth in alpha (water/mirror.rs).
@group(2) @binding(0) var mirror: texture_2d<f32>;

const TAU: f32 = 6.2831853;
// The share of its reflection a wall keeps where the mirror holds no picture of it.
const UNSEEN_WALL: f32 = 0.25;
// The slopes of the sparkle's facets (the slope texture's steepest).
const GLINT_SPREAD: f32 = 0.07;
// Grains of sparkle to a metre.
const GLINT_GRAINS: f32 = 14.0;
// How far a thin sheet's facets lean with its bed's slope.
const GLINT_LEAN: f32 = 1.5;
// Caustics on the bed: repeats of the caustics pattern a metre, how bright the glow round
// its lines is against their cores, its brightness at a profile's strength 1, how fast it
// fades with depth, the spots it shows through (their lattice a metre) and the share of
// the noise kept dark.
const CAUSTIC_SCALE: f32 = 0.05;
const CAUSTIC_HALO: f32 = 1.5;
const CAUSTIC_GAIN: f32 = 1.2;
const CAUSTIC_DEPTH_FADE: f32 = 0.3;
const CAUSTIC_SPOTS: f32 = 0.8;
const CAUSTIC_COVER: f32 = 0.66;

// The caustics' two drifting webs at `cuv`: their brightest threads, each a crisp core
// with its light glowing round it.
fn caustic_threads(cuv: vec2f, t: f32) -> f32 {
    let ca = textureSampleLevel(caustics, repeat_sampler, cuv + vec2f(t * 0.006, 0.0), 0.0).rg;
    let cb = textureSampleLevel(caustics, repeat_sampler, cuv * 0.83 - vec2f(0.0, t * 0.005), 0.0).rg;
    return ca.r + cb.r + (ca.g + cb.g) * CAUSTIC_HALO;
}

fn water_time() -> f32 {
    return frame.eye.w;
}

// --- Fields -------------------------------------------------------------------------

// Value noise with smooth interpolation from a 256² hash lattice (one filtered fetch).
fn water_noise(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return textureSampleLevel(hash_map, repeat_sampler, (i + u + 0.5) / 256.0, 0.0).r;
}

// The same noise interpolated here, not by the sampler, whose weights step when one
// lattice cell covers hundreds of pixels: for broad fields seen close.
fn water_noise_wide(p: vec2f) -> f32 {
    let i = vec2i(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = textureLoad(hash_map, i & vec2i(255), 0).r;
    let b = textureLoad(hash_map, (i + vec2i(1, 0)) & vec2i(255), 0).r;
    let c = textureLoad(hash_map, (i + vec2i(0, 1)) & vec2i(255), 0).r;
    let d = textureLoad(hash_map, (i + vec2i(1, 1)) & vec2i(255), 0).r;
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn depth_texel(p: vec2f) -> vec4f {
    let uv = (p - water.grid.x + 0.5) / water.grid.z;
    return textureSampleLevel(depths, clamp_linear, uv, 0.0);
}

// Water above the bed at a world position (bilinear; negative where dry).
fn depth_at(p: vec2f) -> f32 {
    return depth_texel(p).r;
}

// The nearest bank: x the distance to it (metres, at most 64), y its height.
fn bank_at(p: vec2f) -> vec2f {
    return depth_texel(p).gb;
}

// Distance to the nearest bank at a world position (metres, at most 64).
fn shore_at(p: vec2f) -> f32 {
    return bank_at(p).x;
}

// Cells of a cracked sheet: the distance to the nearest of a cell's points (x), to the
// second nearest (y) and the nearest cell's hash (z); the edge between cells is where
// y - x is small.
fn ice_cells(p: vec2f) -> vec3f {
    let cell = floor(p);
    let f = fract(p);
    var first = 4.0;
    var second = 4.0;
    var id = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let o = vec2f(f32(x), f32(y));
            let h = textureLoad(hash_map, vec2i(cell + o) & vec2i(255), 0).rg;
            let d = length(o + 0.15 + h * 0.7 - f);
            if (d < first) {
                second = first;
                first = d;
                id = h.x;
            } else if (d < second) {
                second = d;
            }
        }
    }
    return vec3f(first, second, id);
}

fn flow_at(p: vec2f) -> vec4f {
    return textureSampleLevel(flow_map, clamp_linear, (p - water.grid.x) / water.grid.y, 0.0);
}

fn profile_at(p: vec2f) -> WaterProfile {
    let last = i32(water.grid.y) - 1;
    let cell = clamp(vec2i(floor(p - water.grid.x)), vec2i(0), vec2i(last));
    let index = u32(textureLoad(flow_map, cell, 0).a * 255.0 + 0.5);
    return profiles[min(index, arrayLength(&profiles) - 1u)];
}

fn openness(depth: f32, pr: WaterProfile) -> f32 {
    return smoothstep(pr.shore.x, pr.swell.w, depth);
}

// Swell amplitude: scales with depth without changing phase; never exposes a shallow
// bed with a trough or moves the dry coastline.
fn swell_amplitude(depth: f32, pr: WaterProfile) -> f32 {
    let open = openness(depth, pr);
    return min(max(depth, 0.0) * 0.18, pr.swell.x * mix(pr.shore.y, 1.0, open)) * smoothstep(0.0, 0.16, depth);
}

// How much of its waves the water keeps by a bank (D171): `bank` the nearest bank's
// distance and height, `level` the water's. Sheltered water keeps a third, glassy along
// the banks and under the walls.
fn sheltered(bank: vec2f, level: f32) -> f32 {
    return mix(SHELTERED, 1.0, water_exposure(bank.x, bank.y - level));
}

// The share of its waves sheltered water keeps.
const SHELTERED: f32 = 0.35;
// The slope of the wind's ripples in a full cat's-paw.
const GUST_SLOPE: f32 = 0.22;
// How many times its slopes the waves bend what the water mirrors (the swells and small
// waves are low, so walls would hardly waver in them otherwise).
const MIRROR_WOBBLE: f32 = 2.2;

// The wind's fine ripples (cat's-paws, D171): the wave field small, its crests across the
// wind, running downwind; two scales at an angle. Slopes, about ±1.
fn gust_ripples(p: vec2f, gx: vec2f, gy: vec2f) -> vec2f {
    let t = water_time();
    // Into the wind's frame (x downwind), and back for the slopes.
    let frame_w = mat2x2f(WATER_WIND.x, -WATER_WIND.y, WATER_WIND.y, WATER_WIND.x);
    let q = frame_w * p - vec2f(t * 0.9, 0.0);
    let s1 = 1.0 / 0.85;
    let s2 = 1.0 / 0.45;
    let turn = mat2x2f(0.94, 0.34, -0.34, 0.94);
    let a = textureSampleGrad(wave_slopes, repeat_sampler, q * s1, frame_w * gx * s1, frame_w * gy * s1).rg;
    let b = textureSampleGrad(wave_slopes, repeat_sampler, (turn * q - vec2f(t * 0.4, 0.0)) * s2 + 0.37,
        turn * frame_w * gx * s2, turn * frame_w * gy * s2).rg;
    return transpose(frame_w) * (a + transpose(turn) * b * 0.7);
}

// One world-space wave field, bent and varied in broad moving patches, advected by
// the flow ([`swell_layer`] is one undrifted layer). Bounded by 1.
fn swell_field(world: vec2f, flow: vec2f, pr: WaterProfile) -> f32 {
    // Still water needs one layer; a current carries two phases that cross-fade as each
    // resets, so the waves run downstream forever without shearing at bends.
    if (dot(flow, flow) < 0.0004) {
        return swell_layer(world, pr);
    }
    let cycle = 6.0;
    let phase = fract(water_time() / cycle);
    let other = fract(phase + 0.5);
    let w = 1.0 - abs(phase * 2.0 - 1.0);
    let a = swell_layer(world - flow * phase * cycle * 0.5, pr);
    let b = swell_layer(world - flow * other * cycle * 0.5 + vec2f(13.0, 7.0), pr);
    return a * w + b * (1.0 - w);
}

fn swell_layer(world: vec2f, pr: WaterProfile) -> f32 {
    let t = water_time();
    let p = world * (TAU / pr.swell.y);
    let tt = t * pr.swell.z;
    let drift = vec2f(tt * 0.035, -tt * 0.025);
    let warp = vec2f(water_noise(p * 0.38 + drift), water_noise(p * 0.31 - drift + 17.0)) - 0.5;
    let q = p + warp * 2.4;
    let packet = water_noise(p * 0.21 + vec2f(-tt * 0.045, tt * 0.018) + 31.0);
    let a = sin(dot(q, vec2f(0.93, 0.37)) - tt);
    let b = sin(dot(q, vec2f(-0.48, 0.88)) * 1.31 + tt * 0.73 + warp.x);
    let c = sin(dot(p, vec2f(0.3, 0.95)) * 1.87 - tt * 1.09 + warp.y * 3.0);
    let primary = mix(0.38, 0.58, packet);
    return (primary * a + (0.8 - primary) * b + 0.2 * c) * mix(0.8, 1.0, packet);
}

// --- Vertex -------------------------------------------------------------------------

struct VsOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    // the undisplaced water level
    @location(1) level: f32,
}

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    let n = u32(water.grid.z);
    let cell = vec2u(vid % n, vid / n);
    let level = textureLoad(levels, cell, 0).r;
    let depth = textureLoad(depths, cell, 0).r;
    let xz = water.grid.x + vec2f(cell);
    let pr = profile_at(xz + 0.5);
    let flow = flow_at(xz).rg * 2.0 - 1.0;
    let bank = textureLoad(depths, cell, 0).gb;
    let height = swell_field(xz, flow, pr) * swell_amplitude(depth, pr) * sheltered(bank, level);
    var out: VsOut;
    out.world = vec3f(xz.x, level + height, xz.y);
    out.level = level;
    out.clip = frame.view_proj * vec4f(out.world, 1.0);
    return out;
}

// --- Fragment -----------------------------------------------------------------------

// Rounded foam islands from a moving cell pattern (distance to the nearest point).
fn foam_cells(p: vec2f) -> f32 {
    let cell = floor(p);
    let f = fract(p);
    var nearest = 2.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let o = vec2f(f32(x), f32(y));
            let h = textureLoad(hash_map, vec2i(cell + o) & vec2i(255), 0).rg;
            let point = 0.5 + 0.3 * sin(h * TAU + water_time() * 0.25);
            nearest = min(nearest, length(o + point - f));
        }
    }
    return nearest;
}

// The current's runs at `p`: patches of value noise carried downstream in two phases
// that cross-fade as each resets, so a bend never smears them (a flow map). 0–1 around
// 0.5. (Noise stretched along the flow in a frame turning with it drew contour lines
// wherever the current bent, so the patches are round.)
fn current_streaks(p: vec2f, flow: vec2f, speed: f32) -> f32 {
    let t = water_time();
    let cycle = 3.0;
    let phase = fract(t / cycle);
    var total = 0.0;
    for (var k = 0; k < 2; k++) {
        let ph = fract(phase + f32(k) * 0.5);
        let q = (p - flow * speed * ph * cycle) * 0.12 + f32(k) * vec2f(37.0, 11.0);
        let v = water_noise(q) * 0.7 + water_noise(q * 2.1 + 5.0) * 0.3;
        total += v * (1.0 - abs(ph * 2.0 - 1.0));
    }
    return total;
}

// Small waves' slopes at `p`: two scales of the wave field at an angle, drifting slowly
// on still water and carried downstream along a current (two phases cross-fading, as the
// swells). `gx`, `gy`: the screen derivatives of `p`, for the texture's mips.
fn small_waves(p: vec2f, gx: vec2f, gy: vec2f, flow: vec2f, pr: WaterProfile) -> vec2f {
    let t = water_time();
    let tile = 1.2 / max(pr.effects.x, 0.02);
    let s1 = 1.0 / tile;
    let s2 = 1.0 / (tile * 0.47);
    // The second scale turned by about 35°.
    let turn = mat2x2f(0.82, 0.57, -0.57, 0.82);
    var cycle = 4.0;
    var w = vec2f(1.0, 0.0);
    var offsets = array<vec2f, 2>(vec2f(0.0), vec2f(0.0));
    let moving = dot(flow, flow) > 0.0004;
    if (moving) {
        let speed = 0.6 + pr.extra.y * 1.4;
        let phase = fract(t / cycle);
        let other = fract(phase + 0.5);
        offsets[0] = flow * speed * phase * cycle;
        offsets[1] = flow * speed * other * cycle + vec2f(0.37, 0.71) * tile;
        let a = 1.0 - abs(phase * 2.0 - 1.0);
        w = vec2f(a, 1.0 - a);
    }
    let drift1 = vec2f(t * 0.11, t * 0.07);
    let drift2 = vec2f(-t * 0.05, t * 0.13);
    var slope = vec2f(0.0);
    for (var k = 0; k < 2; k++) {
        if (w[k] <= 0.0) {
            continue;
        }
        let q = p - offsets[k];
        let a = textureSampleGrad(wave_slopes, repeat_sampler, (q + drift1) * s1, gx * s1, gy * s1).rg;
        let uv2 = (turn * q + drift2) * s2;
        let b = textureSampleGrad(wave_slopes, repeat_sampler, uv2, turn * gx * s2, turn * gy * s2).rg;
        // Back from the turned frame: its slopes turn by the inverse.
        slope += (a + transpose(turn) * b * 0.65) * w[k];
    }
    return slope * pr.effects.y * 1.5;
}

// The atmosphere's sky light on what the water mirrors of the sky: a profile's `sky` is
// its colour under the daylight profiles are written for, and the atmosphere's sky
// tints and scales it (a rose dusk, a plum low sun; dark at night) (D132).
fn sky_tint() -> vec3f {
    return frame.sky.rgb / WATER_DAYLIGHT;
}

// The sky the water reflects in direction `dir` (up), from the point `p`: the profile's
// own sky, a gradient with clouds drifting on a plane high over the map, under the
// atmosphere's sky light, or the shared woodland cube.
fn sky_seen(dir: vec3f, p: vec2f, pr: WaterProfile) -> vec3f {
    if (pr.sky_horizon.w < 0.5) {
        let cube = textureSampleLevel(reflection, clamp_linear, dir, 0.0).rgb;
        return cube / (1.0 + cube) * 0.45;
    }
    let t = water_time();
    let up = clamp(dir.y, 0.0, 1.0);
    var sky = mix(pr.sky_horizon.rgb, pr.sky_zenith.rgb, sqrt(up));
    // Where the reflected ray meets the clouds' plane, 80 m up; drifting with the wind.
    let cover = pr.sky_zenith.a;
    if (cover > 0.0) {
        let at = (p + dir.xz * (80.0 / max(up, 0.08))) / 46.0 + vec2f(t * 0.012, t * 0.007);
        let n = water_noise_wide(at) * 0.65 + water_noise_wide(at * 2.1 + 11.0) * 0.35;
        let cloud = smoothstep(1.0 - cover - 0.05, 1.0 - cover + 0.4, n) * smoothstep(0.02, 0.2, up);
        let lit = mix(pr.sky_horizon.rgb, vec3f(1.0), 0.55) * 1.2;
        sky = mix(sky, lit, cloud);
    }
    return sky * sky_tint();
}

// The sky low over the water in direction `dir`, without its clouds (the living
// surface's sheen, D171: cheaper than `sky_seen`, and soft anyway).
fn sky_low(dir: vec3f, pr: WaterProfile) -> vec3f {
    if (pr.sky_horizon.w < 0.5) {
        let cube = textureSampleLevel(reflection, clamp_linear, dir, 3.0).rgb;
        return cube / (1.0 + cube) * 0.45;
    }
    return mix(pr.sky_horizon.rgb, pr.sky_zenith.rgb, sqrt(clamp(dir.y, 0.0, 1.0))) * sky_tint();
}

// How much of the reflected ray from `p` (at the water level `level`) the banks and
// walls standing over the water catch (x, 0–1), and how far it ran (y, metres): the ray
// marches over the distance to the nearest bank, which is safe to step by, and at a
// bank meets the ground or wall top there.
fn banks_seen(p: vec2f, level: f32, dir: vec3f) -> vec2f {
    let across = length(dir.xz);
    if (across < 0.002) {
        return vec2f(0.0);
    }
    let along = dir.xz / across;
    let rise = dir.y / across;
    var s = 0.0;
    for (var k = 0; k < 10; k++) {
        let b = bank_at(p + along * s);
        let d = b.x;
        let y = rise * s;
        if (d < 0.3) {
            let soft = 0.5 + s * 0.15;
            return vec2f(smoothstep(-soft, soft, b.y - level - y), s);
        }
        // Higher than any bank around: the sky.
        if (y > 40.0) {
            break;
        }
        s += max(d - 0.1, 0.3);
    }
    return vec2f(0.0, s);
}

// The wall a reflected ray from `p` met after `run` metres along the ground, as the last
// frame saw it (rgb, a 1 where the mirror shows that very point, 0 where it was hidden
// or off screen): read from the mirror level its travel blurs it to.
fn mirror_seen(p: vec2f, level: f32, dir: vec3f, run: f32, roughness: f32) -> vec4f {
    if (water.mirror.x < 0.5) {
        return vec4f(0.0);
    }
    let across = max(length(dir.xz), 0.002);
    let hit = vec3f(p.x, level, p.y) + dir * (run / across);
    let clip = water.mirrored * vec4f(hit, 1.0);
    if (clip.w <= 0.01) {
        return vec4f(0.0);
    }
    let uv = clip.xy / clip.w * vec2f(0.5, -0.5) + 0.5;
    // Fading out towards the picture's rim, so no reflection ends on a line.
    let rim = min(min(uv.x, uv.y), min(1.0 - uv.x, 1.0 - uv.y));
    let seen_depth = textureSampleLevel(mirror, clamp_linear, uv, 0.0).a;
    let tolerance = 0.8 + clip.w * 0.03;
    let there = 1.0 - smoothstep(tolerance * 0.4, tolerance * 1.6, abs(seen_depth - clip.w));
    // The ray's length: crisp at the waterline, a level blurrier each doubling; and
    // blurrier on rough water, its picture smeared upright (D171).
    let length_run = run / across;
    let lod = clamp(log2(1.0 + length_run * 0.7) + roughness * MIRROR_BLUR, 0.0, water.mirror.y);
    let color = smeared(uv, lod, roughness * length_run);
    return vec4f(color, there * smoothstep(0.0, 0.08, rim));
}

// More mirror levels of blur per unit of the surface's slope (D171).
const MIRROR_BLUR: f32 = 9.0;
// How far rough water smears what it mirrors upright: screen heights per metre of the
// reflected ray per unit of slope.
const MIRROR_SMEAR: f32 = 0.012;
// How much lighter the cat's-paws read where they are whole: the share of the sky they
// mirror over the water's own reflection.
const GUST_SHEEN: f32 = 0.3;
// The share of the low sky the waves' faces turned away from the eye mirror over the
// water's own reflection.
const LIVING_SHEEN: f32 = 0.18;

// The mirror at `uv` from level `lod`, smeared upright by `reach` (rough water's soft
// vertical streaks): three taps along the screen's height.
fn smeared(uv: vec2f, lod: f32, reach: f32) -> vec3f {
    let centre = textureSampleLevel(mirror, clamp_linear, uv, lod).rgb;
    let d = min(reach * MIRROR_SMEAR, 0.05);
    if (d < 0.0015) {
        return centre;
    }
    let up = textureSampleLevel(mirror, clamp_linear, uv - vec2f(0.0, d), lod).rgb;
    let down = textureSampleLevel(mirror, clamp_linear, uv + vec2f(0.0, d), lod).rgb;
    return centre * 0.5 + (up + down) * 0.25;
}

// Where `at` falls in the last frame's mirror (xy, its uv) and how far behind the
// surface seen there it lies (z, metres along the view; negative in front of it, and far
// in front where the mirror holds no picture of the place).
fn behind_seen(at: vec3f) -> vec3f {
    let clip = water.mirrored * vec4f(at, 1.0);
    if (clip.w <= 0.01) {
        return vec3f(0.0, 0.0, -1000.0);
    }
    let uv = clip.xy / clip.w * vec2f(0.5, -0.5) + 0.5;
    if (any(uv < vec2f(0.002)) || any(uv > vec2f(0.998))) {
        return vec3f(uv, -1000.0);
    }
    return vec3f(uv, clip.w - textureSampleLevel(mirror, clamp_linear, uv, 0.0).a);
}

// Whatever stands over the water in the way of the reflected ray from `p`, as the last
// frame saw it (rgb; a how surely, 0 for nothing): rocks, plants and bodies, which no
// bank's field knows. The ray is walked in growing steps through the mirror's depth; the
// step that first lies a little behind what the mirror saw has passed a surface, and
// halving back finds where.
fn things_seen(p: vec2f, level: f32, dir: vec3f, roughness: f32) -> vec4f {
    if (water.mirror.x < 0.5) {
        return vec4f(0.0);
    }
    let start = vec3f(p.x, level, p.y);
    var before = 0.0;
    var s = 0.25;
    for (var k = 0; k < 12; k++) {
        var seen = behind_seen(start + dir * s);
        if (seen.z < -999.0) {
            break;
        }
        let thick = 0.6 + (s - before) * 1.2;
        if (seen.z > 0.04 && seen.z < thick) {
            var far = s;
            for (var j = 0; j < 4; j++) {
                let mid = 0.5 * (before + far);
                let at = behind_seen(start + dir * mid);
                if (at.z > 0.04) {
                    far = mid;
                    seen = at;
                } else {
                    before = mid;
                }
            }
            let rim = min(min(seen.x, seen.y), min(1.0 - seen.x, 1.0 - seen.y));
            let lod = clamp(log2(1.0 + far) + roughness * MIRROR_BLUR, 0.0, water.mirror.y);
            let color = smeared(seen.xy, lod, roughness * far);
            // A soft outline: a ray that only clips a thing's top is out of it again a
            // little farther on, and counts for less the sooner it is.
            let on = behind_seen(start + dir * (far * 1.1 + 0.2)).z;
            let sure = select(smoothstep(0.0, 0.25 + far * 0.2, on), 1.0, on < -999.0);
            return vec4f(color, sure * smoothstep(0.002, 0.05, rim));
        }
        before = s;
        s = s * 1.4 + 0.15;
    }
    return vec4f(0.0);
}

fn absorption(column: f32, pr: WaterProfile) -> vec3f {
    let clarity = max(0.2, pr.shallow.a);
    return exp(-column / clarity * water_absorption(pr));
}

fn luminance(c: vec3f) -> f32 {
    return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}

@fragment
fn fs_main(in: VsOut) -> SceneOut {
    let p = in.world.xz;
    let t = water_time();
    let gx = dpdx(p);
    let gy = dpdy(p);
    let pixel = max(length(gx), length(gy));
    let depth = max(depth_at(p), 0.0);
    let column = in.world.y - (in.level - depth);

    let pr = profile_at(p);
    let flow = flow_at(p);
    let flow_dir = flow.rg * 2.0 - 1.0;
    let open = openness(depth, pr);
    // The current: streaks carried downstream, read as ridges and a soft sheen.
    let current = length(flow_dir);
    let along = flow_dir / max(current, 0.0001);
    var run = 0.5;
    if (current > 0.02) {
        run = current_streaks(p, flow_dir, 1.0 + pr.extra.y * 2.0);
    }

    // The nearest bank: how far, how high over the water, and how much it keeps the wind
    // off (D171): water by the banks and under the walls stays glassy.
    let near = bank_at(p);
    let rise = max(near.y - in.level, 0.0);
    let calm = sheltered(near, in.level);
    let exposed = water_exposure(near.x, rise);

    // Swell normal by forward differences of the displaced height; the amplitude is
    // evaluated at the neighbours too, so normals follow the shallow/deep blend.
    let e = max(0.16, pixel * 0.75);
    let amplitude = swell_amplitude(depth, pr) * calm;
    let h0 = swell_field(p, flow_dir, pr);
    let hx = swell_field(p + vec2f(e, 0.0), flow_dir, pr) * swell_amplitude(depth_at(p + vec2f(e, 0.0)), pr) * calm;
    let hz = swell_field(p + vec2f(0.0, e), flow_dir, pr) * swell_amplitude(depth_at(p + vec2f(0.0, e)), pr) * calm;
    var slope = (vec2f(hx, hz) - h0 * amplitude) / e;
    // Small waves, calmer in the shallows and by the banks.
    slope += small_waves(p, gx, gy, flow_dir, pr) * mix(0.45, 1.0, open) * smoothstep(0.0, 0.2, depth) * calm;
    slope += vec2f(-along.y, along.x) * (run - 0.5) * 0.08 * current * smoothstep(0.0, 0.3, depth)
        * (1.0 - smoothstep(0.3, 0.9, pixel));
    let crest = smoothstep(0.48, 0.88, h0) * open * smoothstep(0.005, 0.12, amplitude);
    // The wind's cat's-paws on the open water: patches of fine ripples drifting downwind.
    let gust = water_gust(p, pr.extra.w) * exposed * smoothstep(0.05, 0.3, depth);
    var ruffle = vec2f(0.0);
    if (gust > 0.001) {
        ruffle = gust_ripples(p, gx, gy) * gust * GUST_SLOPE;
    }
    // The sun's highlight rides the waves but not the ruffle, whose facets would glitter.
    var normal = normalize(vec3f(-slope.x, 1.0, -slope.y));
    let rough = slope + ruffle;

    // Unit wakes: slopes of rings on this water level, saturated, faded in shallows.
    let ruv = (p - water.ripples.xy) * water.ripples.z;
    let disturbance = textureSampleLevel(ripple_field, clamp_linear, clamp(ruv, vec2f(0.0), vec2f(1.0)), 0.0);
    let edge = min(min(ruv.x, ruv.y), min(1.0 - ruv.x, 1.0 - ruv.y));
    let same_level = 1.0 - smoothstep(0.08, 0.25, abs(in.level - disturbance.b / max(disturbance.a, 0.00001)));
    var ripple = disturbance.rg / (1.0 + length(disturbance.rg) * 3.0);
    ripple *= same_level * smoothstep(0.0, 0.06, edge) * smoothstep(0.01, 0.12, depth);
    normal = normalize(normal + vec3f(-ripple.x, 0.0, -ripple.y));

    // Shoreline: distance to the bank from the bed slope (flat crossings get none).
    let bed_slope = -vec2f(
        depth_at(p + vec2f(0.5, 0.0)) - depth_at(p - vec2f(0.5, 0.0)),
        depth_at(p + vec2f(0.0, 0.5)) - depth_at(p - vec2f(0.0, 0.5)),
    );
    let bank = length(bed_slope);
    let to_shore = depth / max(bank, 0.001);
    let shore_aa = max(fwidth(to_shore), 0.04);
    let noise = water_noise(p * 0.65 + vec2f(t * 0.07, -t * 0.05));
    let foam_uv = p * 0.9 + vec2f(t * 0.035, -t * 0.024) + vec2f(noise, water_noise(p * 0.4 + 7.0)) * 0.5;
    // The cell distance changes by about its uv's rate per pixel.
    let cell_aa = max(pixel * 1.1, 0.025);

    if (column < 0.005) {
        discard;
    }

    // Light: the old water's sun and ambient terms, relative to the daylight the
    // profiles are written for.
    let sun_dir = frame.sun_direction.xyz;
    let direct = frame.sun.rgb / PI;
    // The sun's shadow: crisp for what the surface mirrors (highlight, sparkle,
    // caustics), broad for the light in the water's body.
    let shadow = soft_sun_shadow_at(in.world);
    let shade = water_shade_at(in.world);
    let ambient = frame.ambient.rgb * 0.6;
    let light = direct * max(sun_dir.y, 0.0) * mix(0.1, 1.0, shade) + ambient;
    let body_light = light / WATER_DAYLIGHT;
    let canopy = canopy_light(in.world);

    // What lies under the surface is already seen through the water (`scene_out`); the
    // surface keeps `m` of it and adds `a`. Caustics light the bed, faded at the shore
    // and with depth, seen through the column above it.
    let through = absorption(column, pr);
    let cuv = vec2f(p.x, p.y) * CAUSTIC_SCALE;
    // Two drifting webs of light, each sharpened on its own so only its brightest threads
    // survive: a crisp core, its light glowing round it and dimming outwards. Only a few
    // places catch the focused light at a time: a slow noise field that drifts and changes
    // lets the threads through in scattered spots.
    let threads = caustic_threads(cuv, t);
    let spots = water_noise(p * CAUSTIC_SPOTS + vec2f(t * 0.11, -t * 0.07)) * 0.6
        + water_noise(p * CAUSTIC_SPOTS * 1.7 + vec2f(31.0 - t * 0.09, t * 0.13)) * 0.4;
    let web = threads * smoothstep(CAUSTIC_COVER - 0.04, CAUSTIC_COVER + 0.3, spots);
    let hue = pr.shallow.rgb / max(max(pr.shallow.r, pr.shallow.g), max(pr.shallow.b, 0.0001));
    // The profile's own colour, else sunlight tinted by the shallow water.
    let caustic_tint = select(mix(vec3f(1.0), hue, 0.55), pr.caustic.rgb, pr.caustic.a > 0.5);
    let caustic_fade = smoothstep(0.08, 0.5, column) * exp(-column * CAUSTIC_DEPTH_FADE);
    var m = 1.0;
    // The focused light outshines the water over it: it dims with depth far less than the
    // bed does, and keeps its own colour.
    var a = web * caustic_tint * pr.effects.z * CAUSTIC_GAIN * light * caustic_fade * shadow * pow(luminance(through), 0.35);
    // Small ripples catch light even in transparent shallows; broad swells shade deep
    // water in rounded bands (relative to flat water, which they leave as it is).
    let ripple_light = clamp(1.0 + dot(ripple, normalize(sun_dir.xz + vec2f(0.001))) * 5.0, 0.7, 1.3);
    let ndl = max(dot(normal, sun_dir), 0.0);
    let bands = mix(1.0, 1.0 + (ndl - max(sun_dir.y, 0.0)) * 0.55, smoothstep(0.4, 2.0, column));
    m *= ripple_light * bands;
    a *= ripple_light * bands;

    // Reflections: the sky, and the banks and walls over the water where the reflected
    // ray meets them, weighted by Fresnel.
    let to_eye = normalize(frame.eye.xyz - in.world);
    // What the water mirrors is bent by all its waves, the ruffle too, more than their
    // slopes alone would (D171): walls and plants waver in it, and break up where it is
    // rough; and where it is rough the mirror's picture is blurrier and smeared upright.
    let bent = normalize(vec3f(-rough.x * MIRROR_WOBBLE, 1.0, -rough.y * MIRROR_WOBBLE)
        + vec3f(-ripple.x, 0.0, -ripple.y));
    let roughness = length(rough);
    var dir = reflect(-to_eye, bent);
    dir.y = max(dir.y, 0.02);
    dir = normalize(dir);
    // Walls standing over the water shut out the sky near them: the water darkens
    // towards a wall's foot, by how much of the sky the wall hides (its height over the
    // distance), and the sky in it with it.
    let hidden = rise / (rise + near.x * 3.0 + 0.5) * smoothstep(0.3, 1.5, rise);
    let walled = 1.0 - 0.6 * hidden;
    // The sun's light in the water is not the sky's: sunlit water keeps most of it.
    let dimmed = mix(walled, 1.0, shade * 0.8);
    // And the dark line where a wall meets the water.
    let contact = 1.0 - 0.4 * exp(-near.x / 0.45) * smoothstep(0.3, 1.5, rise);
    m *= mix(1.0, dimmed, 0.35) * contact;
    a *= dimmed * contact;
    var reflected = sky_seen(dir, p, pr) * mix(1.0, walled, 0.6);
    let walls = banks_seen(p, in.level, dir);
    if (walls.x > 0.0) {
        // The wall where the ray met it, in its own colour from the last frame's mirror,
        // sharp where the ray ran short and blurrier the farther it ran; the profile's
        // bank colour where the mirror did not see that point.
        let face = -normalize(vec3f(dir.x, 0.0, dir.z) + vec3f(0.0001, 0.0, 0.0));
        var wall = pr.bank.rgb * body_light * (0.55 + 0.7 * max(dot(face, sun_dir), 0.0));
        // A wall the last frame did not show keeps a quarter of its share: the sky
        // stands in for the rest, as it does in the references.
        wall = mix(reflected, wall, UNSEEN_WALL);
        let seen = mirror_seen(p, in.level, dir, walls.y, roughness);
        wall = mix(wall, seen.rgb, seen.a);
        reflected = mix(reflected, wall, walls.x);
    }
    // And whatever else stands in the ray's way before a wall does.
    let things = things_seen(p, in.level, dir, roughness);
    reflected = mix(reflected, things.rgb, things.a);
    // Seen from above the eye looks into the water, at a slant the water mirrors: a
    // broader rise than Fresnel's, which only tells at angles an overhead camera never
    // has (the same share as before at the game's 56 degrees). By the bent waves, so a
    // face turned away mirrors more of the sky: the surface's small waves read as a
    // living pattern of lighter and darker water (D171).
    let slant = 1.0 - clamp(dot(bent, to_eye), 0.0, 1.0);
    let fresnel = 0.01 + 1.2 * slant * slant;
    let r = clamp((fresnel + 0.045 * open) * pr.deep.a, 0.0, 0.7);
    m *= 1.0 - r;
    a = a * (1.0 - r) + reflected * r;
    // The living surface (D171): the faces of the waves and the wind's ripples turned
    // away from the eye mirror the brighter sky low over the water, so the surface reads
    // as a moving pattern of lighter and darker water, more so in the cat's-paws, which
    // also lighten in soft streaks along the wind. Broad, never grains.
    let away = -normalize(to_eye.xz + vec2f(0.0001, 0.0));
    let low_sky = sky_low(normalize(vec3f(away.x, 0.35, away.y)), pr) * mix(1.0, walled, 0.6);
    let facing = smoothstep(0.0, 0.14, dot(rough, -away));
    var gust_streaks = 0.0;
    if (gust > 0.001) {
        let w_along = dot(p, WATER_WIND);
        let w_across = dot(p, vec2f(-WATER_WIND.y, WATER_WIND.x));
        gust_streaks = gust * (0.55 + 0.45 * water_noise(vec2f(w_along * 0.35 - t * 0.6, w_across * 1.6)));
    }
    let living = clamp((facing * (LIVING_SHEEN + gust * 0.5) * calm + gust_streaks * GUST_SHEEN) * pr.deep.a, 0.0, 0.6);
    m *= 1.0 - living;
    a = a * (1.0 - living) + low_sky * living;
    // The current's sheen: pale runs of reflected sky along its streaks.
    let sheen = smoothstep(0.5, 0.9, run) * current * smoothstep(0.05, 0.4, column);
    a += vec3f(0.62, 0.78, 0.84) * luminance(body_light) * sheen * 0.02 * (0.4 + 0.6 * shadow);
    // The sun mirrored in the small waves: a tight highlight and a broader sheen.
    let half_light = normalize(to_eye + sun_dir);
    let nh = max(dot(normal, half_light), 0.0);
    let highlight = pow(nh, 160.0) * 0.05 + pow(nh, 24.0) * 0.01;
    a += vec3f(0.65, 0.86, 0.94) * body_light * highlight * pr.deep.a * shadow;
    // The sun's sparkle: grains of light where the water's face mirrors the sun to the
    // eye. A thin sheet climbs its bank a little and leans with the bed there, so the
    // grains gather in a ribbon along the shore that faces the sun, dense in its middle
    // and scattered at its rims; each grain twinkles as its own threshold wanders.
    if (pr.extra.z > 0.0) {
        let want = -half_light.xz / max(half_light.y, 0.2);
        let lean = bed_slope * (1.0 - smoothstep(0.05, 0.45, column)) * GLINT_LEAN;
        let miss = slope + lean - want;
        let lobe = exp(-dot(miss, miss) / (GLINT_SPREAD * GLINT_SPREAD));
        let gp = p * GLINT_GRAINS;
        let cell = vec2i(floor(gp));
        let h = textureLoad(hash_map, cell & vec2i(255), 0).rg;
        let bar = clamp(h.x + 0.2 * sin(t * (1.0 + 2.0 * h.y) + h.y * TAU), 0.03, 1.0);
        let over = lobe - bar;
        let d = length(fract(gp) - 0.5 - (h.yx - 0.5) * 0.3);
        let reach = 0.22 + 0.26 * clamp(over * 2.0, 0.0, 1.0);
        // Round grains at the band's rims, one sheet of light in its middle.
        let grain = max(
            smoothstep(-0.04, 0.04, over) * (1.0 - smoothstep(reach * 0.6, reach, d)),
            smoothstep(0.55, 0.9, lobe) * (0.75 + 0.25 * h.x),
        );
        // Grains smaller than a pixel average to the share of them alight.
        let lost = clamp(pixel * GLINT_GRAINS - 0.5, 0.0, 1.0);
        let spark = mix(grain, lobe * lobe * 0.7, lost);
        let sun_tint = frame.sun.rgb / max(luminance(frame.sun.rgb), 0.0001);
        a += mix(sun_tint, vec3f(1.0), 0.5) * spark * pr.extra.z * 1.3 * shadow * smoothstep(0.0, 0.04, column);
    }

    // Foam: broken islands along banks, streaks on swell crests, and flow foam.
    let width = pr.shore.z * (0.65 + 0.35 * sin(t * 0.8 + noise * 4.0));
    // Along sloping banks by the bed's slope, at the foot of walls by the distance.
    let wall_aa = max(pixel, 0.05);
    let at_wall = (1.0 - smoothstep(width - wall_aa, width + wall_aa, near.x - 0.4 + noise * 0.5))
        * smoothstep(0.3, 1.0, rise) * step(0.001, pr.shore.z);
    let shore_mask = max(
        (1.0 - smoothstep(width - shore_aa, width + shore_aa, to_shore)) * smoothstep(0.025, 0.14, bank),
        at_wall,
    );
    // Foam islands only where shore or flow foam can show (most water has neither).
    var islands = 0.0;
    if (shore_mask * pr.effects.w > 0.0005 || flow.b > 0.0) {
        let cells = foam_cells(foam_uv);
        islands = 1.0 - smoothstep(0.24 - cell_aa, 0.24 + cell_aa, cells);
    }
    let shore_foam = shore_mask * mix(0.18, islands, 0.82) * pr.effects.w;
    let crest_uv = vec2f(dot(p, vec2f(0.93, 0.37)) * 2.2, dot(p, vec2f(-0.37, 0.93)) * 0.55) + vec2f(noise, t * 0.06);
    let streaks = smoothstep(0.36, 0.65, water_noise(crest_uv));
    let crest_foam = crest * pr.shore.w * smoothstep(0.3, 0.64, noise) * streaks;
    let foam = clamp(shore_foam + crest_foam + flow.b * islands * pr.effects.w * 0.35, 0.0, 0.85);
    let foam_color = pr.foam.rgb * luminance(body_light);
    m *= 1.0 - foam;
    a = a * (1.0 - foam) + foam_color * foam;

    // Cloudy patches: a pale film drifting on the surface in soft-edged sheets.
    if (pr.extra.x > 0.0) {
        let q = (p - flow_dir * t * 0.3) * 0.13 + vec2f(t * 0.011, -t * 0.007);
        let broad = water_noise_wide(q) * 0.6 + water_noise_wide(q * 2.3 + 19.0) * 0.4;
        let wisps = water_noise(q * 7.1 + 5.0);
        let film = smoothstep(0.58, 0.9, broad + (wisps - 0.5) * 0.08) * (0.8 + 0.2 * wisps)
            * pr.extra.x * smoothstep(0.1, 0.6, column);
        var pale = pr.shallow.rgb;
        if (pr.sky_horizon.w > 0.5) {
            pale = mix(pr.sky_horizon.rgb, vec3f(luminance(pr.sky_horizon.rgb)) * vec3f(1.08, 0.92, 1.05), 0.6) * sky_tint();
        }
        m *= 1.0 - film;
        a = a * (1.0 - film) + pale * film;
    }
    // Motes: bright specks afloat, one in some cells of a slowly drifting sheet.
    if (pr.foam.a > 0.0) {
        let mp = (p - flow_dir * t * 0.3) * 1.3 + vec2f(t * 0.013, t * 0.009);
        let cell = vec2i(floor(mp));
        let h = textureLoad(hash_map, cell & vec2i(255), 0).rg;
        let k = textureLoad(hash_map, (cell + vec2i(91, 37)) & vec2i(255), 0).rg;
        if (k.x > 1.0 - pr.foam.a * 0.3) {
            let d = length(fract(mp) - (0.25 + 0.5 * h)) / 1.3;
            let size = 0.022 + 0.03 * k.y;
            let drawn = clamp(pixel * 0.8, size, 0.18);
            let twinkle = 0.75 + 0.25 * sin(t * (0.6 + k.y) + h.x * TAU);
            let mote = (1.0 - smoothstep(drawn * 0.4, drawn, d)) * (size * size) / (drawn * drawn) * twinkle
                * smoothstep(0.02, 0.15, column);
            let speck = mix(pr.foam.rgb, vec3f(1.0, 0.95, 0.8), 0.7) * 1.6;
            m *= 1.0 - mote;
            a = a * (1.0 - mote) + speck * mote;
        }
    }
    a *= canopy;

    // Frozen water: a shelf of ice along the shore, its edge wandering, cracked into
    // plates and frosted; beyond it floes drift on the dark water. The ice is opaque.
    if (pr.ice.x > 0.0) {
        let shore = shore_at(p);
        let reach = pr.ice.x * (0.65 + 0.7 * water_noise(p * 0.11)) + (water_noise(p * 0.6) - 0.5) * 0.9;
        let aa = max(pixel * 1.5, 0.08);
        let shelf = 1.0 - smoothstep(reach - aa, reach + aa, shore);
        // Floes: plates of a slowly drifting cell sheet, kept by their hash, more of them
        // nearer the shelf.
        let drift = vec2f(t * 0.05, t * 0.03) + flow_dir * t * 0.2;
        // Two sheets, coarse and fine, so floes come in many sizes.
        let coarse = ice_cells((p + drift) * 0.2);
        let fine = ice_cells((p + drift * 1.3) * 0.45 + 17.0);
        let big = step(0.5, water_noise(p * 0.05 + 3.0));
        let floe_cells = select(fine, coarse, big > 0.5);
        let near = 1.0 - smoothstep(reach, reach + 16.0, shore);
        let kept = step(1.0 - pr.ice.y * mix(0.05, 0.5, near * near), floe_cells.z);
        // A floe is a whole cell of a cracked sheet, apart from its neighbours by a lead
        // of open water: angular plates, not discs.
        let lead = smoothstep(0.1, 0.22 + aa * 0.3, floe_cells.y - floe_cells.x);
        let floe = kept * lead * near * (1.0 - shelf);
        let ice = max(shelf, floe);
        // Open water is lighter and colder near the ice, darkest far out.
        let far_out = smoothstep(reach, reach + 26.0, shore);
        a += pr.shallow.rgb * body_light * (1.0 - far_out) * 0.22 * luminance(through) * m;
        if (ice > 0.0) {
            // Cracks between the plates of the shelf, and fine frost over everything.
            let crack_cells = ice_cells(p * 0.45);
            let crack = (1.0 - smoothstep(0.0, 0.06 + aa * 0.1, crack_cells.y - crack_cells.x)) * pr.ice.z;
            let frost = water_noise(p * 2.3) * 0.5 + water_noise(p * 0.7) * 0.5;
            // Thinner, darker ice towards its edge, where the water shows through.
            let thick = smoothstep(0.0, 1.6, reach - shore) * shelf + floe * 0.7;
            var albedo = mix(pr.ice_color.rgb * 0.55, pr.ice_color.rgb, clamp(thick + 0.25, 0.0, 1.0));
            // Each floe its own thickness: thin ones darker and bluer, sunk in the water.
            let thin = floe * (1.0 - floe_cells.z) * (1.0 - shelf);
            albedo = mix(albedo, mix(pr.deep.rgb, pr.ice_color.rgb, 0.45), thin * 0.6);
            albedo = mix(albedo, vec3f(0.92, 0.96, 1.0), smoothstep(0.55, 0.9, frost) * 0.45);
            albedo *= 1.0 - crack * 0.55;
            // A bright rim where the shelf meets open water.
            let rim = (smoothstep(reach - 0.9, reach - 0.15, shore) * (1.0 - smoothstep(reach - 0.15, reach + aa, shore))) * shelf;
            albedo = mix(albedo, vec3f(0.95, 0.98, 1.0), rim * 0.6);
            // Lit as the water's body is (light normalised to the sunlit), a touch of sheen.
            let ice_light = body_light * mix(0.62, 1.0, shadow) * canopy;
            let sheen = pow(max(dot(vec3f(0.0, 1.0, 0.0), half_light), 0.0), 60.0) * 0.08 * shadow;
            let ice_color = albedo * ice_light * 0.85 + vec3f(sheen) * body_light;
            a = mix(a, ice_color, ice);
            m = mix(m, 0.0, ice);
        }
    }

    // The surface fades in from where the ground meets it, so a bank at the water's
    // level has a soft waterline, not the cells' outline.
    let edge_fade = smoothstep(0.0, 0.15, column);
    return scene_out_premultiplied(vec4f(a * edge_fade, 1.0 - mix(1.0, m, edge_fade)), in.world);
}

// --- Pieces on the surface (D164) ---------------------------------------------------
//
// Lily pads and floating leaves: flat cut-outs lying on the water where they are
// placed, riding its swells (each corner at the surface's height there) and lit as a
// surface, drawn over the water so its reflections and depth show round them. Their
// slow sway is the shader's alone; nothing else reads it.

struct Decal {
    // x, 0, z, yaw
    place: vec4f,
    // metres across, the sway's phase, 0, 0
    size: vec4f,
}

@group(3) @binding(0) var<storage, read> decals: array<Decal>;
@group(3) @binding(1) var decal_image: texture_2d<f32>;
@group(3) @binding(2) var decal_sampler: sampler;

// How far a piece lies over the surface, so the surface never shows through it.
const DECAL_LIFT: f32 = 0.025;
// How far a piece sways either way about its middle, radians.
const DECAL_SWAY: f32 = 0.06;

struct DecalOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) uv: vec2f,
    @location(2) normal: vec3f,
}

// The swells' height at a world point, as the surface's vertices take it.
fn swell_at(xz: vec2f) -> f32 {
    let pr = profile_at(xz);
    let flow = flow_at(xz).rg * 2.0 - 1.0;
    let texel = depth_texel(xz);
    let level = textureLoad(levels, clamp(vec2i(round(xz - water.grid.x)), vec2i(0), vec2i(i32(water.grid.z) - 1)), 0).r;
    return swell_field(xz, flow, pr) * swell_amplitude(max(texel.r, 0.0), pr) * sheltered(texel.gb, level);
}

@vertex
fn vs_decal(@builtin(vertex_index) vid: u32, @builtin(instance_index) iid: u32) -> DecalOut {
    let d = decals[iid];
    // Two triangles over the unit square.
    var corners = array<vec2f, 6>(
        vec2f(0.0, 0.0), vec2f(1.0, 0.0), vec2f(0.0, 1.0),
        vec2f(0.0, 1.0), vec2f(1.0, 0.0), vec2f(1.0, 1.0),
    );
    let c = corners[vid];
    let yaw = d.place.w + sin(water_time() * 0.13 + d.size.y) * DECAL_SWAY;
    let cs = cos(yaw);
    let sn = sin(yaw);
    let local = (c - 0.5) * d.size.x;
    // Turned as a placed model is (`Ry(yaw)`).
    let xz = vec2f(d.place.x, d.place.z)
        + vec2f(local.x * cs + local.y * sn, -local.x * sn + local.y * cs);
    // The still surface under its middle (the surface's own levels), and the swells.
    let last = i32(water.grid.z) - 1;
    let cell = clamp(vec2i(round(vec2f(d.place.x, d.place.z) - water.grid.x)), vec2i(0), vec2i(last));
    let level = textureLoad(levels, cell, 0).r;
    let h = swell_at(xz);
    let e = 0.3;
    let hx = swell_at(xz + vec2f(e, 0.0));
    let hz = swell_at(xz + vec2f(0.0, e));
    var out: DecalOut;
    out.world = vec3f(xz.x, level + h + DECAL_LIFT, xz.y);
    out.uv = c;
    out.normal = normalize(vec3f(-(hx - h) / e, 1.0, -(hz - h) / e));
    out.clip = frame.view_proj * vec4f(out.world, 1.0);
    return out;
}

@fragment
fn fs_decal(in: DecalOut) -> SceneOut {
    let texel = textureSample(decal_image, decal_sampler, in.uv);
    // A soft cut at the edge: crisp up close, no shimmer far off.
    let aa = max(fwidth(texel.a), 0.02);
    let cover = smoothstep(0.5 - aa, 0.5 + aa, texel.a);
    if (cover < 0.004) {
        discard;
    }
    var surface: Surface;
    surface.position = in.world;
    surface.normal = normalize(in.normal);
    surface.albedo = texel.rgb;
    surface.roughness = 0.55;
    surface.metalness = 0.0;
    surface.occlusion = 1.0;
    surface.backside = 0.0;
    surface.specular = 1.0;
    surface.model = LIGHT_GROUND;
    let lit = surface_light(surface, normalize(frame.eye.xyz - in.world), in.clip.xy);
    return scene_out_premultiplied(vec4f(lit * cover, cover), in.world);
}

// --- Unreal's Single Layer Water (D182, under trial) ----------------------------------
// Under the Unreal lighting model a water profile's `unreal` look replaces everything above:
// Unreal 4.26's Single Layer Water, its formulas as its base pass has them. The surface
// only reflects (its diffuse is off on the top side); under it lies
// the column: what the scene holds behind the water, refracted, dimmed through the water
// and lit by the sun scattering in it. Shallow and deep are one formula: the water's depth.
// Unreal's units are centimetres; these are metres. Unreal's world (x, y, z up) is ours as
// (-z, x, y).

struct UnrealWater {
    // rgb: absorption per metre; w: the phase's anisotropy
    absorption: vec4f,
    // rgb: scattering per metre; w: the surface's specular (Unreal's, 0.5 the usual)
    scattering: vec4f,
    // the refraction index near and far, the distance it fades over, unused
    refraction: vec4f,
    // roughness, Fresnel roughness, the bend towards the view, the ripples' scroll speed
    surface: vec4f,
    // the ripples' scale near and far, where far starts and the distance it comes in over
    ripples: vec4f,
    // the ripples' strength near, the distant normal's strength at Fresnel 0 and 1, its power
    strength: vec4f,
}

@group(3) @binding(3) var<uniform> unreal_water: UnrealWater;
@group(3) @binding(4) var unreal_ripples: texture_2d<f32>;
@group(3) @binding(5) var unreal_repeat: sampler;
// the scene without the water, and its view depth (encoded as `encode_depth`)
@group(3) @binding(6) var unreal_scene: texture_2d<f32>;
@group(3) @binding(7) var unreal_depth: texture_2d<f32>;

fn unreal_depth_at(uv: vec2f) -> f32 {
    let d = textureSampleLevel(unreal_depth, clamp_linear, uv, 0.0);
    return d.r + d.g;
}

// Unreal's environment BRDF (Karis's fit of their table): F0 times its scale plus its bias
// times F90.
fn unreal_env_brdf(f0: f32, f90: f32, roughness: f32, nv: f32) -> f32 {
    let c0 = vec4f(-1.0, -0.0275, -0.572, 0.022);
    let c1 = vec4f(1.0, 0.0425, 1.04, -0.04);
    let r = roughness * c0 + c1;
    let a004 = min(r.x * r.x, exp2(-9.28 * nv)) * r.x + r.y;
    let ab = vec2f(-1.04, 1.04) * a004 + r.zw;
    return f0 * ab.x + ab.y * f90;
}

@fragment
fn fs_unreal(in: VsOut) -> SceneOut {
    let uw = unreal_water;
    let world = in.world;
    let view = normalize(frame.eye.xyz - world);
    let depth = view_depth(world);
    // the tangent frame of a level surface, as theirs (x, y, z up) in ours
    let t_axis = vec3f(0.0, 0.0, -1.0);
    let b_axis = vec3f(1.0, 0.0, 0.0);
    let n_axis = vec3f(0.0, 1.0, 0.0);
    // -- the ripples: the tiling normal three times at golden-ratio offsets, scrolling;
    //    a coarser scale beyond where far starts
    let pan = frame.eye.w * uw.surface.w;
    let far = clamp((depth - uw.ripples.z) / uw.ripples.w, 0.0, 1.0);
    let scale = mix(uw.ripples.x, uw.ripples.y, ceil(far));
    let u = vec2f(-world.z, world.x) / scale;
    let a = textureSample(unreal_ripples, unreal_repeat, u + pan * 0.1);
    let b = textureSample(unreal_ripples, unreal_repeat, (u + vec2f(0.4181, 0.3548)) * 0.618047 + pan * vec2f(-0.1, -0.1));
    let c = textureSample(unreal_ripples, unreal_repeat, (u + vec2f(0.864861, 0.148384)) * 0.809 + pan * vec2f(-0.1, 0.1));
    let nx = (b.y + a.y + c.y) / 3.0 - 0.5;
    let nz = (b.x + a.x + c.x) / 3.0 - 0.5;
    let near = uw.strength.x * (1.0 - clamp(depth / uw.ripples.z, 0.0, 1.0));
    // (the wave normal's encoding round trip leaves this much without waves)
    let leftover = fract(vec3f(1.01, 2.01, 1.01) * 0.49505) * 2.02 - vec3f(1.01, 2.01, 1.01);
    var n7 = vec3f(near * nx, 1.0, near * nz) + leftover;
    // -- far off, a distant normal whose strength rises with Fresnel
    let fresnel = pow(max(1.0 - max(view.y, 0.0), 1e-4), uw.strength.w) * 0.96 + 0.04;
    let strength = mix(uw.strength.y, uw.strength.z, fresnel);
    n7 = mix(n7, normalize(vec3f(nx, 1.0 / strength, nz)), far);
    // -- the bend: a rotation towards the view's forward axis (`BendNormalsAmount`)
    let forward = normalize(vec3f(frame.view_proj[0].w, frame.view_proj[1].w, frame.view_proj[2].w));
    // (Unreal's sums of x and z run over its axes: its x + z is our y - z)
    let r10 = normalize(vec3f(dot(b_axis, forward), dot(n_axis, forward), dot(t_axis, forward)));
    let r11 = normalize(vec3f(b_axis.y - b_axis.z, n_axis.y - n_axis.z, t_axis.y - t_axis.z));
    let s = normalize(r10 + r11).yxz;
    let cos_frame = clamp(s.x, 0.0, 1.0);
    let ax = vec3f(normalize(vec2f(-s.y, s.z)), 0.0);
    let bend = uw.surface.z;
    let sin_a = sqrt(1.0 - cos_frame * cos_frame) * bend;
    let cos_a = bend * (cos_frame - 1.0) + 1.0;
    let cross_part = vec3f(ax.y * n7.y - n7.x * ax.z, ax.z * n7.z - n7.y * ax.x, ax.x * n7.x - n7.z * ax.y);
    let rotated = n7.zxy * cos_a + cross_part * sin_a;
    let along = ax.y * n7.x + ax.x * n7.z;
    let t7 = normalize(along * ax * (1.0 - cos_a) + rotated);
    let normal = normalize(t7.x * t_axis + t7.y * b_axis + t7.z * n_axis);
    // -- the surface: mirror-like, its roughness rising towards grazing (at least 0.1)
    let nv = dot(normal, view);
    let grazing = pow(max(abs(1.0 - max(nv, 0.0)), 1e-4), 5.0);
    let roughness = clamp(max(mix(uw.surface.x, uw.surface.y, grazing), 0.1), 0.0, 1.0);
    let f0 = 0.08 * uw.scattering.w;
    var sf: Surface;
    sf.position = world;
    sf.normal = normal;
    sf.albedo = vec3f(0.0);
    sf.roughness = roughness;
    sf.metalness = 0.0;
    sf.occlusion = 1.0;
    sf.backside = 0.0;
    sf.specular = f0 / 0.04;
    // lit as theirs (a movable primitive): the volumetric lightmap, the live shadow
    sf.model = LIGHT_STANDARD;
    sf.static_shadow = -1.0;
    let surface = surface_light(sf, view, in.clip.xy);
    // -- the column: the scene behind, refracted by the normal against the level's
    let uv = in.clip.xy * frame.viewport.zw;
    let lo = 0.5 * frame.viewport.zw;
    let hi = vec2f(1.0) - lo;
    let behind = unreal_depth_at(clamp(uv, lo, hi));
    let ior = mix(uw.refraction.x, uw.refraction.y, clamp(depth / uw.refraction.z, 0.0, 1.0));
    let cn = (frame.view_proj * vec4f(normal, 0.0)).xy;
    let cv = (frame.view_proj * vec4f(n_axis, 0.0)).xy;
    var offset = (cv - cn) * (ior - 1.0) * frame.viewport.xy * vec2f(0.00023, -0.00023);
    // (theirs fades the offset in over the first centimetre of water and the first 30)
    offset *= clamp((behind - depth) * 100.0, 0.0, 1.0) * 4.0;
    offset *= clamp((behind - depth) * (100.0 / 30.0), 0.0, 1.0);
    var ruv = clamp(uv + offset, lo, hi);
    var refracted_depth = unreal_depth_at(ruv);
    // what the refraction would show stands in front of the water: the unrefracted point
    if (refracted_depth < depth) {
        ruv = clamp(uv, lo, hi);
        refracted_depth = behind;
    }
    let thickness = max(refracted_depth - depth, 0.0);
    let scatter = uw.scattering.rgb;
    let extinction = max(scatter + uw.absorption.rgb, vec3f(1e-5));
    // the sun scattered towards the eye along the refracted view ray (Schlick's phase)
    let eta = 1.0 / (2.0 / (1.0 - sqrt(f0)) - 1.0);
    let k2 = 1.0 - eta * eta * (1.0 - nv * nv);
    let t = eta * nv + select(1.0, -1.0, nv >= 0.0) * sqrt(max(k2, 0.0));
    let ray = t * normal - view * eta;
    let g = clamp(uw.absorption.w, -1.0, 1.0);
    let k = 1.55 * g - 0.55 * g * g * g;
    let cos_sun = dot(-frame.sun_direction.xyz, ray);
    let phase = (1.0 - k * k) / (12.5664 * (1.0 + k * cos_sun) * (1.0 + k * cos_sun));
    let visibility = stationary_shadow(sf, normal, in.clip.xy);
    let sun = frame.sun.rgb * PI * phase * visibility;
    // the bottom along this pixel's ray at the refracted depth: how far under the surface
    let dir = -view;
    let bottom = frame.eye.xyz + dir * (refracted_depth / max(dot(dir, forward), 1e-4));
    let below = max(world.y - bottom.y, 0.0);
    let seen = textureSampleLevel(unreal_scene, clamp_linear, ruv, 0.0).rgb * exp(-extinction * below);
    let through = exp(-extinction * thickness);
    let scattered = sun * scatter;
    let env = unreal_env_brdf(f0, clamp(50.0 * f0, 0.0, 1.0), roughness, max(nv, 0.0));
    let column = (scattered - scattered * through) / extinction * (1.0 - env) + seen * through;
    return scene_out(vec4f(surface + column, 1.0), world);
}
