// The one lighting model (renderer §4.2). Every lit material builds a `Surface` and
// calls `surface_light`; the material model picks how ambient light is gathered:
//
// - LIGHT_STANDARD (units, buildings, props, foliage): Lambert + GGX sun, flat ambient
//   and sky hemisphere over π, environment irradiance and reflections.
// - LIGHT_GROUND (terrain): the old game's ground lighting: energy-conserving GGX sun,
//   ambient tinted by the ground probe, environment reflections.
//
// Both receive the sun's PCF shadow and the canopy's dappled shade.

const PI: f32 = 3.14159265;
const LIGHT_STANDARD: u32 = 0u;
const LIGHT_GROUND: u32 = 1u;
// Lit as LIGHT_STANDARD with baked light of its own (the landscape's lightmap): the
// volume's baked light passes it by.
const LIGHT_BAKED: u32 = 2u;
// Lit as LIGHT_STANDARD from a lightmap of its own (a placed model's, Unreal's high-quality
// lightmap and sky occlusion: `Surface.lightmap`, `lightmap_sh`, `sky_bent`): the volume's
// baked light passes it by.
const LIGHT_LIGHTMAP: u32 = 3u;

struct Surface {
    position: vec3f,
    normal: vec3f,
    albedo: vec3f,
    roughness: f32,
    metalness: f32,
    // Ambient occlusion, applied to indirect light only.
    occlusion: f32,
    // Wrap lighting for thin foliage, 0–1.
    backside: f32,
    // 1 with specular highlights and reflections, 0 for hand-painted surfaces.
    specular: f32,
    model: u32,
    // LIGHT_LIGHTMAP: the lightmap's light (luminance times colour, before directionality),
    lightmap: vec3f,
    // its directionality: the light is `lightmap` × max(0, dot(lightmap_sh, (n.x, n.y, −n.z, 1)))
    // (Unreal's SH with its axes folded into ours),
    lightmap_sh: vec4f,
    // and the sky as baked there: xyz the bent normal (unit, ours), w the share of sky seen.
    sky_bent: vec4f,
    // LIGHT_LIGHTMAP: the stationary sun's baked shadow (its share of light, 0–1; below 0
    // without one): a baked surface takes it in place of the live shadow, as Unreal shades
    // static geometry under a stationary light beyond its dynamic shadow distance.
    static_shadow: f32,
    // Unreal's two-sided foliage: the colour of the light let through from behind (black: none).
    subsurface: vec3f,
}

// Unreal's default lit specular for a light of unit irradiance, its cosine in (its deferred
// light shader): GGX with a2 = roughness^4, the joint Smith approximation,
// Schlick's Fresnel with its 2 % floor; the specular colour 8 % times the specular level (our
// level 1 is Unreal's 0.5).
fn unreal_specular(s: Surface, view: vec3f, l: vec3f) -> vec3f {
    let n = s.normal;
    let h = normalize(l + view);
    let nl = clamp(dot(n, l), 0.0, 1.0);
    let nv = min(abs(dot(n, view)) + 1e-5, 1.0);
    let nh = clamp(dot(n, h), 0.0, 1.0);
    let vh = clamp(dot(view, h), 0.0, 1.0);
    let r = max(s.roughness, 0.02);
    let a2 = r * r * r * r;
    let d = (nh * a2 - nh) * nh + 1.0;
    let distribution = a2 / (PI * d * d);
    let a = r * r;
    let visibility = 0.5 / (nl * (nv * (1.0 - a) + a) + nv * (nl * (1.0 - a) + a));
    let f0 = mix(vec3f(0.04 * s.specular), s.albedo, s.metalness);
    let fc = pow(1.0 - vh, 5.0);
    let fresnel = clamp(50.0 * f0.g, 0.0, 1.0) * fc + (1.0 - fc) * f0;
    return distribution * visibility * fresnel * nl;
}

// Average radiance over the hemisphere around `n` (cosine weighted) from the
// environment's spherical harmonics.
fn environment_irradiance(n: vec3f) -> vec3f {
    let e = frame.environment;
    let c1 = 2.0 / 3.0;
    let c2 = 0.25;
    var r = e[0].rgb * 0.282095;
    r += c1 * 0.488603 * (e[1].rgb * n.y + e[2].rgb * n.z + e[3].rgb * n.x);
    r += c2 * 1.092548 * (e[4].rgb * n.x * n.y + e[5].rgb * n.y * n.z + e[7].rgb * n.x * n.z);
    r += c2 * 0.315392 * e[6].rgb * (3.0 * n.z * n.z - 1.0);
    r += c2 * 0.546274 * e[8].rgb * (n.x * n.x - n.y * n.y);
    return max(r, vec3f(0.0));
}

fn ground_probe(n: vec3f) -> vec3f {
    if (n.y >= 0.0) {
        return mix(frame.probe_side.rgb, frame.probe_up.rgb, n.y);
    }
    return mix(frame.probe_side.rgb, frame.probe_down.rgb, -n.y);
}

// The sky's fill: full on faces looking up, none on faces looking down (the ground's
// bounce added almost nothing and was removed, D121).
fn hemisphere(n: vec3f) -> vec3f {
    return frame.sky.rgb * (0.5 * n.y + 0.5);
}

// Split-sum environment BRDF, analytic fit (Karis).
fn environment_brdf(f0: vec3f, roughness: f32, nv: f32) -> vec3f {
    let c0 = vec4f(-1.0, -0.0275, -0.572, 0.022);
    let c1 = vec4f(1.0, 0.0425, 1.04, -0.04);
    let r = roughness * c0 + c1;
    let a004 = min(r.x * r.x, exp2(-9.28 * nv)) * r.x + r.y;
    let ab = vec2f(-1.04, 1.04) * a004 + r.zw;
    return f0 * ab.x + ab.y;
}

// The sun's share at `world` under Unreal's shadow cascades, after its projection
// pass at shadow quality 3: a 3 x 3 texel box over the 4 x 4
// texels round the point (Unreal's weights 1 - f, 1, 1, f a side: nine filtered comparisons a
// texel apart give exactly those), and the light takes the square of it. Unreal's compares
// softly, over a depth that is not one of its settings; ours compares hard at one and a half of the
// cascade's bias. The near cascade gives way to the far one over a short stretch of depth:
// Unreal blends the two there, ours picks one a pixel by a dither. (Sixteen plain reads with
// a soft comparison were more than Apple's GPU compiler takes in the model programs.)
fn cascade_shadow(world: vec3f, frag: vec2f) -> f32 {
    let near_share = 1.0 - clamp((view_depth(world) - frame.cascades.x) * frame.cascades.y, 0.0, 1.0);
    var clip = frame.shadow_matrix * vec4f(world, 1.0);
    var layer = 0;
    var bias = frame.cascade_bias.x;
    if (interleaved_gradient(frag) >= near_share) {
        clip = frame.shadow_matrix_far * vec4f(world, 1.0);
        layer = 1;
        bias = frame.cascade_bias.y;
    }
    let uv = clip.xy * vec2f(0.5, -0.5) + 0.5;
    if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0)) || clip.z >= 1.0) {
        return 1.0;
    }
    let depth = clip.z - bias * 1.5;
    var sum = 0.0;
    for (var k = 0; k < 9; k++) {
        let offset = vec2f(f32(k % 3) - 1.0, f32(k / 3) - 1.0) * frame.shadow.x;
        sum += textureSampleCompareLevel(shadow_map, shadow_sampler, uv + offset, layer, depth);
    }
    let lit = sum / 9.0;
    return lit * lit;
}

// Fraction of sunlight reaching `world`: an 8-tap rotated Vogel disk of hardware PCF
// lookups in the view-fitted sun map (`sun_shadow`, frame.wgsl); under a sun with a width
// (`light.shadowSpread`) its edge widens with the caster's distance.
fn sun_visibility(world: vec3f, normal: vec3f, frag: vec2f) -> f32 {
    if (frame.sun_direction.w < 0.5) {
        return 1.0;
    }
    if (frame.cascades.z > 0.5) {
        return cascade_shadow(world, frag);
    }
    let p = world + normal * frame.shadow.z;
    let clip = frame.shadow_matrix * vec4f(p, 1.0);
    let uv = clip.xy * vec2f(0.5, -0.5) + 0.5;
    let depth = clip.z - frame.shadow.w;
    if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0)) || depth >= 1.0) {
        return 1.0;
    }
    let angle = interleaved_gradient(frag) * 6.2831853;
    let radius = max(frame.shadow.y, 0.5) * frame.shadow.x;
    return sun_shadow(uv, depth, angle, radius);
}

// The sun's share at a surface under the Unreal model's stationary sun (their deferred light's
// shadow terms): inside the sun's dynamic shadow distance the live shadow map, as their
// cascades shade the whole scene there; beyond it a lightmapped surface's baked shadow, faded
// in over the last tenth of the distance. Without such a distance (or under the old model)
// a baked shadow wherever a surface has one.
fn stationary_shadow(s: Surface, n: vec3f, frag: vec2f) -> f32 {
    // how far the baked shadow has taken over: 0 the live map alone
    var far = 0.0;
    if (s.model == LIGHT_LIGHTMAP && s.static_shadow >= 0.0 && frame.counts.z == 1u && (frame.counts.y & 256u) == 0u) {
        let reach = f32(frame.counts.w);
        far = select(clamp((view_depth(s.position) - reach * 0.9) / (reach * 0.1), 0.0, 1.0), 1.0, reach <= 0.0);
        // (their deferred light squares the fade)
        far = far * far;
    }
    if (far >= 1.0) {
        return s.static_shadow;
    }
    // (one call to the live map: Apple's GPU compiler has little room left in the model programs)
    return mix(sun_visibility(s.position, n, frag), s.static_shadow, far);
}

// The overhead canopy's shade projected along the sun (old `overheadShade`): 0 in the
// open, the biome's strength under the crowns.
fn canopy_shade(p: vec3f) -> f32 {
    let s = frame.sun_direction.xyz;
    if (frame.canopy.w < 0.5 || p.y >= frame.canopy.y || s.y <= 0.01) {
        return 0.0;
    }
    let uv = (p.xz + s.xz * (frame.canopy.y - p.y) / s.y) * frame.canopy.x + frame.canopy_offset.xy;
    return textureSampleLevel(canopy_pattern, repeat_sampler, uv, 0.0).r * frame.canopy.z;
}

// The sun's share that comes through the canopy at `p`.
fn canopy_light(p: vec3f) -> f32 {
    return 1.0 - canopy_shade(p);
}

// Light `i`'s share at the surface (none beyond its range).
fn point_light(s: Surface, diffuse: vec3f, i: u32) -> vec3f {
    let light = lights.list[i];
    let to_light = light.position.xyz - s.position;
    let d = length(to_light);
    let range = light.position.w;
    if (d >= range) {
        return vec3f(0.0);
    }
    // Scenery lights with `falloff: linear` (color.w 1) fade linearly to their range in
    // light, broad pools (D118); spells' and effects' (0) take the windowed inverse
    // square. Scenery's default is Warcraft's (`warcraft_light`, D121).
    var falloff: f32;
    if (light.color.w > 0.5) {
        falloff = 1.0 - d / range;
    } else {
        falloff = pow(clamp(1.0 - pow(d / range, 4.0), 0.0, 1.0), 2.0) / max(d * d, 0.01);
    }
    let nl = max(dot(s.normal, to_light / max(d, 1e-4)), 0.0);
    return light.color.rgb * falloff * nl * diffuse / PI;
}

// A Warcraft light's share (color.w 2, D118 amended): Warcraft III lights in display
// values, `intensity · colour · (1 − d / range) · N·L`, which is this in linear light
// (its colour is packed as linear colour × intensity^2.2, `WARCRAFT_FALLOFF`).
fn warcraft_light(s: Surface, i: u32) -> vec3f {
    let light = lights.list[i];
    let to_light = light.position.xyz - s.position;
    let d = length(to_light);
    let range = light.position.w;
    if (d >= range) {
        return vec3f(0.0);
    }
    let nl = max(dot(s.normal, to_light / max(d, 1e-4)), 0.0);
    return light.color.rgb * pow((1.0 - d / range) * nl, 2.2);
}

// The lights reaching the surface, summed in their order: the light grid's cell lists
// every light that may reach it, so the lights it leaves out would add nothing. Warcraft
// lights sum apart and, as in Warcraft III, light a surface at most to its own colour:
// a strong orange light runs to yellow-white at its heart instead of deeper red.
fn point_light_sum(s: Surface, diffuse: vec3f) -> vec3f {
    var sum = vec3f(0.0);
    // (A capture measuring without point lights: audit.rs.)
    if (frame.counts.x == 0u || (frame.counts.y & 8u) != 0u) {
        return sum;
    }
    var warcraft = vec3f(0.0);
    let cell = vec2i(floor((s.position.xz - lights.grid.xy) * lights.grid.z));
    if (any(cell < vec2i(0)) || any(cell >= vec2i(lights.size.xy))) {
        return sum;
    }
    let at = (u32(cell.y) * lights.size.x + u32(cell.x)) * 2u;
    for (var word = 0u; word < 8u; word++) {
        var bits = lights.cells[at + word / 4u][word % 4u];
        while (bits != 0u) {
            let i = word * 32u + firstTrailingBit(bits);
            bits &= bits - 1u;
            if (lights.list[i].color.w > 1.5) {
                warcraft += warcraft_light(s, i);
            } else {
                sum += point_light(s, diffuse, i);
            }
        }
    }
    return sum + min(warcraft, vec3f(1.0)) * diffuse;
}

// A key light's terms on a surface (Lambert's cosine, wrapped for foliage; GGX
// specular per unit of irradiance; the Fresnel term).
struct Key {
    nl: f32,
    specular: vec3f,
    fresnel: vec3f,
}

fn key_terms(s: Surface, view: vec3f, l: vec3f) -> Key {
    let n = s.normal;
    let h = normalize(l + view);
    let nl = mix(clamp(dot(n, l), 0.0, 1.0), 1.0, s.backside);
    let nv = abs(dot(n, view)) + 1e-5;
    let nh = clamp(dot(n, h), 0.0, 1.0);
    let hv = clamp(dot(h, view), 0.0, 1.0);
    let r = max(s.roughness, 0.001);
    let a2 = r * r * r * r;
    let dd = (nh * a2 - nh) * nh + 1.0;
    let distribution = min(a2 / (PI * dd * dd), 32.0);
    let k = (r + 1.0) * (r + 1.0) / 8.0;
    let visibility = (nv / (nv * (1.0 - k) + k)) * (nl / (nl * (1.0 - k) + k));
    let f0 = mix(vec3f(0.04), s.albedo, s.metalness);
    let fresnel = f0 + (1.0 - f0) * pow(1.0 - hv, 5.0);
    let specular = distribution * visibility * fresnel * nl / (4.0 * nv * nl + 1e-5) * s.specular;
    return Key(nl, specular, fresnel);
}

struct VolumeLight {
    light: vec3f,
    dx: vec3f,
    dy: vec3f,
    dz: vec3f,
    sky: f32,
    bent: vec3f,
}

// One voxel of one slab of the volume's baked light (landscape.rs `VolumeFile`).
fn volume_voxel(slab: u32, c: vec3i) -> vec4f {
    let n = vec3i(frame.volume_size.xyz);
    let q = clamp(c, vec3i(0), n - 1);
    let i = ((slab * u32(n.y) + u32(q.y)) * u32(n.z) + u32(q.z)) * u32(n.x) + u32(q.x);
    let v = volume_light[i];
    return vec4f(unpack2x16float(v.x), unpack2x16float(v.y));
}

// A slab of the volume at grid coordinate `g` (voxel centres at +0.5), trilinear.
fn volume_slab(slab: u32, g: vec3f) -> vec4f {
    let q = g - 0.5;
    let i = vec3i(floor(q));
    let f = q - floor(q);
    var out = vec4f(0.0);
    for (var k = 0; k < 8; k++) {
        let d = vec3i(k & 1, (k >> 1) & 1, (k >> 2) & 1);
        let w = mix(1.0 - f, f, vec3f(d));
        out += volume_voxel(slab, i + d) * (w.x * w.y * w.z);
    }
    return out;
}

// The volume's baked light at `p`: the diffuse light's terms and the sky's visibility and
// bent normal.
fn volume_sample(p: vec3f) -> VolumeLight {
    let g = (p - frame.volume.xyz) / frame.volume.w;
    let a = volume_slab(0u, g);
    let r = volume_slab(1u, g);
    let gg = volume_slab(2u, g);
    let b = volume_slab(3u, g);
    var out: VolumeLight;
    out.light = a.rgb;
    out.sky = a.a;
    out.dx = vec3f(r.x, gg.x, b.x);
    out.dy = vec3f(r.y, gg.y, b.y);
    out.dz = vec3f(r.z, gg.z, b.z);
    out.bent = vec3f(r.w, gg.w, b.w);
    return out;
}

// Outgoing linear radiance of a surface lit by the frame's environment.
fn surface_light(s: Surface, view: vec3f, frag: vec2f) -> vec3f {
    let n = s.normal;
    let key = key_terms(s, view, frame.sun_direction.xyz);
    let nl = key.nl;
    let specular = key.specular;
    let fresnel = key.fresnel;
    let nv = abs(dot(n, view)) + 1e-5;
    let r = max(s.roughness, 0.001);
    let f0 = mix(vec3f(0.04), s.albedo, s.metalness);
    let diffuse = s.albedo * (1.0 - s.metalness);
    // Surfaces facing away from the sun receive no direct light: skip the shadow taps.
    var shadowed = 0.0;
    if (nl > 0.0) {
        shadowed = stationary_shadow(s, n, frag);
    }
    let sun = frame.sun.rgb * shadowed;
    // (Captures may measure without the reflections or the irradiance: audit.rs.)
    let reflection = environment_irradiance(reflect(-view, n)) * environment_brdf(f0, r, nv) * s.specular
        * select(1.0, 0.0, (frame.counts.y & 1u) != 0u);
    let irradiance = select(1.0, 0.0, (frame.counts.y & 2u) != 0u);

    // The Unreal model (under trial, docs/renderer.md, the Unreal lighting model, D182): Unreal's default lit shading
    // for every surface, ground included: the sun (Lambert and GGX, in lux), one sky light
    // whose upper hemisphere has the sky's radiance and lower its own colour, its reflections,
    // and the local lights. No canopy, canyon, probe or environment terms.
    if (frame.counts.z == 1u) {
        // (Captures may measure without any specular, as Unreal's reflection captures are
        // rendered: audit.rs.)
        let shine = select(1.0, 0.0, (frame.counts.y & 32u) != 0u);
        let to_sun = frame.sun_direction.xyz;
        var lit = sun * (diffuse * clamp(dot(n, to_sun), 0.0, 1.0) / PI + unreal_specular(s, view, to_sun) * shine);
        let leaf = any(s.subsurface > vec3f(0.0));
        if (leaf) {
            // Unreal's two-sided foliage: the light through the leaf, wrapped round its back
            // (saturate((0.5 - N.L) / 1.5^2)) and scattered towards the viewer who looks into
            // the light (GGX of a2 = 0.36 on saturate(-V.L)), by the leaf's subsurface colour.
            var through = shadowed;
            if (nl <= 0.0) {
                through = stationary_shadow(s, n, frag);
            }
            let wrap = clamp((0.5 - dot(n, to_sun)) * 0.444444, 0.0, 1.0);
            let towards = clamp(-dot(view, to_sun), 0.0, 1.0);
            let lobe = towards * towards * -0.64 + 1.0;
            lit += frame.sun.rgb * through * s.subsurface * wrap * (0.36 / (PI * lobe * lobe));
        }
        let fe = environment_brdf(f0, r, nv);
        // The sky light (its cubemap's harmonics in `environment`, the lower hemisphere its own
        // colour): its light on the surface and, along the reflection, its reflection.
        var sky_normal = n;
        var sky_seen = 1.0;
        // the baked light before the surface's colour
        var baked_light = vec3f(0.0);
        // what the back of a leaf takes: the baked light on the opposite normal, the sky seen
        var baked_behind = vec3f(0.0);
        var sky_open = 1.0;
        if (s.model == LIGHT_LIGHTMAP) {
            baked_behind = s.lightmap * max(dot(s.lightmap_sh, vec4f(-n.x, -n.y, n.z, 1.0)), 0.0);
            sky_open = s.sky_bent.w;
            // Unreal's lightmapped surface (LightmapCommon.ush, BasePassPixelShader.usf
            // GetSkyLighting): the lightmap's light by its directionality; the stationary sky
            // light through its baked bent normal, weighted towards the surface's own normal
            // as more of the sky is seen, the bent normal's share lit as an area light.
            baked_light = s.lightmap * max(dot(s.lightmap_sh, vec4f(n.x, n.y, -n.z, 1.0)), 0.0);
            let seen = s.sky_bent.w;
            let weight = 1.0 - (1.0 - seen) * (1.0 - seen);
            sky_normal = mix(s.sky_bent.xyz, n, weight);
            sky_seen = seen * mix(clamp(dot(s.sky_bent.xyz, n), 0.0, 1.0), 1.0, weight);
        } else if (frame.volume_size.w > 0.5 && s.model != LIGHT_BAKED) {
            // Unreal's volumetric lightmap: the baked light's diffuse SH, and the sky seen
            // along the bent normal, weighted towards the surface's own normal as more is seen.
            let v = volume_sample(s.position + n * 0.25);
            baked_light = max(v.light + v.dx * n.x + v.dy * n.y + v.dz * n.z, vec3f(0.0));
            baked_behind = max(v.light - v.dx * n.x - v.dy * n.y - v.dz * n.z, vec3f(0.0));
            let seen = clamp(v.sky, 0.0, 1.0);
            sky_open = seen;
            let bent = normalize(v.bent + vec3f(0.0, 1e-4, 0.0));
            sky_normal = normalize(mix(bent, n, seen));
            sky_seen = seen * mix(clamp(dot(bent, n), 0.0, 1.0), 1.0, seen);
        }
        // Unreal's diffuse takes the sky light whole: no share is held back for the reflection
        // (Captures may measure without the sky light, leaving the baked light: audit.rs.)
        let sky_light = environment_irradiance(sky_normal) * sky_seen * irradiance;
        let baked = diffuse * baked_light;
        let sky_diffuse = diffuse * sky_light;
        var sky_specular = environment_irradiance(reflect(-view, n)) * fe * s.specular * shine;
        let average = frame.environment[0].w;
        if (average > 0.0) {
            // Unreal's reflection environment under a stationary sky light (its
            // ComputeMixingWeight): reflections are scaled by the surface's
            // indirect irradiance (the luminance of its baked and sky light, as its base pass
            // stores it) over the reflections' average brightness; mirror-like surfaces
            // (roughness under 0.1) are left alone, from 0.3 the scaling is whole.
            let irradiance = dot(baked_light + sky_light, vec3f(0.3, 0.59, 0.11));
            let rough = clamp(r * 5.0 - 0.5, 0.0, 1.0);
            let mixing = rough * rough * (3.0 - 2.0 * rough);
            sky_specular *= mix(1.0, min(irradiance / max(average, 1e-4), 10000.0), mixing);
        } else {
            sky_specular *= sky_seen;
        }
        // Unreal's ambient occlusion (screen-space times the material's) darkens what its base
        // pass lit, the baked and the sky light; reflections take its specular occlusion
        // (their reflection pass: saturate((N.V + occlusion)^(roughness squared) - 1 + occlusion)).
        // (Captures may measure without it, or look at it alone: audit.rs.)
        let screen = select(screen_occlusion(frag), 1.0, (frame.counts.y & 64u) != 0u);
        if ((frame.counts.y & 128u) != 0u) {
            return vec3f(screen * screen) * 0.2;
        }
        let occlusion = screen * s.occlusion;
        let reflected = clamp(pow(nv + occlusion, r * r) - 1.0 + occlusion, 0.0, 1.0);
        var behind = vec3f(0.0);
        if (leaf) {
            // Unreal's base pass: subsurface colour x (the baked light and the sky on the opposite
            // normal, the sky by its baked visibility alone)
            behind = s.subsurface * (baked_behind + environment_irradiance(-n) * sky_open * irradiance);
        }
        return lit + (sky_diffuse + baked + behind) * occlusion + sky_specular * reflected + point_light_sum(s, diffuse);
    }

    var direct: vec3f;
    var indirect: vec3f;
    if (s.model == LIGHT_GROUND) {
        direct = sun * (diffuse * (1.0 - fresnel) * (1.0 - s.metalness) * nl / PI + specular);
        let fs = exp2((-5.55473 * nv - 6.98316) * nv);
        let rough_f = vec3f((1.0 - r) * (1.0 - r));
        let fi = f0 + (max(rough_f, f0) - f0) * fs;
        let probe = mix(frame.probe_down.rgb, ground_probe(n), s.occlusion) * s.occlusion;
        indirect = frame.ambient.rgb * (1.0 - fi) * diffuse * (1.0 - s.metalness) * probe + reflection;
    } else {
        direct = sun * (diffuse * nl / PI + specular);
        let fe = environment_brdf(f0, r, nv);
        indirect = ((frame.ambient.rgb + hemisphere(n)) * diffuse / PI
            + diffuse * environment_irradiance(n) * irradiance * (1.0 - fe)) * s.occlusion
            + reflection * s.occlusion;
    }
    // The crowns take the sun; the cool sky still reaches the shade beneath them, and
    // the lights of spells and fires shine in it undimmed.
    let shade = canopy_shade(s.position);
    return direct * (1.0 - shade)
        + canyon_light_facing(indirect * (1.0 - shade * frame.canopy_offset.z), s.position, n.y)
        + point_light_sum(s, diffuse);
}

// A live model under the atmosphere's unit light (D121, `light.units`): its own key and
// flat fill instead of the sun, ambient, sky and environment, as Warcraft III lights
// units with a rig of their own; the scenery's, spells' and effects' lights reach it as
// they reach everything. A key that is the sun keeps the sun's shadows and the canopy's
// shade.
fn unit_light(s: Surface, view: vec3f, frag: vec2f) -> vec3f {
    let key = key_terms(s, view, frame.unit_key_direction.xyz);
    let diffuse = s.albedo * (1.0 - s.metalness);
    var lit = 1.0;
    if (frame.unit_key_direction.w > 0.5) {
        if (key.nl > 0.0) {
            lit = sun_visibility(s.position, s.normal, frag);
        }
        lit *= canopy_light(s.position);
    }
    let direct = frame.unit_key.rgb * lit * (diffuse * key.nl / PI + key.specular);
    let fill = canyon_light(frame.unit_fill.rgb * diffuse / PI * s.occlusion, s.position);
    return direct + fill + point_light_sum(s, diffuse);
}

// Distance haze towards the surroundings colour (beyond the map only).
fn haze(color: vec3f, distance: f32) -> vec3f {
    let t = smoothstep(frame.haze_range.x, frame.haze_range.y, distance) * 0.82;
    return mix(color, frame.haze.rgb, t);
}
