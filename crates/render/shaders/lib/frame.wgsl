// Per-frame values every pass sees (group 0). Mirrors `FrameUniform` in frame.rs.

struct Frame {
    view_proj: mat4x4f,
    shadow_matrix: mat4x4f,
    // xyz: camera position; w: seconds (wind, canopy drift)
    eye: vec4f,
    // width, height, 1/width, 1/height
    viewport: vec4f,
    // xyz towards the sun; w: shadows enabled (0/1)
    sun_direction: vec4f,
    // rgb: linear sun irradiance (after canopy clouds)
    sun: vec4f,
    ambient: vec4f,
    // rgb: the sky's fill from above (the hemisphere, none from below)
    sky: vec4f,
    probe_up: vec4f,
    probe_side: vec4f,
    probe_down: vec4f,
    // environment radiance, order-2 spherical harmonics (y up), times its intensity
    environment: array<vec4f, 9>,
    // x: 1/scale, y: height, z: strength, w: enabled
    canopy: vec4f,
    // xy: drift offset in pattern units, z: share of the shade on the sky's light
    canopy_offset: vec4f,
    // x: 1/resolution, y: filter radius (texels), z: normal offset (world), w: depth bias
    shadow: vec4f,
    // rgb: background; w: view fade (0 at RTS pitches, 1 near the horizon)
    background: vec4f,
    // rgb: haze colour; haze_range x: start, y: end, z: frost (0–1), w: the giants'
    // shadow ceiling (metres over their base)
    haze: vec4f,
    haze_range: vec4f,
    // x: point light count; y: terms a capture measures without (audit.rs, 0 in play)
    counts: vec4u,
    // x: 1 / fog size, y: fog on (0/1), z: fog size
    fog: vec4f,
    // x: scenery cutaway on (0/1)
    cutaway: vec4f,
    // The light on live models alone (D121, `light.units`): rgb the key, w 1 when set;
    // xyz towards the key, w 1 when it is the sun (shadowed, under the canopy); rgb the
    // fill.
    unit_key: vec4f,
    unit_key_direction: vec4f,
    unit_fill: vec4f,
    // The world fog (world_fog.rs). x: style (0 none, 1 linear, 2 exponential,
    // 3 exponential squared), y: start, z: end (linear) or density, w: most
    distance_fog: vec4f,
    // rgb: colour; w: 1 when surfaces mix with the fog in display values
    distance_fog_color: vec4f,
    // x: density, y: top (world height), z: falloff, w: most (0: none)
    height_fog: vec4f,
    height_fog_color: vec4f,
    // rgb: the abyss colour of the world's voids; w: metres it fades over (0: no voids)
    abyss: vec4f,
    // x: world x and z of the abyss's vertex 0; y: 1 / its vertices per side
    abyss_grid: vec4f,
    // The water medium (shade.rs): x world x and z of its vertex 0, y 1 / its vertices
    // per side, z 1 with water, w the highest water level
    water: vec4f,
}

// A water profile (water/mod.rs, `profile_rows`).
struct WaterProfile {
    // rgb shallow colour (linear), a clarity
    shallow: vec4f,
    // rgb deep colour, a reflection strength
    deep: vec4f,
    // ripple scale, ripple strength, caustic strength, foam strength
    effects: vec4f,
    // cloud strength, flow speed, glint, 0
    extra: vec4f,
    // swell height, length, speed, depth end
    swell: vec4f,
    // depth start, shallow strength, shore width, crest strength
    shore: vec4f,
    // frozen water: shelf width (m), floes, cracks, 0 (none when the width is 0)
    ice: vec4f,
    // rgb the ice's colour (linear)
    ice_color: vec4f,
    // rgb the reflected sky's zenith (linear), a its cloud cover
    sky_zenith: vec4f,
    // rgb the reflected sky's horizon, a 1 when the water reflects its own sky (else the
    // shared woodland cube)
    sky_horizon: vec4f,
    // rgb the banks' and walls' colour in the reflection
    bank: vec4f,
    // rgb the foam's colour, a floating motes (0 none, 1 many)
    foam: vec4f,
}

struct PointLight {
    // xyz position, w range
    position: vec4f,
    // rgb linear colour × intensity; w 1: linear falloff (scenery), 2: Warcraft's
    // (linear in display values, no 1/π), 0: inverse square
    color: vec4f,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var shadow_map: texture_depth_2d;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;
@group(0) @binding(3) var canopy_pattern: texture_2d<f32>;
@group(0) @binding(4) var repeat_sampler: sampler;
// The frame's point lights and a grid over the ground that lists, per cell, the lights
// whose range reaches it (frame.rs, `LightGrid`).
struct Lights {
    list: array<PointLight, 256>,
    // xy: world x, z of the grid's corner; z: cells per world unit
    grid: vec4f,
    // columns, rows
    size: vec4u,
    // per cell, two vec4u: bit i of the 256 set when light i may reach it
    cells: array<vec4u>,
}

@group(0) @binding(5) var<storage, read> lights: Lights;
@group(0) @binding(6) var fog_map: texture_2d<f32>;
@group(0) @binding(7) var fog_sampler: sampler;
// Scenery cutaway mask (cutaway.rs): r the covering unit's view depth, g its weight.
@group(0) @binding(8) var cutaway_mask: texture_2d<f32>;
// The world's frame shade (shade.rs): 0 lit as authored, 1 black; per terrain vertex.
@group(0) @binding(9) var shade_map: texture_2d<f32>;
// The world's voids (shade.rs): r the rim of the ledge over a void, g 1 on and in a void;
// per terrain vertex.
@group(0) @binding(10) var abyss_map: texture_2d<f32>;
// The water as a medium (shade.rs): r the water's level, g its profile slot, b the
// distance to the nearest bank (metres); per terrain vertex, the level reaching a little
// past the water's edge.
@group(0) @binding(11) var water_medium: texture_2d<f32>;
@group(0) @binding(12) var<storage, read> water_profiles: array<WaterProfile>;

// How close to the horizon the camera looks: 0 at RTS pitches, 1 for close cameras.
fn view_fade() -> f32 {
    return frame.background.w;
}

// How frosted the biome's scenery is (0–1).
fn frost_amount() -> f32 {
    return frame.haze_range.z;
}

// Rime over `albedo` on a surface facing `n`: upward faces whiten, sides keep a dusting.
fn frosted(albedo: vec3f, n: vec3f, world: vec3f, amount: f32) -> vec3f {
    if (amount <= 0.0) {
        return albedo;
    }
    let cover = smoothstep(0.35, 0.95, n.y) * 0.75 + 0.08;
    let rime = vec3f(0.80, 0.85, 0.90);
    return mix(albedo, rime, clamp(amount * cover, 0.0, 1.0));
}

fn time_seconds() -> f32 {
    return frame.eye.w;
}

// What an opaque surface writes in the forward pass: colour, and its linear view depth
// split into a half-precision value and the remainder (targets.rs, LINEAR_DEPTH_FORMAT).
struct SceneOut {
    @location(0) color: vec4f,
    @location(1) depth: vec2f,
}

fn encode_depth(d: f32) -> vec2f {
    // Keep 11 significant bits (exact in half precision); the remainder is far smaller.
    let hi = bitcast<f32>(bitcast<u32>(d) & 0xffffe000u);
    return vec2f(hi, d - hi);
}

// Distance of `world` along the camera's view direction (clip w).
fn view_depth(world: vec3f) -> f32 {
    return (frame.view_proj * vec4f(world, 1.0)).w;
}

// The fog of war's light at a world position: 1 in sight, about 0.35 explored, 0
// unexplored or outside the map (old `FogOfWar`); 1 everywhere without fog.
fn fog_light(world: vec3f) -> f32 {
    if (frame.fog.y < 0.5) {
        return 1.0;
    }
    let uv = (world.xz + 0.5) * frame.fog.x;
    let inside = clamp(uv, vec2f(0.0), vec2f(1.0));
    let fog = textureSampleLevel(fog_map, fog_sampler, inside, 0.0).r;
    // Beyond the map nobody can explore: the surrounding forest comes out of the edge's
    // fog over its first ring's clearance, so close cameras see it.
    let outside = length((uv - inside) * frame.fog.z);
    return mix(fog, 1.0, smoothstep(8.0, 48.0, outside));
}

// The old fog look: explored ground desaturates and cools, unexplored goes black.
fn apply_fog(world: vec3f, color: vec3f) -> vec3f {
    if (frame.fog.y < 0.5) {
        return color;
    }
    let light = fog_light(world);
    let gray = dot(color, vec3f(0.2126, 0.7152, 0.0722));
    return mix(vec3f(gray) * vec3f(0.82, 0.91, 1.0), color, smoothstep(0.25, 0.85, light)) * light;
}

// How much of a surface's light the map's frame shade leaves at a world position: the
// painted darkening that keeps a map's non-playable frame below its playable ground.
fn frame_shade(world: vec3f) -> f32 {
    if (frame.cutaway.y < 0.5 || (frame.counts.y & 4u) != 0u) {
        return 1.0;
    }
    let uv = (world.xz - frame.cutaway.z + 0.5) * frame.cutaway.w;
    return 1.0 - textureSampleLevel(shade_map, fog_sampler, uv, 0.0).r;
}

// Optical depth of the height fog between the eye and `world`: its density integrated
// along the ray, full at and below its top, falling by e every `falloff` metres above
// (world_fog.rs, `height_depth`).
fn height_fog_depth(world: vec3f) -> f32 {
    let h = frame.height_fog;
    let eye = frame.eye.xyz;
    let a = eye.y - h.y;
    let b = world.y - h.y;
    let rise = b - a;
    let span = distance(world, eye);
    if (abs(rise) < 0.05) {
        let mid = (a + b) * 0.5;
        return h.x * span * select(exp(-mid / h.z), 1.0, mid <= 0.0);
    }
    let ca = select(h.z * (1.0 - exp(-a / h.z)), a, a <= 0.0);
    let cb = select(h.z * (1.0 - exp(-b / h.z)), b, b <= 0.0);
    return h.x * span * (cb - ca) / rise;
}

// The world fog between the eye and `world` (D118): rgb the fog's own light, a what is
// left of the surface's. (0, 1) without fog.
fn world_fog(world: vec3f) -> vec4f {
    var add = vec3f(0.0);
    var keep = 1.0;
    let d = frame.distance_fog;
    if (d.x > 0.5) {
        let x = max(distance(world, frame.eye.xyz) - d.y, 0.0);
        var f = 0.0;
        if (d.x < 1.5) {
            f = clamp(x / max(d.z - d.y, 0.001), 0.0, 1.0);
        } else if (d.x < 2.5) {
            f = 1.0 - exp(-d.z * x);
        } else {
            let t = d.z * x;
            f = 1.0 - exp(-t * t);
        }
        f *= d.w;
        add = frame.distance_fog_color.rgb * f;
        keep = 1.0 - f;
    }
    if (frame.height_fog.w > 0.0) {
        let f = (1.0 - exp(-max(height_fog_depth(world), 0.0))) * frame.height_fog.w;
        add = add * (1.0 - f) + frame.height_fog_color.rgb * f;
        keep *= 1.0 - f;
    }
    return vec4f(add, keep);
}

// What fills the world below its ground (a void's abyss): the height fog's colour, else
// the distance fog's, else the background (world_fog.rs, `abyss`).
fn abyss_color() -> vec3f {
    if (frame.height_fog.w > 0.0) {
        return frame.height_fog_color.rgb;
    }
    if (frame.distance_fog.x > 0.5) {
        return frame.distance_fog_color.rgb;
    }
    return frame.background.rgb;
}

// An opaque or alpha-blended (straight alpha) colour seen through the world fog: mixed in
// linear light, or in display values as Warcraft III does (world_fog.rs, `FogBlend`), so a
// fogged dark place stays dark.
fn fogged(world: vec3f, color: vec3f) -> vec3f {
    let fog = world_fog(world);
    if (frame.distance_fog_color.w > 0.5) {
        let share = 1.0 - fog.a;
        if (share <= 0.0) {
            return color;
        }
        let g = 1.0 / 2.2;
        let mixed = mix(pow(max(color, vec3f(0.0)), vec3f(g)), pow(fog.rgb / share, vec3f(g)), share);
        return pow(mixed, vec3f(2.2));
    }
    return color * fog.a + fog.rgb;
}

// A premultiplied colour covering `coverage` of what is behind it seen through the world
// fog: additive light (coverage 0) only dims, it never takes the fog's colour.
fn fogged_premultiplied(world: vec3f, color: vec3f, coverage: f32) -> vec3f {
    let fog = world_fog(world);
    return color * fog.a + fog.rgb * coverage;
}

// The rim of the ledge over a void at a world position, and the share of void there (1
// on and inside a void, 0 off the voids).
fn abyss_at(world: vec3f) -> vec2f {
    let uv = (world.xz - frame.abyss_grid.x + 0.5) * frame.abyss_grid.y;
    return textureSampleLevel(abyss_map, fog_sampler, uv, 0.0).rg;
}

// How far a world position has sunk into a void's abyss: 0 above its ledge's rim (and off
// the voids), 1 once `fade` metres under it.
fn abyss_depth(world: vec3f) -> f32 {
    if (frame.abyss.w <= 0.0) {
        return 0.0;
    }
    let at = abyss_at(world);
    return at.g * smoothstep(0.0, frame.abyss.w, at.r - world.y);
}

// Whether the ground at a world position lies wholly in a void, where none is drawn: 1
// there (the abyss's colour takes it), 0 elsewhere.
fn void_ground(world: vec3f) -> f32 {
    if (frame.abyss.w <= 0.0) {
        return 0.0;
    }
    return step(0.999, abyss_at(world).g);
}

// A surface's colour sunk into the abyss.
fn into_abyss(world: vec3f, color: vec3f) -> vec3f {
    return mix(color, frame.abyss.rgb, abyss_depth(world));
}

// The sun's shadow on water (1 lit, 0 shadowed; 1 without shadows or outside the map),
// soft: eight filtered compares over a disk about five
// shadow texels wide, so the jagged silhouettes of rock never print as cell-like steps
// on the water's flat face.
fn soft_sun_shadow_at(world: vec3f) -> f32 {
    if (frame.sun_direction.w < 0.5) {
        return 1.0;
    }
    let clip = frame.shadow_matrix * vec4f(world, 1.0);
    let uv = clip.xy * vec2f(0.5, -0.5) + 0.5;
    if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0)) || clip.z >= 1.0) {
        return 1.0;
    }
    let reach = frame.shadow.x * 5.0;
    var lit = 0.0;
    for (var k = 0; k < 8; k++) {
        let a = f32(k) * 2.3999632;
        let r = sqrt((f32(k) + 0.5) / 8.0) * reach;
        let o = vec2f(cos(a), sin(a)) * r;
        lit += textureSampleCompareLevel(shadow_map, shadow_sampler, uv + o, clip.z - frame.shadow.w * 2.0);
    }
    return lit / 8.0;
}

// How wide a shadow's edge spreads in a water's body (metres across the surface).
const WATER_SHADE_REACH: f32 = 2.6;

// The sun's shadow as a water's body takes it at `world`, a point on its surface (1 lit,
// 0 shadowed): light scatters in water, so a shadow's edge is a broad, soft gradient
// there and no silhouette prints on it. Sixteen filtered compares over a disk on the
// surface.
fn water_shade_at(world: vec3f) -> f32 {
    if (frame.sun_direction.w < 0.5) {
        return 1.0;
    }
    let clip = (frame.shadow_matrix * vec4f(world, 1.0)).xyz;
    let ex = (frame.shadow_matrix * vec4f(WATER_SHADE_REACH, 0.0, 0.0, 0.0)).xyz;
    let ez = (frame.shadow_matrix * vec4f(0.0, 0.0, WATER_SHADE_REACH, 0.0)).xyz;
    var lit = 0.0;
    for (var k = 0; k < 16; k++) {
        let a = f32(k) * 2.3999632;
        let r = sqrt((f32(k) + 0.5) / 16.0);
        let c = clip + (ex * cos(a) + ez * sin(a)) * r;
        let uv = c.xy * vec2f(0.5, -0.5) + 0.5;
        let tap = textureSampleCompareLevel(shadow_map, shadow_sampler, uv, c.z - frame.shadow.w * 2.0);
        lit += select(tap, 1.0, any(uv < vec2f(0.0)) || any(uv > vec2f(1.0)) || c.z >= 1.0);
    }
    return lit / 16.0;
}

// The light in a water's body, normalised to sunlit water: 1 in full sun, less in the
// sun's shadow at `surface` (a point on the water's surface). Grey: the light scattered
// in the water keeps the water's own colour (a violet dusk never turns it violet), and
// a tenth of the sun's share reaches the shade from the open water around (D132).
fn water_body_light(surface: vec3f) -> vec3f {
    let luma = vec3f(0.2126, 0.7152, 0.0722);
    let sun = dot(frame.sun.rgb, luma) * 0.31831 * max(frame.sun_direction.y, 0.0);
    let ambient = dot(frame.ambient.rgb, luma) * 0.6;
    let shade = water_shade_at(surface);
    return vec3f((sun * mix(0.1, 1.0, shade) + ambient) / max(sun + ambient, 0.001));
}

// How far from a bank its shallows pale the water (metres, to 1/e).
const SHELF_REACH: f32 = 3.0;

// How far over the waterline a surface is damp (metres).
const WET_REACH: f32 = 0.12;

// Value noise from a sine hash (0–1), for the few fragments on a waterline.
fn waterline_noise(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let h = fract(sin(vec4f(
        dot(i, vec2f(127.1, 311.7)),
        dot(i + vec2f(1.0, 0.0), vec2f(127.1, 311.7)),
        dot(i + vec2f(0.0, 1.0), vec2f(127.1, 311.7)),
        dot(i + vec2f(1.0, 1.0), vec2f(127.1, 311.7)),
    )) * 43758.5453);
    return mix(mix(h.x, h.y, u.x), mix(h.z, h.w, u.x), u.y);
}

struct Sunk {
    color: vec3f,
    // Where the eye's ray to the surface leaves the air: the point itself, or where the
    // ray enters the water over it. The world's fog lies in the air, up to there.
    air: vec3f,
}

// A surface at `world` seen through the water over it (D126, D132): along the view under
// the level it fades towards the water's body colour, its own light dimmed by the water
// over it and the water between it and the eye (half each, so a bed seen from above
// darkens as with its depth and a wall standing into the water as it goes down). What
// the water touches is wet, darker and deeper in colour, from a damp band just over the
// waterline down, and on calm water foam or scum clings to it along the waterline. Well
// above the water, or with none, the colour is as it was.
fn under_water(world: vec3f, color: vec3f) -> Sunk {
    if (frame.water.z < 0.5 || world.y >= frame.water.w + WET_REACH) {
        return Sunk(color, world);
    }
    let uv = (world.xz - frame.water.x + 0.5) * frame.water.y;
    let medium = textureSampleLevel(water_medium, fog_sampler, uv, 0.0).rg;
    let below = medium.r - world.y;
    if (below <= -WET_REACH || any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) {
        return Sunk(color, world);
    }
    let pr = water_profiles[min(u32(medium.g + 0.5), arrayLength(&water_profiles) - 1u)];
    let wet = smoothstep(-WET_REACH, 0.03, below);
    let grey = dot(color, vec3f(0.2126, 0.7152, 0.0722));
    var seen = mix(color, max(vec3f(grey) + (color - grey) * 1.1, vec3f(0.0)) * 0.6, wet);
    // The waterline's fringe: a thin broken line in the foam's colour, thicker in places.
    // Swells wash it off (the level here is the still water's).
    let cling = pr.effects.w * (1.0 - smoothstep(0.05, 0.12, pr.swell.x));
    if (cling > 0.0 && abs(below) < 0.14) {
        let n = waterline_noise(world.xz * 1.7 + world.y * 0.6);
        let fine = waterline_noise(world.xz * 7.3 + world.y * 2.0);
        let reach = 0.015 + 0.11 * smoothstep(0.45, 0.85, n) * (0.4 + 0.6 * fine);
        let line = (1.0 - smoothstep(reach * 0.5, reach, abs(below + 0.01))) * smoothstep(0.15, 0.5, n + fine * 0.3);
        let foam = pr.foam.rgb * water_body_light(vec3f(world.x, medium.r, world.z));
        seen = mix(seen, foam, line * clamp(cling * 4.0, 0.0, 0.9));
    }
    if (below <= 0.0) {
        return Sunk(seen, world);
    }
    let ray = world - frame.eye.xyz;
    let down = max(-ray.y / max(length(ray), 0.001), 0.08);
    let along = below / down;
    // Gentle near the surface (rock just under it keeps its colour and shading, a little
    // tinted), then the full absorption with depth: no line at the waterline.
    let way = 0.5 * (along + below);
    let path = way * way / (way + 0.8);
    let clarity = max(0.2, pr.shallow.a);
    let through = exp(-path / clarity * vec3f(1.7, 0.9, 0.65));
    let surface = world - ray * (along / max(length(ray), 0.001));
    // The shallows at a bank's foot: the body pales towards its shallow colour by the
    // distance to the bank (so no cell or step shows), more along parts of a bank. In
    // the body, so rock just under the surface still shows and sinks into the glow.
    let bank = textureSampleLevel(water_medium, fog_sampler, (surface.xz - frame.water.x + 0.5) * frame.water.y, 0.0).b;
    let shelf = exp(-bank / SHELF_REACH) * mix(0.4, 1.0, smoothstep(0.25, 0.6, waterline_noise(surface.xz * 0.085 + 23.0)));
    let deep = mix(pr.shallow.rgb, pr.deep.rgb, 1.0 - exp(-path / (clarity * 1.5)));
    let body = mix(deep, pr.shallow.rgb, shelf) * water_body_light(surface);
    // Within the shelf the water is milky: rock deeper than a hand sinks into the glow.
    let kept = through * (1.0 - shelf * (1.0 - exp(-path / 0.3)));
    return Sunk(seen * kept + body * (1.0 - kept), surface);
}

fn scene_out(color: vec4f, world: vec3f) -> SceneOut {
    var out: SceneOut;
    let sunk = under_water(world, color.rgb * frame_shade(world));
    out.color = vec4f(apply_fog(world, fogged(sunk.air, into_abyss(world, sunk.color))), color.a);
    out.depth = encode_depth(view_depth(world));
    return out;
}

// `scene_out` for premultiplied colour whose alpha is its coverage (water, decals,
// additive motes).
fn scene_out_premultiplied(color: vec4f, world: vec3f) -> SceneOut {
    var out: SceneOut;
    let shaded = color.rgb * frame_shade(world);
    let sunk = mix(shaded, frame.abyss.rgb * color.a, abyss_depth(world));
    let lit = fogged_premultiplied(world, sunk, color.a);
    out.color = vec4f(apply_fog(world, lit), color.a);
    out.depth = encode_depth(view_depth(world));
    return out;
}
