// Per-frame values every pass sees (group 0). Mirrors `FrameUniform` in frame.rs.

struct Frame {
    view_proj: mat4x4f,
    // the near shadow cascade's matrix (the far one is `shadow_matrix_far`)
    shadow_matrix: mat4x4f,
    // xyz: camera position; w: seconds (wind)
    eye: vec4f,
    // width, height, 1/width, 1/height
    viewport: vec4f,
    // xyz towards the sun; w: shadows enabled (0/1)
    sun_direction: vec4f,
    // rgb: linear sun irradiance (lux)
    sun: vec4f,
    // the sky light's radiance, order-2 spherical harmonics (y up), times its intensity; the
    // first's w: the average brightness reflections are normalised by (0: none)
    environment: array<vec4f, 9>,
    // x: 1 / the shadow cascades' resolution, y: the giants' shadow ceiling (metres over their
    // base)
    shadow: vec4f,
    // rgb: background
    background: vec4f,
    // x: point light count; y: terms a capture measures without (audit.rs, 0 in play)
    counts: vec4u,
    // x: 1 / fog size, y: fog on (0/1), z: fog size
    fog: vec4f,
    // x: scenery cutaway on (0/1)
    cutaway: vec4f,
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
    // The light bake's probes (bake.rs `ProbeGrid`): xyz their origin, w their step; xyz
    // probes along x, height and z, w 1 when there are any.
    probes: vec4f,
    probe_size: vec4f,
    // The ground's material picture (ground_picture.rs): xy the world x and z of its low
    // corner, z 1 / its side in metres, w 1 when there is one.
    ground_picture: vec4f,
    // Unreal's shadow cascades (shadow.rs `cascades`): the far cascade's matrix (the near one
    // is `shadow_matrix`; the map's layers 1 and 0); x the view depth where the near cascade
    // starts to give way, y 1 / the depth it gives way over; xy the near and the far
    // cascade's depth bias
    shadow_matrix_far: mat4x4f,
    cascades: vec4f,
    cascade_bias: vec4f,
    // The ground's baked light (bake.rs `GroundLight`, D186): x and z of texel 0's low corner,
    // 1 / its texel in metres, 1 when there is one; its texels along x and z
    ground_light: vec4f,
    ground_light_size: vec4f,
    // Where the parts of `world_data` start, in words: x the ground light's; y the screen
    // occlusion's, z its width in pixels (0: none)
    data: vec4u,
}

// Where the ground's picture (ground_picture.rs, Unreal's virtual texture of the ground's
// material) holds a point of the ground: its uv in the picture (a point's place is its
// position modulo the picture's span, so the uv wraps) and 0; z -1 where it holds none.
fn ground_picture_at(xz: vec2f) -> vec3f {
    let p = frame.ground_picture;
    if (p.w > 0.5) {
        let q = (xz - p.xy) * p.z;
        if (all(q >= vec2f(0.0)) && all(q < vec2f(1.0))) {
            return vec3f(fract(xz * p.z), 0.0);
        }
    }
    return vec3f(0.0, 0.0, -1.0);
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
// The viewer's fog of war (fog.rs): the light of the ground's sight, per map cell.
@group(0) @binding(6) var fog_of_war_map: texture_2d<f32>;
// Linear, clamped to the edge (the fog of war, the abyss).
@group(0) @binding(7) var frame_sampler: sampler;
// Scenery cutaway mask (cutaway.rs): r the covering unit's view depth, g its weight.
@group(0) @binding(8) var cutaway_mask: texture_2d<f32>;
// The world's voids (world_data.rs): r the rim of the ledge over a void, g 1 on and in a
// void; per terrain vertex.
@group(0) @binding(10) var abyss_map: texture_2d<f32>;
// The light bake's probes and ground light and the screen occlusion (world_data.rs), read
// as pairs of words.
@group(0) @binding(13) var<storage, read> world_data: array<vec2u>;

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

fn occlusion_out(normal: vec3f, world: vec3f) -> OcclusionOut {
    return OcclusionOut(vec4f(normal * 0.5 + 0.5, 1.0), vec4f(view_depth(world), 0.0, 0.0, 1.0));
}

// The screen-space ambient occlusion of the pixel at `frag` (occlusion.wgsl; a word a pixel
// in `world_data`): the share of ambient light it keeps, 1 without.
fn screen_occlusion(frag: vec2f) -> f32 {
    let width = frame.data.z;
    if (width == 0u) {
        return 1.0;
    }
    let k = frame.data.y + u32(frag.y) * width + u32(frag.x);
    let w = world_data[k / 2u];
    return bitcast<f32>(select(w.x, w.y, (k & 1u) == 1u));
}

// The ground's baked light at a point (bake.rs `GroundLight`, D186): its bounce (as a
// lightmap's light) and its sky (bent normal, share seen), bilinear between the texels baked
// at the point's height; `found` is false off the ground (a wall, a cliff's foot), which the
// probes light instead.
struct GroundLight {
    light: vec3f,
    sky: vec4f,
    found: bool,
}

fn ground_light_at(world: vec3f) -> GroundLight {
    var out = GroundLight(vec3f(0.0), vec4f(0.0, 1.0, 0.0, 1.0), false);
    let g = frame.ground_light;
    if (g.w < 0.5) {
        return out;
    }
    let size = vec2i(frame.ground_light_size.xy);
    let first = frame.data.x;
    let t = (world.xz - g.xy) * g.z - 0.5;
    let i = vec2i(floor(t));
    let f = t - floor(t);
    var sum = vec4f(0.0);
    var bent = vec3f(0.0);
    var weight = 0.0;
    for (var c = 0; c < 4; c++) {
        let at = clamp(i + vec2i(c & 1, c >> 1), vec2i(0), size - 1);
        // four words a texel, read as two pairs
        let k = first + 4u * (u32(at.y) * u32(size.x) + u32(at.x));
        let a = world_data[k / 2u];
        let b = world_data[k / 2u + 1u];
        let light = vec4f(unpack2x16float(a.x), unpack2x16float(a.y));
        let sky = vec4f(unpack2x16float(b.x), unpack2x16float(b.y));
        // the texel's own height: half a metre off it, a fragment is not this ground
        let near = 1.0 - smoothstep(0.5, 1.0, abs(world.y - sky.w));
        let w = select(1.0 - f.x, f.x, (c & 1) == 1) * select(1.0 - f.y, f.y, (c >> 1) == 1) * near;
        sum += light * w;
        bent += sky.xyz * w;
        weight += w;
    }
    if (weight < 1e-3) {
        return out;
    }
    out.light = sum.rgb / weight;
    out.sky = vec4f(normalize(bent + vec3f(0.0, 1e-5, 0.0)), sum.a / weight);
    out.found = true;
    return out;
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
    return textureSampleLevel(abyss_map, frame_sampler, uv, 0.0).rg;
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

fn scene_out(color: vec4f, world: vec3f) -> SceneOut {
    var out: SceneOut;
    let shaded = into_abyss(world, color.rgb);
    out.color = vec4f(fogged(world, shaded), color.a);
    out.depth = encode_depth(view_depth(world));
    return out;
}

// `scene_out` for premultiplied colour whose alpha is its coverage (decals,
// additive motes).
fn scene_out_premultiplied(color: vec4f, world: vec3f) -> SceneOut {
    var out: SceneOut;
    let sunk = mix(color.rgb, frame.abyss.rgb * color.a, abyss_depth(world));
    let lit = fogged_premultiplied(world, sunk, color.a);
    out.color = vec4f(lit, color.a);
    out.depth = encode_depth(view_depth(world));
    return out;
}
