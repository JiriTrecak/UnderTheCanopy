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
// Layered rock (`Material.rock`): drawn by the rock program (`rock_shaded`).
const ROCK: u32 = 4096u;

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
    // rgb: the light a leaf lets through (Unreal's two-sided foliage), a: how far it follows
    // the base colour
    subsurface: vec4f,
    // x: the specular level (1: a dielectric's 4 %), y: 1 with a dithered opacity mask
    shading: vec4f,
    // Layered rock (ROCK): a base texture set on the model's own coordinates (base colour,
    // normal, and a mask in the metal-rough slot: r metallic, g roughness, b occlusion) and an
    // overlay set laid on the world (its colour in the emissive slot, its normal's two
    // components in the occlusion slot, its mask in the team mask slot, a the blend height).
    // 0: overlay repeats per metre, blend contrast, blend amount, roughness floor
    // 1: base normal intensity, overlay normal intensity, base metallic, overlay metallic
    // 2: base tint (rgb), base desaturation
    // 3: overlay tint (rgb), overlay desaturation
    // 4: base occlusion intensity, amount, overlay occlusion intensity, amount
    // 5: base specular (Unreal's, 0.5 the usual), its share from the colour's red; the overlay's two
    // 6: base roughness scale, add, contrast
    // 7: overlay roughness scale, add, contrast
    rock: array<vec4f, 8>,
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

// Unreal's dithered opacity mask: the pixel is drawn
// when alpha + dither - 0.5 >= 1/3, the dither ((2 y + x) mod 5 + noise) / 6 over the pixels.
// Unreal's noise is a texture of the view; ours a hash. Coverage then follows alpha.
fn dithered_coverage(alpha: f32, frag: vec2f) -> f32 {
    let p = vec2u(frag);
    let level = f32((p.y * 2u + p.x) % 5u);
    let noise = fract(sin(dot(floor(frag), vec2f(12.9898, 78.233))) * 43758.5453);
    let dither = (level + noise * 0.99) / 6.0;
    return select(0.0, 1.0, alpha + dither - 0.5 >= 0.3333);
}

// A masked material's coverage at a pixel.
fn mask_coverage(alpha: f32, frag: vec2f) -> f32 {
    if (frame.counts.z == 1u && material.shading.y > 0.5) {
        return dithered_coverage(alpha, frag);
    }
    return coverage(alpha);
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
    // 1 for live models (units, buildings): they take the atmosphere's unit light.
    unit: f32,
    // The instance's point in the emissive pulse, 0–1 (`placement_phase`).
    phase: f32,
    // Baked light of its own (a placed model with a lightmap; `Surface.lightmap` and the
    // rest): rgb the lightmap's light, a: 1 with one.
    lightmap: vec4f,
    lightmap_sh: vec4f,
    sky_bent: vec4f,
    // The stationary sun's baked shadow there (its share of light; below 0 without one).
    static_shadow: f32,
    // The vertex tangent in the world as interpolated (xyz) and the side its bitangent lies
    // on (w; 0 without tangents: the frame then comes from screen derivatives).
    tangent: vec4f,
    // The ground's own material under the fragment, for rock painted into it: rgb its base
    // colour, a its specular (Unreal's); xyz its normal, w its roughness; and how far the
    // rock gives way to it, 0-1.
    ground_colour: vec4f,
    ground_normal: vec4f,
    ground: f32,
}

// Layered rock, as Unreal's cliff master shades it (as its base pass shades it): the overlay lies on two upright planes of the world, mixed
// by how far the face looks along z; the base keeps level faces and gives way on walls by the
// overlay mask's alpha; the normals combine as reoriented normals; then everything lerps to
// the ground's own material by the paint.
struct Rock {
    albedo: vec3f,
    normal: vec3f,
    metalness: f32,
    // Unreal's specular, 0.5 the usual
    specular: f32,
    roughness: f32,
}

// A two-component normal map's vector, z rebuilt.
fn two_channel(v: vec2f) -> vec3f {
    let xy = v * 2.0 - 1.0;
    return vec3f(xy, sqrt(max(1.0 - dot(xy, xy), 0.0)));
}

// x to the power y, 0 for x at or below 0, as Unreal's pass writes it (the exp of the scaled log).
fn rock_power(x: f32, y: f32) -> f32 {
    return select(exp2(log2(max(x, 1e-30)) * y), 0.0, x <= 0.0);
}

fn rock_colour(c: vec3f, mask_b: f32, look: vec4f, occlusion: vec2f) -> vec3f {
    let tinted = mix(c, vec3f(dot(c, vec3f(0.3, 0.59, 0.11))), look.w) * look.rgb;
    let ao = min(rock_power(mask_b, occlusion.x), 1.0);
    return mix(tinted * ao, tinted, occlusion.y);
}

fn rock_contrast(x: f32, c: f32) -> f32 {
    return clamp(mix(-c, 1.0 + c, x), 0.0, 1.0);
}

fn rock_material(f: MaterialFragment) -> Rock {
    // the vertex normal as interpolated, not made unit: Unreal's pass takes it so
    let n = f.normal;
    // The frame the normal maps lie in: the vertices' tangent and the bitangent along the
    // texture's v (down the image, as Unreal's maps are drawn); without tangents, the surface's
    // own u direction from screen derivatives, squared to the normal the same way.
    let world_dx = dpdx(f.world);
    let world_dy = dpdy(f.world);
    let uv_dx = dpdx(f.uv);
    let uv_dy = dpdy(f.uv);
    let dp2perp = cross(world_dy, n);
    let dp1perp = cross(n, world_dx);
    // window y runs down: these are −∂p/∂u and −∂p/∂v
    let du = -(dp2perp * uv_dx.x + dp1perp * uv_dy.x);
    let dv = -(dp2perp * uv_dx.y + dp1perp * uv_dy.y);
    var tu = du * inverseSqrt(max(dot(du, du), 1e-12));
    var tv = cross(n, tu);
    tv *= select(-1.0, 1.0, dot(tv, dv) >= 0.0);
    if (f.tangent.w != 0.0) {
        tu = f.tangent.xyz;
        // glTF's bitangent runs up the image
        tv = -cross(n, tu) * select(-1.0, 1.0, f.tangent.w > 0.0);
    }
    let ua = vec2f(-f.world.z, f.world.y) * material.rock[0].x;
    let ub = f.world.xy * material.rock[0].x;
    let along = abs(n.z);
    let om = mix(textureSample(team_mask, material_sampler, ua), textureSample(team_mask, material_sampler, ub), along);
    let oa = mix(textureSample(emissive_texture, material_sampler, ua).rgb,
        textureSample(emissive_texture, material_sampler, ub).rgb, along);
    let overlay_n = mix(two_channel(textureSample(occlusion_texture, material_sampler, ua).rg),
        two_channel(textureSample(occlusion_texture, material_sampler, ub).rg), along);
    let ba = textureSample(base_texture, material_sampler, f.uv).rgb;
    let bm = textureSample(metal_rough_texture, material_sampler, f.uv);
    let bn = two_channel(textureSample(normal_texture, material_sampler, f.uv).rg);
    // the base's share
    let wall = 1.0 - clamp(n.y, 0.0, 1.0);
    let height = rock_power(om.a, material.rock[0].y) * material.rock[0].z;
    let share = 1.0 - clamp(wall * (height + wall), 0.0, 1.0);
    // reoriented normal mapping: the overlay, flattened by the base's share, over the base
    let t = vec3f(bn.xy * material.rock[1].x, bn.z + 1.0);
    let o = mix(vec3f(overlay_n.xy * material.rock[1].y, overlay_n.z), vec3f(0.0, 0.0, 1.0), share) * vec3f(-1.0, -1.0, 1.0);
    var d = t * dot(t, o) - o * t.z;
    var albedo = mix(rock_colour(oa, om.b, material.rock[3], material.rock[4].zw), rock_colour(ba, bm.b, material.rock[2], material.rock[4].xy), share);
    let metal = mix(om.r * material.rock[1].w, bm.r * material.rock[1].z, share) * f.color.r;
    var spec = mix(mix(material.rock[5].z, oa.r, material.rock[5].w), mix(material.rock[5].x, ba.r, material.rock[5].y), share);
    var rough = mix(rock_contrast(om.g * material.rock[7].x + material.rock[7].y, material.rock[7].z), rock_contrast(bm.g * material.rock[6].x + material.rock[6].y, material.rock[6].z), share);
    // Into the ground where painted: its colour, specular and roughness. STAND-IN (agreed with
    // Jiri, 16 November): Unreal's pass also lerps the normal to the ground's (the virtual
    // texture's, turned into the rock's frame), but with that a slab's apron over the top of a
    // cliff's slope takes the slope's normal and loses the moon's sheen: a dark band along the
    // lip that the reference look does not have. What
    // the virtual texture holds there is not found yet; until it is, the rock keeps its own
    // normal.
    albedo = mix(albedo, f.ground_colour.rgb, f.ground);
    spec = mix(spec, f.ground_colour.a, f.ground);
    rough = mix(rough, f.ground_normal.w, f.ground);
    d = normalize(d);
    var out: Rock;
    out.albedo = clamp(albedo, vec3f(0.0), vec3f(1.0));
    out.normal = normalize(tu * d.x + tv * d.y + n * d.z);
    out.metalness = clamp(metal, 0.0, 1.0);
    out.specular = clamp(spec, 0.0, 1.0);
    out.roughness = clamp(max(rough, material.rock[0].w), 0.0, 1.0);
    return out;
}

// Whether this program shades layered rock. Rock has a program of its own (`ROCK_PROGRAM`,
// lib/program_rock.wgsl; the model passes draw rock sections with it): the standard material
// and the rock in one fragment program are more than Apple's GPU compiler takes (it dies
// emitting the code), so each program holds one of the two and the other folds away.
fn rock_shaded() -> bool {
    return ROCK_PROGRAM;
}

// Lit colour and coverage of one fragment; alpha 0 means discard.
// A material fragment's shading normal: its own, turned on a double-sided back face, with
// its normal map.
fn material_normal(f: MaterialFragment) -> vec3f {
    if (rock_shaded()) {
        return rock_material(f).normal;
    }
    let world_dx = dpdx(f.world);
    let world_dy = dpdy(f.world);
    let uv_dx = dpdx(f.uv);
    let uv_dy = dpdy(f.uv);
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
    return n;
}

// A rock fragment, lit.
fn shade_rock(f: MaterialFragment) -> vec4f {
    let rock = rock_material(f);
    var surface: Surface;
    surface.position = f.world;
    surface.normal = rock.normal;
    surface.albedo = rock.albedo;
    surface.roughness = max(rock.roughness, 0.05);
    surface.metalness = rock.metalness;
    surface.occlusion = 1.0;
    surface.backside = 0.0;
    // Unreal's specular 0.5 is our full specular
    surface.specular = rock.specular * 2.0;
    surface.subsurface = vec3f(0.0);
    surface.model = LIGHT_STANDARD;
    if (f.lightmap.a > 0.5) {
        surface.model = LIGHT_LIGHTMAP;
        surface.lightmap = f.lightmap.rgb;
        surface.lightmap_sh = f.lightmap_sh;
        surface.sky_bent = f.sky_bent;
        surface.static_shadow = f.static_shadow;
    }
    let view = normalize(frame.eye.xyz - f.world);
    return vec4f(surface_light(surface, view, f.frag.xy), 1.0);
}

fn shade_material(f: MaterialFragment) -> vec4f {
    if (rock_shaded()) {
        return shade_rock(f);
    }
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
        alpha = mask_coverage(base.a, f.frag.xy);
    } else if (!has(ALPHA_BLEND)) {
        alpha = 1.0;
    }

    let n = material_normal(f);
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
    if (frame.counts.z == 1u) {
        // the Unreal model takes the material's own specular level and, for two-sided foliage,
        // its subsurface colour: lerp(colour, base colour x colour, tint)
        surface.specular *= material.shading.x;
        surface.subsurface = material.subsurface.rgb * mix(vec3f(1.0), base.rgb, material.subsurface.a);
    }
    surface.model = LIGHT_STANDARD;
    if (f.lightmap.a > 0.5) {
        surface.model = LIGHT_LIGHTMAP;
        surface.lightmap = f.lightmap.rgb;
        surface.lightmap_sh = f.lightmap_sh;
        surface.sky_bent = f.sky_bent;
        surface.static_shadow = f.static_shadow;
    }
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
    var lit: vec3f;
    if (f.unit > 0.5 && frame.unit_key.w > 0.5) {
        lit = unit_light(surface, view, f.frag.xy);
    } else {
        lit = surface_light(surface, view, f.frag.xy);
    }
    return vec4f(lit + emissive + glow, alpha);
}

// Alpha test of the depth passes.
fn masked_out(uv: vec2f) -> bool {
    let alpha = material.base_color.a * textureSample(base_texture, material_sampler, uv).a;
    return alpha < material.params.z;
}
