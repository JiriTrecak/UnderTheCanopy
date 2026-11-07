// Cooked model materials (group 1), shared by every model pass: statics and actors
// shade with the same function, so a material looks the same wherever it is drawn.
// Mirrors `MaterialUniform` in material.rs. Needs Frame, Team, Dither and Lighting.

const VERTEX_TINT: u32 = 1u;
const VERTEX_OCCLUSION: u32 = 2u;
const HAS_TEAM: u32 = 1u;
const HAS_TEAM_MASK: u32 = 2u;
const FOLIAGE: u32 = 4u;
const DOUBLE_SIDED: u32 = 8u;
const HAS_NORMAL_MAP: u32 = 16u;
const HAS_OCCLUSION_MAP: u32 = 32u;
const PAINTED: u32 = 64u;
const ALPHA_MASK: u32 = 128u;
const ALPHA_BLEND: u32 = 256u;
// Emission alive only while the instance works: light.w pulse rate, glow_to.w flow.
const ACTIVE: u32 = 512u;
// Unlit blends (D118): added to the scene, or multiplying it (`material_out`).
const ADDITIVE: u32 = 1024u;
const MODULATE: u32 = 2048u;

struct Material {
    base_color: vec4f,
    // rgb emissive, a: normal scale
    emissive: vec4f,
    // roughness, metalness, alpha cutoff, occlusion strength
    params: vec4f,
    // backside lighting, crown normal weight, team source max, active pulse rate (Hz)
    light: vec4f,
    // rgb: colour without an owner
    team_default: vec4f,
    // x: vertex colour use, y: flags
    flags: vec4u,
    // rgb colour, a strength (0: none)
    glow: vec4f,
    // per term: albedo weights xyz, w: smoothstep start
    glow_terms: array<vec4f, 3>,
    // smoothstep ends per term; w: active flow (texture lengths per second along V)
    glow_to: vec4f,
    // uv scroll per second xy; emissive pulse period (s, 0: none); 1 when every placement
    // pulses in step
    motion: vec4f,
    // pulse min, max, curve values (0: a sine)
    pulse: vec4f,
    // the pulse curve, evenly spaced over a period
    curve: array<vec4f, 2>,
}

@group(1) @binding(0) var<uniform> material: Material;
@group(1) @binding(1) var base_texture: texture_2d<f32>;
@group(1) @binding(2) var team_mask: texture_2d<f32>;
@group(1) @binding(3) var normal_texture: texture_2d<f32>;
@group(1) @binding(4) var metal_rough_texture: texture_2d<f32>;
@group(1) @binding(5) var occlusion_texture: texture_2d<f32>;
@group(1) @binding(6) var emissive_texture: texture_2d<f32>;
@group(1) @binding(7) var material_sampler: sampler;

fn has(flag: u32) -> bool {
    return (material.flags.y & flag) != 0u;
}

// The texture scroll's offset now (whole texture lengths dropped: textures repeat).
fn material_uv_offset() -> vec2f {
    return fract(material.motion.xy * time_seconds());
}

fn hash_u32(v: u32) -> u32 {
    let state = v * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

// A placement's own point in a cycle, 0–1, from where it stands: exact on every GPU, so a
// placement keeps its phase; `salt` separates what cycles (idle clip, emissive pulse).
fn placement_phase(at: vec3f, salt: u32) -> f32 {
    let h = hash_u32(bitcast<u32>(at.x) ^ hash_u32(bitcast<u32>(at.z) ^ salt));
    return f32(h >> 8u) / 16777216.0;
}

// The emission's strength now (`Pulse` in the pack): 1 without a pulse.
fn emission_pulse(phase: f32) -> f32 {
    let period = material.motion.z;
    if (period <= 0.0) {
        return 1.0;
    }
    var x = time_seconds() / period;
    if (material.motion.w < 0.5) {
        x += phase;
    }
    x = fract(x);
    let n = u32(material.pulse.z);
    var shape = 0.5 - 0.5 * cos(x * 6.2831853);
    if (n >= 2u) {
        let at = x * f32(n);
        let i = min(u32(at), n - 1u);
        let j = (i + 1u) % n;
        shape = mix(material.curve[i / 4u][i % 4u], material.curve[j / 4u][j % 4u], fract(at));
    }
    return mix(material.pulse.x, material.pulse.y, shape);
}

// What a material writes in the forward pass (the blend states are `Variant::states`):
// additive surfaces add colour × alpha, fogged as light is (what the fog makes of black
// is taken off again); modulating ones multiply the scene by their colour faded to white
// by alpha, which the fog under them already shows.
fn material_out(shaded: vec4f, world: vec3f) -> SceneOut {
    if (has(ADDITIVE)) {
        var out = scene_out(vec4f(shaded.rgb * shaded.a, 1.0), world);
        let black = scene_out(vec4f(0.0, 0.0, 0.0, 1.0), world).color.rgb;
        out.color = vec4f(max(out.color.rgb - black, vec3f(0.0)), 0.0);
        return out;
    }
    if (has(MODULATE)) {
        var out: SceneOut;
        out.color = vec4f(mix(vec3f(1.0), shaded.rgb, shaded.a), 0.0);
        out.depth = encode_depth(view_depth(world));
        return out;
    }
    return scene_out(shaded, world);
}

// `owner`: rgb owner colour, a > 0.5 when owned.
fn albedo_of(uv: vec2f, color: vec4f, owner: vec4f) -> vec4f {
    let texel = textureSample(base_texture, material_sampler, uv);
    // Team-coloured materials keep the authored texture outside the mask: the factor is
    // the colour without an owner (old `maskedTeamColor` replaces the map lookup).
    var base = select(material.base_color * texel, vec4f(texel.rgb, material.base_color.a * texel.a), has(HAS_TEAM));
    if (material.flags.x == VERTEX_TINT) {
        base = vec4f(base.rgb * color.rgb, base.a);
    }
    if (has(HAS_TEAM)) {
        let player = select(material.team_default.rgb, owner.rgb, owner.a > 0.5);
        // Maps a material lacks are not sampled (uniform branches on its flags).
        var m = 1.0;
        if (has(HAS_TEAM_MASK)) {
            m = textureSample(team_mask, material_sampler, uv).r;
        }
        base = vec4f(team_color(base.rgb, m, player, material.light.z), base.a);
    }
    return base;
}

// Alpha-tested coverage: a sharpened alpha for alpha-to-coverage, so MSAA smooths the
// cut edge (D24); fully transparent texels are discarded.
fn coverage(alpha: f32) -> f32 {
    let cutoff = material.params.z;
    return clamp((alpha - cutoff) / max(fwidth(alpha), 1e-4) + 0.5, 0.0, 1.0);
}

// What a material fragment needs from its pass.
struct MaterialFragment {
    // Fragment position (`@builtin(position)`).
    frag: vec4f,
    world: vec3f,
    normal: vec3f,
    uv: vec2f,
    color: vec4f,
    owner: vec4f,
    front: bool,
    // Per-instance multiplier of the albedo (foliage variation); white leaves it as authored.
    tint: vec3f,
    // How much the instance works, 0 at rest to 1 (ACTIVE materials, D65).
    activity: f32,
    // Rime over the albedo (0 none; scenery takes the biome's, D80).
    frost: f32,
    // 1 for live models (units, buildings): they take the night's rim and fill.
    unit: f32,
    // The instance's point in the emissive pulse, 0–1 (`placement_phase`).
    phase: f32,
}

// The night's light on live models alone (`BiomeLight::night_units`): a moonlit rim
// where the surface turns away from the camera, strongest on its upper side, and a fill
// of its own colour in the rim's hue that no shadow takes away, so the army never sinks
// into the ground by night.
fn night_unit_light(albedo: vec3f, n: vec3f, view: vec3f, occlusion: f32) -> vec3f {
    let units = frame.units;
    if (units.w <= 0.0 && all(units.rgb == vec3f(0.0))) {
        return vec3f(0.0);
    }
    let edge = 1.0 - clamp(dot(n, view), 0.0, 1.0);
    let rim = edge * edge * edge * (0.45 + 0.55 * clamp(n.y * 0.5 + 0.5, 0.0, 1.0));
    let hue = units.rgb / max(max(units.r, max(units.g, units.b)), 1e-4);
    let fill = albedo * mix(vec3f(1.0), hue, 0.5) * units.w * mix(1.0, occlusion, 0.5);
    return units.rgb * rim + fill;
}

// Lit colour and coverage of one fragment; alpha 0 means discard.
fn shade_material(f: MaterialFragment) -> vec4f {
    let world_dx = dpdx(f.world);
    let world_dy = dpdy(f.world);
    let uv_dx = dpdx(f.uv);
    let uv_dy = dpdy(f.uv);
    let authored = albedo_of(f.uv, f.color, f.owner);
    let base = vec4f(authored.rgb * f.tint, authored.a);
    let mr = textureSample(metal_rough_texture, material_sampler, f.uv);
    // Maps a material lacks are not sampled (uniform branches on its parameters).
    var emissive = vec3f(0.0);
    if (any(material.emissive.rgb != vec3f(0.0))) {
        if (has(ACTIVE)) {
            // Dark at rest; while working it streams along the texture and pulses.
            let t = time_seconds();
            let flow = vec2f(0.0, -t * material.glow_to.w);
            let pulse = 0.72 + 0.28 * sin(t * 6.2831853 * material.light.w);
            emissive = textureSample(emissive_texture, material_sampler, f.uv + flow).rgb
                * material.emissive.rgb * f.activity * pulse;
        } else {
            emissive = textureSample(emissive_texture, material_sampler, f.uv).rgb * material.emissive.rgb;
        }
    }
    let pulse = emission_pulse(f.phase);
    emissive *= pulse;
    // Unlit blends: their colour is light, the pulse's whole (D118).
    if (has(ADDITIVE)) {
        return vec4f(base.rgb * pulse + emissive, base.a);
    }
    if (has(MODULATE)) {
        return vec4f(base.rgb + emissive, base.a);
    }
    var alpha = base.a;
    if (has(ALPHA_MASK)) {
        alpha = coverage(base.a);
    } else if (!has(ALPHA_BLEND)) {
        alpha = 1.0;
    }

    var n = normalize(f.normal);
    if (has(DOUBLE_SIDED) && !f.front) {
        n = -n;
    }
    if (has(HAS_NORMAL_MAP)) {
        let normal_map = textureSample(normal_texture, material_sampler, f.uv).xyz * 2.0 - 1.0;
        // Cotangent frame from screen derivatives (the pack has no tangents). Window y
        // runs down, so this frame is (−∂p/∂u, −∂p/∂v); glTF's red runs along +u and its
        // green up the image, along −v (OpenGL-style): red takes −t, green b.
        let dp2perp = cross(world_dy, n);
        let dp1perp = cross(n, world_dx);
        let t = dp2perp * uv_dx.x + dp1perp * uv_dy.x;
        let b = dp2perp * uv_dx.y + dp1perp * uv_dy.y;
        let inv = inverseSqrt(max(max(dot(t, t), dot(b, b)), 1e-12));
        let scaled = vec3f(normal_map.xy * material.emissive.a, normal_map.z);
        n = normalize(mat3x3f(-t * inv, b * inv, n) * scaled);
    }
    var occlusion = 1.0;
    if (material.flags.x == VERTEX_OCCLUSION) {
        occlusion = f.color.r;
    }
    if (has(HAS_OCCLUSION_MAP)) {
        let occlusion_map = textureSample(occlusion_texture, material_sampler, f.uv).r;
        occlusion *= mix(1.0, occlusion_map, material.params.w);
    }
    var surface: Surface;
    surface.position = f.world;
    surface.normal = n;
    surface.albedo = frosted(base.rgb, n, f.world, f.frost);
    surface.roughness = mix(material.params.x * mr.g, 0.75, f.frost * 0.5);
    surface.metalness = material.params.y * mr.b;
    surface.occlusion = occlusion;
    surface.backside = material.light.x;
    surface.specular = select(1.0, 0.0, has(PAINTED));
    surface.model = LIGHT_STANDARD;
    let view = normalize(frame.eye.xyz - f.world);
    var glow = vec3f(0.0);
    if (material.glow.a > 0.0) {
        var amount = material.glow.a;
        for (var i = 0; i < 3; i++) {
            let term = material.glow_terms[i];
            amount *= smoothstep(term.w, material.glow_to[i], dot(base.rgb, term.xyz));
        }
        glow = material.glow.rgb * amount;
    }
    var color = surface_light(surface, view, f.frag.xy) + emissive + glow;
    if (f.unit > 0.0) {
        color += night_unit_light(surface.albedo, n, view, occlusion) * f.unit;
    }
    return vec4f(color, alpha);
}

// Alpha test of the depth passes.
fn masked_out(uv: vec2f) -> bool {
    let alpha = material.base_color.a * textureSample(base_texture, material_sampler, uv).a;
    return alpha < material.params.z;
}
