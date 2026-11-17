// Grass blades (terrain/grass.rs): the blades grass_cull.wgsl placed, each a curved,
// tapering strip of five triangles, rooted in the ground's colour and turning to its
// kind's own towards the tip, leaning and swaying in gusts of wind that roll across the
// field. Lit as the ground is (its normal mostly the ground's), so a field reads as one
// surface with depth rather than a scatter of shards; it takes the sun's shadows.

struct Kind {
    size: vec4f,
    color: vec4f,
    tip: vec4f,
    motion: vec4f,
    extra: vec4u,
}

struct Blade {
    root: vec3f,
    color: u32,
    angle: f32,
    height: f32,
    width: f32,
    info: u32,
}

@group(1) @binding(0) var<storage, read> blades: array<Blade>;
@group(1) @binding(1) var<uniform> kinds: array<Kind, 15>;

// Where gusts come from, and how fast they roll across the field (metres a second).
const WIND_DIRECTION: vec2f = vec2f(0.8320503, 0.5547002);
const GUST_SPEED: f32 = 3.2;
const SEGMENTS: f32 = 3.0;

struct BladeOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) albedo: vec3f,
    // x: height along the blade (0 root, 1 tip)
    @location(3) along: vec2f,
}

// The gust at `xz`: slow swells rolling downwind, with a quicker flutter of each blade.
fn gust(xz: vec2f, t: f32, phase: f32) -> f32 {
    let along = dot(xz, WIND_DIRECTION);
    let across = dot(xz, vec2f(-WIND_DIRECTION.y, WIND_DIRECTION.x));
    let wave = sin((along - t * GUST_SPEED) * 0.35 + sin(across * 0.21) * 1.3) * 0.5 + 0.5;
    let swell = sin((along - t * GUST_SPEED * 0.6) * 0.11 + 1.7) * 0.5 + 0.5;
    let flutter = sin(t * 5.3 + phase * 6.2831853) * 0.12;
    return 0.2 + 0.55 * wave * wave + 0.25 * swell + flutter;
}

@vertex
fn vs_blade(@builtin(vertex_index) v: u32, @builtin(instance_index) i: u32) -> BladeOut {
    let b = blades[i];
    let kind = kinds[(b.info & 0xffu) - 1u];
    let tone = f32((b.info >> 8u) & 0xffu) / 255.0;
    let phase = f32(b.info >> 16u) / 65535.0;
    // Vertices 0–5 pair up along the blade; 6 is its tip.
    let segment = min(v / 2u, 3u);
    let t = f32(segment) / SEGMENTS;
    var side = select(-0.5, 0.5, (v & 1u) == 1u);
    if (v >= 6u) {
        side = 0.0;
    }
    let h = b.height;
    let lean_dir = vec2f(cos(b.angle), sin(b.angle));
    let across = vec3f(-lean_dir.y, 0.0, lean_dir.x);
    // Where the tip goes: the blade's own lean, then the wind.
    let wind = kind.motion.y * gust(b.root.xz, time_seconds(), phase);
    var reach = lean_dir * kind.motion.x * (0.4 + phase * 0.9) + WIND_DIRECTION * wind * 0.55;
    let reach_length = length(reach);
    if (reach_length > 0.85) {
        reach *= 0.85 / reach_length;
    }
    let bend = min(length(reach), 0.85);
    // The tip drops as it reaches out, so the blade keeps about its length.
    let rise = sqrt(1.0 - bend * bend * 0.8);
    let curve = pow(t, 1.7);
    let offset = vec3f(reach.x * curve, rise * t, reach.y * curve) * h;
    let width = b.width * pow(1.0 - t, 0.8);
    let world = b.root + offset + across * width * side;
    // The normal of the bent strip: across × along.
    let slope = 1.7 * pow(max(t, 0.05), 0.7);
    let tangent = normalize(vec3f(reach.x * slope, rise, reach.y * slope));
    let normal = normalize(cross(across, tangent));

    let brightness = 1.0 + (tone - 0.5) * 2.0 * kind.tip.w;
    let ground = unpack4x8unorm(b.color).rgb;
    let root_color = ground * ground;
    var albedo = mix(root_color, kind.color.rgb, smoothstep(0.0, max(kind.color.w, 0.01), t));
    albedo = mix(albedo, kind.tip.rgb, smoothstep(0.5, 1.0, t)) * brightness;

    var out: BladeOut;
    out.world = world;
    out.normal = normal;
    out.albedo = albedo;
    out.along = vec2f(t, 0.0);
    out.clip = frame.view_proj * vec4f(world, 1.0);
    return out;
}

@fragment
fn fs_blade(in: BladeOut, @builtin(front_facing) front: bool) -> SceneOut {
    let blade_normal = select(-in.normal, in.normal, front);
    // Mostly the ground's normal: a field lights as one surface.
    let normal = normalize(mix(vec3f(0.0, 1.0, 0.0), blade_normal, 0.35));
    let t = in.along.x;
    var surface: Surface;
    surface.position = in.world;
    surface.normal = normal;
    // Deep in the sward less light reaches the blades: little of the sun (their roots stand
    // in the ground's colour under the sward, terrain.wgsl), less of the sky.
    surface.albedo = in.albedo * mix(0.85, 1.0, t);
    surface.roughness = 0.8;
    surface.metalness = 0.0;
    surface.occlusion = mix(0.4, 0.75, t);
    surface.backside = 0.2;
    surface.specular = 0.25;
    surface.model = LIGHT_STANDARD;
    let view = normalize(frame.eye.xyz - in.world);
    let color = surface_light(surface, view, in.clip.xy);
    return scene_out(vec4f(color, 1.0), in.world);
}
