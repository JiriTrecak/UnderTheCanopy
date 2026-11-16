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
    // environment radiance, order-2 spherical harmonics (y up), times its intensity; the
    // first's w: the average brightness reflections are normalised by (the Unreal model, 0: none);
    // the second's and third's w, as bits: the screen occlusion's width in pixels (0: none)
    // and its first word in `volume_light`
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
    // x: point light count; y: terms a capture measures without (audit.rs, 0 in play);
    // z: 1 under the Unreal lighting model; w: the stationary sun's dynamic shadow distance in
    // metres (0: none)
    counts: vec4u,
    // x: 1 / fog size, y: fog on (0/1), z: fog size
    fog: vec4f,
    // x: scenery cutaway on (0/1); the shade texture (shade.rs): y the map paints a frame
    // shade (0/1), z world x and z of its vertex 0, w 1 / its vertices per side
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
    // The sun's width (`light.shadowSpread`). x: the filter radius, in the sun map's uv, a
    // shadow gains per unit of the map's depth between a caster and what it shades (0: one
    // width everywhere, `shadow.y`); y: the widest radius, uv
    penumbra: vec4f,
    // The canyons' shade (`light.canyonShade`). rgb: what the ambient light keeps where
    // the terrain hides the whole sky; w: its strength (0: none)
    canyon: vec4f,
    // The volume's baked light (landscape.rs `VolumeFile`): xyz its origin, w its step;
    // xyz its voxels along x, height and z, w 1 when there is one.
    volume: vec4f,
    volume_size: vec4f,
    // The fog slab (landscape.rs `FogVolumeFile`): xyz its box's low corner, w its
    // extinction per metre; xyz the high corner, w 1 when there is one; base, thickness,
    // soften, soften power; low colour, shape power; high colour, colour power; its shape
    // map's first word in `volume_light`, texels per side, the sun's scattering, the
    // phase's g; its uv axes; its centre (xy).
    fog_low: vec4f,
    fog_high: vec4f,
    fog_shape: vec4f,
    fog_color_low: vec4f,
    fog_color_high: vec4f,
    fog_map: vec4f,
    fog_axes: vec4f,
    fog_centre: vec4f,
    // The ground's material picture (landscape.rs `GroundPicture`): xy the world x and z of
    // its low corner, z 1 / its side in metres, w 1 when there is one.
    ground_picture: vec4f,
    // Unreal's shadow cascades (shadow.rs `cascades`): the far cascade's matrix (the near one
    // is `shadow_matrix`; the map's layers 1 and 0); x the view depth where the near cascade
    // starts to give way, y 1 / the depth it gives way over, z 1 with cascades; xy the near
    // and the far cascade's depth bias; cascades.w: 1 when the scene has one sample a pixel
    // (cut-outs then discard below half coverage: there is no alpha to coverage)
    shadow_matrix_far: mat4x4f,
    cascades: vec4f,
    cascade_bias: vec4f,
    // The ground's picture's coarse level, as `ground_picture` the fine one
    ground_picture_far: vec4f,
}

// Where the ground's picture (landscape.rs `GroundPicture`, Unreal's virtual texture of the
// ground's material) holds a point of the ground: its uv in the picture, which scrolls as a ring
// over the world (so the uv wraps), and its level (0 the fine, 1 the coarse); level -1 where
// neither level holds it yet.
fn ground_picture_at(xz: vec2f) -> vec3f {
    let fine = frame.ground_picture;
    if (fine.w > 0.5) {
        let q = (xz - fine.xy) * fine.z;
        if (all(q >= vec2f(0.0)) && all(q < vec2f(1.0))) {
            return vec3f(fract(xz * fine.z), 0.0);
        }
    }
    let coarse = frame.ground_picture_far;
    if (coarse.w > 0.5) {
        let q = (xz - coarse.xy) * coarse.z;
        if (all(q >= vec2f(0.0)) && all(q < vec2f(1.0))) {
            return vec3f(fract(xz * coarse.z), 1.0);
        }
    }
    return vec3f(0.0, 0.0, -1.0);
}

// A water profile (water/mod.rs, `profile_rows`).
struct WaterProfile {
    // rgb shallow colour (linear), a clarity
    shallow: vec4f,
    // rgb deep colour, a reflection strength
    deep: vec4f,
    // ripple scale, ripple strength, caustic strength, foam strength
    effects: vec4f,
    // cloud strength, flow speed, glint, the wind on its open water (0 none, D171)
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
    // rgb the banks' and walls' colour in the reflection, a darker patches in the body
    bank: vec4f,
    // rgb the foam's colour, a floating motes (0 none, 1 many)
    foam: vec4f,
    // rgb the caustics' colour (linear), a 1 when the profile sets it
    caustic: vec4f,
}

struct PointLight {
    // xyz position, w range
    position: vec4f,
    // rgb linear colour × intensity; w 1: linear falloff (scenery), 2: Warcraft's
    // (linear in display values, no 1/π), 0: inverse square
    color: vec4f,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var shadow_map: texture_depth_2d_array;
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
// distance to the nearest bank (metres), a that bank's height; per terrain vertex, the
// level reaching a little past the water's edge.
@group(0) @binding(11) var water_medium: texture_2d<f32>;
@group(0) @binding(12) var<storage, read> water_profiles: array<WaterProfile>;
@group(0) @binding(13) var<storage, read> volume_light: array<vec2u>;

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

// What the occlusion prepass records of a surface (occlusion.rs): its shading normal (0–1)
// and its view depth.
struct OcclusionOut {
    @location(0) normal: vec4f,
    @location(1) depth: vec4f,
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
    // (the Unreal model shows the fog of war in the final pass, post.wgsl)
    if (frame.fog.y < 0.5 || frame.counts.z == 1u) {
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
    if (frame.fog.y < 0.5 || frame.counts.z == 1u) {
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

// How deep in the terrain's canyons a world position lies (`light.canyonShade`, D135):
// 0 on open ground and at strength 0, towards 1 where walls, banks and hills hide the sky.
// The shade texture's texel says how much of the sky the ground hides from the ground
// here (g), how high that ground lies (b) and how far above it the hiding ground rises
// (a): a surface that far up is out of the canyon, with the whole sky again.
fn canyon_depth(world: vec3f) -> f32 {
    if (frame.canyon.w <= 0.0) {
        return 0.0;
    }
    let uv = (world.xz - frame.cutaway.z + 0.5) * frame.cutaway.w;
    let cover = textureSampleLevel(shade_map, fog_sampler, uv, 0.0);
    let hidden = cover.g * saturate(1.0 - (world.y - cover.b) / max(cover.a, 0.01));
    // Not the sky's true share (a wall's foot loses half its sky, a canyon is far
    // darker than half): nothing while little is hidden, so ground in sight of a far
    // wall stays plain, then quickly all the way to the tint.
    let depth = frame.canyon.w * hidden;
    return 1.0 - exp(-depth * depth);
}

// What the ambient light keeps at a world position in the canyons: 1 on open ground,
// towards the canyon's tint deep in them. Scales the sky's and the ambient's light, never
// the sun's: the shadow of a rock on open ground stays a plain shadow.
fn sky_light(world: vec3f) -> vec3f {
    return mix(vec3f(1.0), frame.canyon.rgb, canyon_depth(world));
}

// Ambient and sky light `light` (albedo included) in the canyons: deep in them it loses
// its colour to the canyon's tint at the tint's brightness, as the deep shade of a canyon
// floor reads grey and cool whatever stands on it.
fn canyon_light(light: vec3f, world: vec3f) -> vec3f {
    let deep = dot(light, vec3f(0.2126, 0.7152, 0.0722)) * frame.canyon.rgb;
    return mix(light, deep, canyon_depth(world));
}

// As `canyon_light`, for a surface facing `up` (its normal's y): the canyon's shade is the
// sky its ground loses, so it darkens what faces up; a face of the canyon's own wall is not
// darkened again by itself, keeping a fifth of it.
fn canyon_light_facing(light: vec3f, world: vec3f, up: f32) -> vec3f {
    let deep = dot(light, vec3f(0.2126, 0.7152, 0.0722)) * frame.canyon.rgb;
    let facing = mix(0.2, 1.0, smoothstep(0.0, 0.7, up));
    return mix(light, deep, canyon_depth(world) * facing);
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
    if (frame.fog_high.w > 0.5) {
        // the slab lies by the surfaces, behind the rest of the fog
        let v = fog_slab(world);
        add += v.rgb * keep;
        keep *= v.a;
    }
    return vec4f(add, keep);
}

fn occlusion_out(normal: vec3f, world: vec3f) -> OcclusionOut {
    return OcclusionOut(vec4f(normal * 0.5 + 0.5, 1.0), vec4f(view_depth(world), 0.0, 0.0, 1.0));
}

// The screen-space ambient occlusion of the pixel at `frag` (occlusion.wgsl; a word a pixel
// after the fog's shape map in `volume_light`): the share of ambient light it keeps, 1
// without.
fn screen_occlusion(frag: vec2f) -> f32 {
    let width = bitcast<u32>(frame.environment[1].w);
    if (width == 0u) {
        return 1.0;
    }
    let k = bitcast<u32>(frame.environment[2].w) + u32(frag.y) * width + u32(frag.x);
    let w = volume_light[k / 2u];
    return bitcast<f32>(select(w.x, w.y, (k & 1u) == 1u));
}

// One word of the fog slab's shape map (after the volume's light in `volume_light`).
fn fog_word(k: u32) -> f32 {
    let w = volume_light[k / 2u];
    return bitcast<f32>(select(w.x, w.y, (k & 1u) == 1u));
}

// The fog slab's shape map at world (x, z), bilinear, repeating.
fn fog_shape_at(xz: vec2f) -> f32 {
    let o = xz - frame.fog_centre.xy;
    let uv = vec2f(dot(frame.fog_axes.xy, o), dot(frame.fog_axes.zw, o)) + 0.5;
    let n = u32(frame.fog_map.y);
    let p = fract(uv) * f32(n) - 0.5;
    let i = vec2i(floor(p));
    let f = p - floor(p);
    let ni = i32(n);
    let x0 = u32((i.x + ni) % ni);
    let x1 = u32((i.x + 1 + ni) % ni);
    let y0 = u32((i.y + ni) % ni);
    let y1 = u32((i.y + 1 + ni) % ni);
    let base = u32(frame.fog_map.x);
    let a = mix(fog_word(base + y0 * n + x0), fog_word(base + y0 * n + x1), f.x);
    let b = mix(fog_word(base + y1 * n + x0), fog_word(base + y1 * n + x1), f.x);
    return mix(a, b, f.y);
}

// The fog slab between the eye and `world` (landscape.rs `FogVolumeFile`, Unreal's volume
// fog): rgb the light it scatters towards the eye, a what it leaves of the surface's.
fn fog_slab(world: vec3f) -> vec4f {
    let eye = frame.eye.xyz;
    let span = world - eye;
    let len = length(span);
    let dir = span / max(len, 1e-4);
    let inv = 1.0 / select(dir, vec3f(1e-6), abs(dir) < vec3f(1e-6));
    let t0 = (frame.fog_low.xyz - eye) * inv;
    let t1 = (frame.fog_high.xyz - eye) * inv;
    let near = max(max(min(t0.x, t1.x), min(t0.y, t1.y)), min(t0.z, t1.z));
    let far = min(min(max(t0.x, t1.x), max(t0.y, t1.y)), max(t0.z, t1.z));
    let a = max(near, 0.0);
    let b = min(far, len);
    if (b <= a) {
        return vec4f(0.0, 0.0, 0.0, 1.0);
    }
    const STEPS: u32 = 16u;
    let dt = (b - a) / f32(STEPS);
    // Henyey–Greenstein towards the eye, the sun's light times its scattering; the sky's
    // light scattered evenly is its mean radiance
    let g = frame.fog_map.w;
    let c = dot(frame.sun_direction.xyz, dir);
    let hg = (1.0 - g * g) / (12.566371 * pow(max(1.0 + g * g - 2.0 * g * c, 1e-4), 1.5));
    let light = frame.sun.rgb * hg * frame.fog_map.z + frame.environment[0].rgb * 0.282095;
    let height = max(frame.fog_high.y - frame.fog_low.y, 1e-3);
    let s = frame.fog_shape;
    // a fixed jitter per point keeps the steps from banding
    let jitter = fract(sin(dot(world.xz, vec2f(12.9898, 78.233))) * 43758.5453);
    var keep = 1.0;
    var add = vec3f(0.0);
    for (var i = 0u; i < STEPS; i++) {
        let p = eye + dir * (a + (f32(i) + jitter) * dt);
        let h = (p.y - frame.fog_low.y) / height;
        let shape = pow(max(fog_shape_at(p.xz), 0.0), frame.fog_color_low.w);
        let top = s.x + shape * s.y;
        let density = frame.fog_low.w * pow(clamp((top - h) / max(s.z, 1e-3), 0.0, 1.0), s.w);
        let up = pow(clamp(h / max(top, 1e-3), 0.0, 1.0), frame.fog_color_high.w);
        let albedo = mix(frame.fog_color_low.rgb, frame.fog_color_high.rgb, up);
        let through = exp(-density * dt);
        add += keep * albedo * light * (1.0 - through);
        keep *= through;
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

const VOGEL_TAPS: i32 = 8;

// The Vogel disk, unrotated: tap i at radius sqrt((i + 0.5) / 8) and angle i · 2.3999632
// (the golden angle). Each pixel rotates it by one angle, so a pixel evaluates one sine
// and one cosine instead of one per tap.
const VOGEL_DISK = array<vec2f, 8>(
    vec2f(0.250000000, 0.000000000),
    vec2f(-0.319290090, 0.292495877),
    vec2f(0.048872466, -0.556876541),
    vec2f(0.402444479, 0.524917557),
    vec2f(-0.738535114, -0.130636463),
    vec2f(0.699604932, -0.445031391),
    vec2f(-0.234004158, 0.870483805),
    vec2f(-0.446271308, -0.859268247),
);

// Fraction of the sun's map open at `depth` over a disk of `radius` around `uv`: the
// 8-tap Vogel disk turned by `angle`, each tap a hardware-filtered compare.
fn disk_sun_shadow(uv: vec2f, depth: f32, angle: f32, radius: f32) -> f32 {
    let c = cos(angle) * radius;
    let s = sin(angle) * radius;
    var lit = 0.0;
    for (var i = 0; i < VOGEL_TAPS; i++) {
        let d = VOGEL_DISK[i];
        let offset = vec2f(d.x * c - d.y * s, d.x * s + d.y * c);
        lit += textureSampleCompareLevel(shadow_map, shadow_sampler, uv + offset, 0, depth);
    }
    return lit / f32(VOGEL_TAPS);
}

const SEARCH_TAPS: i32 = 24;
const SEARCH_ROUNDS: i32 = 3;

// Where a point looks for its far casters: golden-angle turns at evenly spaced radii
// (z), so the middle of the disk, where low casters are found, is as well covered as
// its rim.
const SEARCH_DISK = array<vec3f, 24>(
    vec3f(0.020833333, 0.000000000, 0.020833333),
    vec3f(-0.046085555, 0.042218143, 0.062500000),
    vec3f(0.009106846, -0.103767817, 0.104166667),
    vec3f(0.088730667, 0.115733443, 0.145833333),
    vec3f(-0.184633779, -0.032659116, 0.187500000),
    vec3f(0.193360588, -0.123000179, 0.229166667),
    vec3f(-0.070309499, 0.261547833, 0.270833333),
    vec3f(-0.144033445, -0.277327634, 0.312500000),
    vec3f(0.332676292, 0.121492848, 0.354166667),
    vec3f(-0.365886783, 0.151032745, 0.395833333),
    vec3f(0.185432623, -0.396258744, 0.437500000),
    vec3f(0.143406852, 0.457203641, 0.479166667),
    vec3f(-0.450630839, -0.261149782, 0.520833333),
    vec3f(0.549380123, -0.120779679, 0.562500000),
    vec3f(-0.347474030, 0.494246052, 0.604166667),
    vec3f(-0.082996487, -0.640478163, 0.645833333),
    vec3f(0.525696185, 0.443057300, 0.687500000),
    vec3f(-0.728543998, 0.030127582, 0.729166667),
    vec3f(0.546389340, -0.543730372, 0.770833333),
    vec3f(-0.037530549, 0.811632742, 0.812500000),
    vec3f(-0.547272395, -0.655815233, 0.854166667),
    vec3f(0.887833016, 0.119456676, 0.895833333),
    vec3f(-0.769554691, 0.535436110, 0.937500000),
    vec3f(0.214908840, -0.955291344, 0.979166667),
);

const SPREAD_TAPS: i32 = 32;

// The Vogel disk of thirty-two taps (z: a tap's radius) for a shadow's wide edge. Its
// first sixteen taps, scaled by √2, are the disk of sixteen.
const SPREAD_DISK = array<vec3f, 32>(
    vec3f(0.125000000, 0.000000000, 0.125000000),
    vec3f(-0.159645045, 0.146247939, 0.216506351),
    vec3f(0.024436233, -0.278438271, 0.279508497),
    vec3f(0.201222239, 0.262458779, 0.330718914),
    vec3f(-0.369267557, -0.065318231, 0.375000000),
    vec3f(0.349802466, -0.222515696, 0.414578099),
    vec3f(-0.117002079, 0.435241902, 0.450693909),
    vec3f(-0.223135654, -0.429634123, 0.484122918),
    vec3f(0.484115115, 0.176798063, 0.515388203),
    vec3f(-0.503641108, 0.207895728, 0.544862368),
    vec3f(0.242788294, -0.518824483, 0.572821962),
    vec3f(0.179414374, 0.572001296, 0.599478940),
    vec3f(-0.540757006, -0.313379738, 0.625000000),
    vec3f(0.634369523, -0.139464360, 0.649519053),
    vec3f(-0.387145845, 0.550675126, 0.673145601),
    vec3f(-0.089439655, -0.690199644, 0.695970545),
    vec3f(0.549071757, 0.462758258, 0.718070331),
    vec3f(-0.738878471, 0.030554945, 0.739509973),
    vec3f(0.538955125, -0.536332335, 0.760345316),
    vec3f(-0.036058186, 0.779791515, 0.780624750),
    vec3f(-0.512817532, -0.614526792, 0.800390530),
    vec3f(0.812359593, 0.109301834, 0.819679816),
    vec3f(-0.688310640, 0.478908616, 0.838525492),
    vec3f(0.188086057, -0.836061382, 0.856956825),
    vec3f(0.435033266, 0.759191055, 0.875000000),
    vec3f(-0.850448411, -0.271316238, 0.892678554),
    vec3f(0.826102401, -0.381680263, 0.910013736),
    vec3f(-0.357888201, 0.855155562, 0.927024811),
    vec3f(-0.319407335, -0.888033757, 0.943729304),
    vec3f(0.849908636, 0.446688158, 0.960143218),
    vec3f(-0.944034646, 0.248844504, 0.976281209),
    vec3f(0.536595808, -0.834529771, 0.992156742),
);

// The sun's light past the far casters of a point of the sun's map (`uv`, `depth`), under
// a sun with a width (`frame.penumbra`): a caster hides the part of the sun's disk it
// covers as seen from the point, so its shadow's edge is as wide as the caster is far.
// A texel of the map hides sun only where its caster stands inside the sun's cone over
// the point (twice the cone, for casters at uneven depths): the point's own surface and
// low casters beside it never do, whatever the surface's shape. Twenty-four texels over
// the widest penumbra's disk find such casters and their mean distance, which sets the
// disk the sun's light is then counted over, sixteen or thirty-two texels. The search
// goes in three rounds of eight, each a full turn from the middle to the rim: open
// ground stops after the first, and so does a point all eight find covered, in full
// shadow without the count (most of a frame is one or the other; the dark end of the
// widest edges eases in a little for it). −1 where no far caster reaches the point, or
// only ones whose edge is no wider than `least`: the plain filter's shadow stands.
fn far_sun_shadow(uv: vec2f, depth: f32, angle: f32, least: f32) -> f32 {
    let reach = frame.penumbra.y;
    let cone = frame.penumbra.x * 2.0;
    let c = cos(angle);
    let s = sin(angle);
    let size = vec2f(textureDimensions(shadow_map));
    let last = vec2i(size) - vec2i(1);
    var casters = 0.0;
    var gap = 0.0;
    for (var lap = 0; lap < SEARCH_ROUNDS; lap++) {
        for (var i = SEARCH_ROUNDS - 1 - lap; i < SEARCH_TAPS; i += SEARCH_ROUNDS) {
            let d = SEARCH_DISK[i];
            let offset = vec2f(d.x * c - d.y * s, d.x * s + d.y * c) * reach;
            let over = depth - textureLoad(shadow_map, clamp(vec2i((uv + offset) * size), vec2i(0), last), 0, 0);
            if (over * cone >= d.z * reach) {
                casters += 1.0;
                gap += over;
            }
        }
        if (casters == 0.0) {
            return -1.0;
        }
        if (lap == 0 && casters == f32(SEARCH_TAPS / SEARCH_ROUNDS)) {
            return 0.0;
        }
    }
    let radius = min(gap / casters * frame.penumbra.x, reach);
    if (radius <= least) {
        return -1.0;
    }
    let wide = radius > reach * 0.25;
    let taps = select(SPREAD_TAPS / 2, SPREAD_TAPS, wide);
    let scale = select(1.41421356, 1.0, wide) * radius;
    var lit = 0.0;
    for (var i = 0; i < taps; i++) {
        let d = SPREAD_DISK[i];
        let offset = vec2f(d.x * c - d.y * s, d.x * s + d.y * c) * scale;
        let over = depth - textureLoad(shadow_map, clamp(vec2i((uv + offset) * size), vec2i(0), last), 0, 0);
        lit += select(1.0, 0.0, over * cone >= d.z * scale);
    }
    return lit / f32(taps);
}

// Fraction of sunlight reaching a point of the sun's map: the plain filter's disk of
// `radius`; under a sun with a width (`light.shadowSpread`) the far casters' wide edge
// (`far_sun_shadow`) times the low casters' sharp one. Low casters show in the map only
// where no far one covers them, on the lit half of a wide edge: their share of the
// plain disk's open texels is their shadow, fading out towards the middle of the edge.
fn sun_shadow(uv: vec2f, depth: f32, angle: f32, radius: f32) -> f32 {
    if (frame.penumbra.x > 0.0) {
        let far = far_sun_shadow(uv, depth, angle, radius);
        if (far >= 0.0) {
            let keep = clamp(far * 2.0 - 1.0, 0.0, 1.0);
            if (keep <= 0.0) {
                return far;
            }
            let all = disk_sun_shadow(uv, depth, angle, radius);
            let open = disk_sun_shadow(uv, depth - radius / frame.penumbra.x, angle, radius);
            let low = select(1.0, min(all / max(open, 0.001), 1.0), open > 0.0);
            return far * mix(1.0, low, keep);
        }
    }
    return disk_sun_shadow(uv, depth, angle, radius);
}

// The sun's shadow on water (1 lit, 0 shadowed; 1 without shadows or outside the map),
// soft: eight filtered compares over a disk about five
// shadow texels wide, so the jagged silhouettes of rock never print as cell-like steps
// on the water's flat face. Under a sun with a width its edge widens as on the ground.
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
    if (frame.penumbra.x > 0.0) {
        // Turned by the place, a finger's width a step: water has no pixel of its own here.
        let cell = floor(world.xz * 48.0);
        let angle = fract(52.9829189 * fract(dot(cell, vec2f(0.06711056, 0.00583715)))) * 6.2831853;
        return sun_shadow(uv, clip.z - frame.shadow.w * 2.0, angle, reach);
    }
    var lit = 0.0;
    for (var k = 0; k < 8; k++) {
        let a = f32(k) * 2.3999632;
        let r = sqrt((f32(k) + 0.5) / 8.0) * reach;
        let o = vec2f(cos(a), sin(a)) * r;
        lit += textureSampleCompareLevel(shadow_map, shadow_sampler, uv + o, 0, clip.z - frame.shadow.w * 2.0);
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
        let tap = textureSampleCompareLevel(shadow_map, shadow_sampler, uv, 0, c.z - frame.shadow.w * 2.0);
        lit += select(tap, 1.0, any(uv < vec2f(0.0)) || any(uv > vec2f(1.0)) || c.z >= 1.0);
    }
    return lit / 16.0;
}

// The daylight water profiles' colours are written for: the luminance of a desert
// afternoon's sun on flat water and its ambient. Water is lit as every surface is, so
// under dimmer light (a dusk, a night, an atmosphere that lowers its light and raises
// the exposure) it is darker by as much (D132).
const WATER_DAYLIGHT: f32 = 2.24;

// The light in a water's body, relative to that daylight, at `surface` (a point on the
// water's surface): less in the sun's shadow there. Grey: the light scattered in the
// water keeps the water's own colour (a violet dusk never turns it violet), and a tenth
// of the sun's share reaches the shade from the open water around (D132).
fn water_body_light(surface: vec3f) -> vec3f {
    let luma = vec3f(0.2126, 0.7152, 0.0722);
    let sun = dot(frame.sun.rgb, luma) * 0.31831 * max(frame.sun_direction.y, 0.0);
    let ambient = dot(frame.ambient.rgb, luma) * 0.6;
    let shade = water_shade_at(surface);
    return vec3f((sun * mix(0.1, 1.0, shade) + ambient) / WATER_DAYLIGHT);
}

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

// --- The water's wind, its shallows, and what it does to what lies under it (D171) ---

// Where the wind comes from over the water, as over the grass (`WIND_DIRECTION`).
const WATER_WIND: vec2f = vec2f(0.8320503, 0.5547002);

// How open water is to the wind where the nearest bank lies `bank` metres off and stands
// `rise` metres over the water (0 sheltered, 1 open): glassy along the banks, and farther
// out under a tall wall.
fn water_exposure(bank: f32, rise: f32) -> f32 {
    return smoothstep(0.5, 6.0 + clamp(rise, 0.0, 6.0) * 1.5, bank);
}

// The wind's cat's-paws at `p`: patches of fine ripples drifting downwind, longer along
// the wind than across it, changing as they go (0 glassy, 1 ruffled). `wind` (0–1) is
// how much of the open water they cover and how strongly.
fn water_gust(p: vec2f, wind: f32) -> f32 {
    if (wind <= 0.0) {
        return 0.0;
    }
    let t = frame.eye.w;
    let along = dot(p, WATER_WIND);
    let across = dot(p, vec2f(-WATER_WIND.y, WATER_WIND.x));
    let q = vec2f((along - t * 1.4) * 0.05, across * 0.085);
    let n = waterline_noise(q) * 0.6 + waterline_noise(q * 2.2 + vec2f(5.2, 1.3 + t * 0.03)) * 0.4;
    let threshold = mix(0.64, 0.24, wind);
    return smoothstep(threshold - 0.05, threshold + 0.16, n) * mix(0.6, 1.0, wind);
}

// How fast each colour fades with the way through a water, per metre over its clarity:
// the shallow tint's own hue lasts longest, so through tea-dark water the bed turns amber
// and through teal water green (D171; the old fixed rates were clear sea water's).
fn water_absorption(pr: WaterProfile) -> vec3f {
    let tint = pr.shallow.rgb / max(max(pr.shallow.r, pr.shallow.g), max(pr.shallow.b, 0.0001));
    return 0.7 + 0.5 * -log(max(tint, vec3f(0.03)));
}

// How much darker the water's body reads at `p` (0 not at all), by its profile's
// `patches` (0–1): broad soft-edged blotches a few metres across, still as the bed.
fn water_patches(p: vec2f, patches: f32) -> f32 {
    if (patches <= 0.0) {
        return 0.0;
    }
    let n = waterline_noise(p * 0.24 + 41.0) * 0.65 + waterline_noise(p * 0.55 + 7.0) * 0.35;
    return smoothstep(0.42, 0.72, n) * patches;
}

// Within this many metres of a bank (more or less, along it) the water reads shallow:
// the bed shows there as through a shelf, and the deep middle sinks into the body colour.
const SHALLOWS_REACH: f32 = 10.0;
// The share of its depth the water at a bank's foot reads with.
const SHALLOWS_FLOOR: f32 = 0.08;
// Mip levels of blur per unit of the way through the water over its clarity.
const SUNK_BLUR: f32 = 2.2;

// The eye's way through the water down to a surface `below` metres under its level.
struct Way {
    // The way as the water's absorption counts it (gentle in the first metre).
    path: f32,
    // Metres of water along the view, the shallows taken in.
    metres: f32,
    // Where the eye's ray enters the water.
    surface: vec3f,
    // The nearest bank from there: its distance and its height.
    bank: vec2f,
}

fn sunk_way(world: vec3f, below: f32) -> Way {
    let ray = world - frame.eye.xyz;
    let len = max(length(ray), 0.001);
    let down = max(-ray.y / len, 0.08);
    let along = below / down;
    let surface = world - ray * (along / len);
    let bank = textureSampleLevel(water_medium, fog_sampler, (surface.xz - frame.water.x + 0.5) * frame.water.y, 0.0).ba;
    // The shallows (D171): towards a bank the water reads shallower, so the bed shows
    // clearly by the banks and sinks into the body colour in the deep middle; how far out
    // the shelf reaches wanders along the bank.
    let wander = waterline_noise(surface.xz * 0.15 + 23.0);
    let shallows = mix(SHALLOWS_FLOOR, 1.0, smoothstep(0.5, SHALLOWS_REACH, bank.x * (0.6 + 0.8 * wander)));
    // Half the view's way and half the depth (a bed seen from above darkens as with its
    // depth, a wall standing into the water as it goes down).
    let metres = 0.5 * (along + below) * shallows;
    var way: Way;
    way.path = metres * metres / (metres + 0.8);
    way.metres = metres;
    way.surface = surface;
    way.bank = bank;
    return way;
}

// What the water over a surface at `world` does to its picture (D171): xy how far its
// textures shift under the surface's waves (metres: refraction, moving with them), z how
// much blurrier they read (a factor on their footprint, 1 sharp), growing with the way
// through the water. (0, 0, 1) above the water. The ground and the rock read their
// textures through it.
fn through_water(world: vec3f) -> vec3f {
    if (frame.water.z < 0.5 || world.y >= frame.water.w) {
        return vec3f(0.0, 0.0, 1.0);
    }
    let uv = (world.xz - frame.water.x + 0.5) * frame.water.y;
    let medium = textureSampleLevel(water_medium, fog_sampler, uv, 0.0).rg;
    let below = medium.r - world.y;
    if (below <= 0.0 || any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) {
        return vec3f(0.0, 0.0, 1.0);
    }
    let pr = water_profiles[min(u32(medium.g + 0.5), arrayLength(&water_profiles) - 1u)];
    let way = sunk_way(world, below);
    let clarity = max(0.2, pr.shallow.a);
    let blur = exp2(clamp(way.path / clarity * SUNK_BLUR, 0.0, 5.0));
    // The surface's slopes over it: small waves and swells drifting, the wind's ripples.
    let t = frame.eye.w;
    let p = way.surface.xz;
    let fine = p * 0.8 + vec2f(t * 0.23, -t * 0.19);
    let broad = p * 0.21 + vec2f(-t * 0.05, t * 0.07);
    let wobble = (vec2f(waterline_noise(fine), waterline_noise(fine.yx + 7.3)) * 0.5
        + vec2f(waterline_noise(broad + 13.1), waterline_noise(broad.yx + 29.7)) - 0.75) * 1.33;
    let open = water_exposure(way.bank.x, way.bank.y - medium.r);
    let slope = (pr.effects.y * 1.5 + pr.swell.x * 6.2831853 / max(pr.swell.y, 0.5)) * mix(0.35, 1.0, open)
        + water_gust(p, pr.extra.w) * open * 0.12;
    // Bent by about a quarter of the slope, shown four times as strongly.
    return vec3f(wobble * slope * min(way.metres, 3.0), blur);
}

struct Sunk {
    color: vec3f,
    // Where the eye's ray to the surface leaves the air: the point itself, or where the
    // ray enters the water over it. The world's fog lies in the air, up to there.
    air: vec3f,
}

// A surface at `world` seen through the water over it (D126, D132, D171): along the view
// under the level it fades towards the water's body colour, its own light dimmed by the
// water between it and the eye, each colour at its own rate by the profile's shallow
// tint, so it takes that tint as it goes down; by the banks the water reads shallow and
// the bed shows clearly (`sunk_way`). What the water touches is wet, darker and deeper in
// colour, from a damp band just over the waterline down, and on calm water foam or scum
// clings to it along the waterline. Well above the water, or with none, the colour is as
// it was.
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
    // Darkest where damp or just under (a film on it); deeper down the water's own
    // absorption takes over.
    let dark = mix(0.6, 0.95, smoothstep(0.05, 0.4, below));
    var seen = mix(color, max(vec3f(grey) + (color - grey) * 1.1, vec3f(0.0)) * dark, wet);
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
    var way = sunk_way(world, below);
    let clarity = max(0.2, pr.shallow.a);
    // Darker patches: broad blotches where the water reads deeper, hiding more of the bed
    // and sinking into a darker body.
    let deeper = water_patches(way.surface.xz, pr.bank.a);
    way.path *= 1.0 + deeper * 2.5;
    // Gentle near the surface (rock just under it keeps its colour and shading, a little
    // tinted), then the full absorption with depth: no line at the waterline.
    let through = exp(-way.path / clarity * water_absorption(pr));
    // The body: the shallow tint where the way is short, the deep colour where it is long.
    let body = mix(pr.shallow.rgb, pr.deep.rgb, 1.0 - exp(-way.path / (clarity * 1.5)))
        * water_body_light(way.surface) * (1.0 - deeper * 0.5);
    return Sunk(seen * through + body * (1.0 - through), way.surface);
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
