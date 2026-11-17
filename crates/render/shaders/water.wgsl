// Water (renderer §4.6, D182): Unreal's Single Layer Water, Unreal 4.26's formulas as its
// base pass has them. The surface is flat on the water's level and only reflects (its
// diffuse is off on the top side); under it lies the column: what the scene holds behind
// the water, refracted, dimmed through the water and lit by the sun scattering in it.
// Shallow and deep are one formula: the water's depth. Unreal's units are centimetres;
// these are metres. Unreal's world (x, y, z up) is ours as (-z, x, y).

struct WaterInfo {
    // origin (world x/z of vertex 0), cells per side, vertices per side, 0
    grid: vec4f,
}

// The water's level per vertex (water/medium.rs), reaching in under its banks.
@group(1) @binding(0) var levels: texture_2d<f32>;
@group(1) @binding(1) var<uniform> water: WaterInfo;
@group(1) @binding(2) var clamp_linear: sampler;

struct WaterLook {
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

@group(2) @binding(0) var<uniform> look: WaterLook;
@group(2) @binding(1) var ripples: texture_2d<f32>;
@group(2) @binding(2) var ripples_sampler: sampler;
// the scene without the water, and its view depth (encoded as `encode_depth`)
@group(2) @binding(3) var behind_scene: texture_2d<f32>;
@group(2) @binding(4) var behind_depth: texture_2d<f32>;

// --- Vertex -------------------------------------------------------------------------

struct VsOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
}

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    let n = u32(water.grid.z);
    let cell = vec2u(vid % n, vid / n);
    let level = textureLoad(levels, cell, 0).r;
    let xz = water.grid.x + vec2f(cell);
    var out: VsOut;
    out.world = vec3f(xz.x, level, xz.y);
    out.clip = frame.view_proj * vec4f(out.world, 1.0);
    return out;
}

// --- Fragment -----------------------------------------------------------------------

fn behind_depth_at(uv: vec2f) -> f32 {
    let d = textureSampleLevel(behind_depth, clamp_linear, uv, 0.0);
    return d.r + d.g;
}

// Unreal's environment BRDF (Karis's fit of their table): F0 times its scale plus its bias
// times F90.
fn env_brdf(f0: f32, f90: f32, roughness: f32, nv: f32) -> f32 {
    let c0 = vec4f(-1.0, -0.0275, -0.572, 0.022);
    let c1 = vec4f(1.0, 0.0425, 1.04, -0.04);
    let r = roughness * c0 + c1;
    let a004 = min(r.x * r.x, exp2(-9.28 * nv)) * r.x + r.y;
    let ab = vec2f(-1.04, 1.04) * a004 + r.zw;
    return f0 * ab.x + ab.y * f90;
}

@fragment
fn fs_main(in: VsOut) -> SceneOut {
    let uw = look;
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
    let a = textureSample(ripples, ripples_sampler, u + pan * 0.1);
    let b = textureSample(ripples, ripples_sampler, (u + vec2f(0.4181, 0.3548)) * 0.618047 + pan * vec2f(-0.1, -0.1));
    let c = textureSample(ripples, ripples_sampler, (u + vec2f(0.864861, 0.148384)) * 0.809 + pan * vec2f(-0.1, 0.1));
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
    let behind = behind_depth_at(clamp(uv, lo, hi));
    let ior = mix(uw.refraction.x, uw.refraction.y, clamp(depth / uw.refraction.z, 0.0, 1.0));
    let cn = (frame.view_proj * vec4f(normal, 0.0)).xy;
    let cv = (frame.view_proj * vec4f(n_axis, 0.0)).xy;
    var offset = (cv - cn) * (ior - 1.0) * frame.viewport.xy * vec2f(0.00023, -0.00023);
    // (theirs fades the offset in over the first centimetre of water and the first 30)
    offset *= clamp((behind - depth) * 100.0, 0.0, 1.0) * 4.0;
    offset *= clamp((behind - depth) * (100.0 / 30.0), 0.0, 1.0);
    var ruv = clamp(uv + offset, lo, hi);
    var refracted_depth = behind_depth_at(ruv);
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
    let seen = textureSampleLevel(behind_scene, clamp_linear, ruv, 0.0).rgb * exp(-extinction * below);
    let through = exp(-extinction * thickness);
    let scattered = sun * scatter;
    let env = env_brdf(f0, clamp(50.0 * f0, 0.0, 1.0), roughness, max(nv, 0.0));
    let column = (scattered - scattered * through) / extinction * (1.0 - env) + seen * through;
    return scene_out(vec4f(surface + column, 1.0), world);
}
