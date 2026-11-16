// The final pass (renderer §4.1, step 9): upscale from the render scale with light
// sharpening, the biome's post effects (contact shade, bloom, volumetric haze; old
// atmosphere composite), then display encoding → the one tone mapper → the baked grade
// volume → vignette.
//
// The tone mapper is the old game's hue-preserving highlight shoulder in display space;
// at knee 0 it is bypassed and values clip at 1, exactly as today's outdoor frames.

struct Post {
    // x: vignette, y: shoulder knee (0 = clip), z: 1 when the output view encodes sRGB,
    // w: sharpening (0 at native scale)
    params: vec4f,
    // x: contact strength, y: bloom strength, z: 1 with haze, w: 0
    effects: vec4f,
    // contact and haze texture sizes (texels)
    sizes: vec4f,
    // the Unreal model's fog of war: rgb its colour; w: metres between the rings of its
    // edge's blur (0: none)
    fog_of_war: vec4f,
    // x: repeats of the edge's noise per metre; y, z: the strength's multiplier and sum;
    // w: texels across the blurred sight (`fog_seen`)
    fog_noise: vec4f,
}



@group(1) @binding(2) var scene: texture_2d<f32>;
@group(1) @binding(3) var grade: texture_3d<f32>;
@group(1) @binding(4) var linear_sampler: sampler;
@group(1) @binding(5) var<uniform> post: Post;
@group(1) @binding(6) var contact_map: texture_2d<f32>;
@group(1) @binding(7) var bloom_near: texture_2d<f32>;
@group(1) @binding(8) var bloom_mid: texture_2d<f32>;
@group(1) @binding(9) var bloom_far: texture_2d<f32>;
@group(1) @binding(10) var haze_map: texture_2d<f32>;
@group(1) @binding(11) var fog_noise: texture_2d<f32>;
// The sight blurred for the fog of war's edge (`fs_sight`), `post.fog_noise.w` texels a row
// (a buffer: the stage's sampled textures are all taken).
@group(1) @binding(12) var<storage, read> fog_seen: array<f32>;

// `fog_seen` at fog texture position `uv`, filtered.
fn seen_at(uv: vec2f) -> f32 {
    let side = post.fog_noise.w;
    let p = clamp(uv * side - 0.5, vec2f(0.0), vec2f(side - 1.0));
    let i = vec2u(p);
    let f = p - vec2f(i);
    let j = min(i + 1u, vec2u(u32(side) - 1u));
    let row = u32(side);
    let top = mix(fog_seen[i.y * row + i.x], fog_seen[i.y * row + j.x], f.x);
    let bottom = mix(fog_seen[j.y * row + i.x], fog_seen[j.y * row + j.x], f.x);
    return mix(top, bottom, f.y);
}

// How much of the ground at fog texture position `uv` is in sight: 1 in sight, 0 explored or
// never seen (the fog texture holds 90/255 for explored ground).
fn sight_at(uv: vec2f) -> f32 {
    let light = textureSampleLevel(fog_map, fog_sampler, clamp(uv, vec2f(0.0), vec2f(1.0)), 0.0).r;
    return clamp((light - 0.35294) / 0.64706, 0.0, 1.0);
}

// The Unreal model's fog of war, a post-process material that runs on
// the scene's light before the tone mapper. Out of sight the light becomes
// saturate(0.8 x light + 0.1) x the fog colour with a quarter of its saturation taken; in
// sight it stays. Between, the sight is blurred over 16 rings of 3 taps weighted by their
// radius, times 1.3, pushed by a drifting noise (v x mix(v, 1, noise)) and display-encoded.
// The blur depends on the sight alone, so it is drawn once a frame into `fog_seen`
// (`fs_sight`) and read here with one filtered tap.
fn unreal_fog_of_war(scene_light: vec3f, world: vec3f) -> vec3f {
    let uv = (world.xz + 0.5) * frame.fog.x;
    var seen = 1.0;
    if (sight_at(uv) != 1.0) {
        seen = seen_at(uv) * 1.3;
    }
    let at = world.xz * post.fog_noise.x + 0.4995;
    let t = frame.eye.w;
    let noise = 0.5 * (textureSampleLevel(fog_noise, repeat_sampler, at + t * vec2f(-0.07, -0.06), 0.0).r
        + textureSampleLevel(fog_noise, repeat_sampler, at + t * vec2f(0.04, -0.02), 0.0).g);
    let shown = clamp(srgb_encode(vec3f(seen * mix(seen, 1.0, noise))).x * post.fog_noise.y + post.fog_noise.z, 0.0, 1.0);
    let dim = clamp(scene_light * 0.8 + 0.1, vec3f(0.0), vec3f(1.0)) * post.fog_of_war.rgb;
    let fogged = dim + (dot(dim, vec3f(0.3, 0.59, 0.11)) - dim) * 0.25;
    return mix(fogged, scene_light, shown);
}

// The directions of the fog of war edge's taps, ring by ring: the angle turns 2.0944 radians a
// tap and 0.62 turns more after each ring of three (the loop's cosines and sines).
const RING_DIRECTIONS = array<vec2f, 48>(
    vec2f(-0.5000042, 0.8660230), vec2f(-0.4999915, -0.8660303), vec2f(1.0000000, 0.0000147),
    vec2f(-0.9685775, -0.2487118), vec2f(0.6996830, -0.7144534), vec2f(0.2688886, 0.9631713),
    vec2f(-0.0209021, -0.9997815), vec2f(0.8762849, 0.4817933), vec2f(-0.8553902, 0.5179841),
    vec2f(0.9573363, -0.2889762), vec2f(-0.2284122, 0.9735645), vec2f(-0.7289222, -0.6845966),
    vec2f(0.5357628, 0.8443685), vec2f(-0.9991262, 0.0417950), vec2f(0.4633719, -0.8861639),
    vec2f(-0.6692001, 0.7430822), vec2f(-0.3089234, -0.9510869), vec2f(0.9781261, 0.2080128),
    vec2f(-0.8956623, -0.4447348), vec2f(0.8329855, -0.5532948), vec2f(0.0626697, 0.9980343),
    vec2f(0.1875080, -0.9822631), vec2f(0.7569076, 0.6535220), vec2f(-0.9444220, 0.3287356),
    vec2f(0.9965051, -0.0835316), vec2f(-0.4259165, 0.9047625), vec2f(-0.5705850, -0.8212385),
    vec2f(0.3484179, 0.9373393), vec2f(-0.9859678, -0.1669357), vec2f(0.6375582, -0.7704022),
    vec2f(-0.8091241, 0.5876378), vec2f(-0.1043424, -0.9945414), vec2f(0.9134674, 0.4069120),
    vec2f(-0.7835693, -0.6213044), vec2f(0.9298519, -0.3679341), vec2f(-0.1462905, 0.9892417),
    vec2f(0.3877162, -0.9217788), vec2f(0.6044218, 0.7966645), vec2f(-0.9921432, 0.1251076),
    vec2f(0.9920852, 0.1255668), vec2f(-0.6047905, 0.7963846), vec2f(-0.3872896, -0.9219581),
    vec2f(0.1458326, 0.9893093), vec2f(-0.9296815, -0.3683644), vec2f(0.7838567, -0.6209417),
    vec2f(-0.9136556, 0.4064892), vec2f(0.1048027, -0.9944930), vec2f(0.8088520, 0.5880123),
);

// The sight at fog texture position `uv` blurred over 16 rings of 3 taps weighted by their
// radius (the fog of war's edge, `unreal_fog_of_war`).
fn blurred_sight(uv: vec2f) -> f32 {
    let step = post.fog_of_war.w * frame.fog.x;
    var sum = 0.0;
    for (var ring = 0; ring < 16; ring++) {
        let radius = f32(ring + 1) * step;
        var ring_sum = 0.0;
        for (var k = 0; k < 3; k++) {
            ring_sum += sight_at(uv + RING_DIRECTIONS[ring * 3 + k] * radius);
        }
        sum += ring_sum * f32(ring + 1);
    }
    // the weights: 3 taps at each of radii 1 to 16 steps
    return sum / (3.0 * 136.0);
}

// The blurred sight's picture (`fog_seen`): a texel a `post.fog_noise.w`th of the fog texture.
@fragment
fn fs_sight(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    return vec4f(blurred_sight(frag.xy / post.fog_noise.w), 0.0, 0.0, 1.0);
}

// The Unreal model's tone mapper, built into its look-up table pass: not Unreal's film
// curve but AgX. The
// scene's colour goes to ACES AP1 by Unreal's matrix, from AP1 to linear Rec.709 by a matrix
// without white adaptation, through AgX (inset, log2 over −12.47393…4.026069 stops, its
// contrast polynomial, outset, a 2.2 power), back to AP1 the same way and out by Unreal's AP1
// to sRGB. The colour grading between the first two steps is at its defaults (identity).
// Linear in, linear out.
fn agx_tone(linear: vec3f) -> vec3f {
    let ap1 = vec3f(
        dot(vec3f(0.613191, 0.339512, 0.0473663), linear),
        dot(vec3f(0.0702069, 0.916336, 0.01345), linear),
        dot(vec3f(0.0206189, 0.109567, 0.869607), linear),
    );
    let rec = vec3f(
        dot(vec3f(1.73125, -0.604043, -0.0801077), ap1),
        dot(vec3f(-0.131619, 1.13484, -0.00867943), ap1),
        dot(vec3f(-0.0245683, -0.12575, 1.06564), ap1),
    );
    let inset = vec3f(
        dot(rec, vec3f(0.842479, 0.0784336, 0.0792237)),
        dot(rec, vec3f(0.0423282, 0.878469, 0.0791661)),
        dot(rec, vec3f(0.0423757, 0.0784336, 0.879143)),
    );
    let stops = clamp(log2(max(inset, vec3f(1e-6))), vec3f(-12.4739), vec3f(4.02607)) + 12.4739;
    let x = stops * 0.0606061;
    let x2 = x * x;
    let x4 = x2 * x2;
    let curve = 15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4 - 6.868 * x2 * x + 0.4298 * x2
        + stops * 0.00721818 - 0.00232;
    let outset = vec3f(
        dot(curve, vec3f(1.19688, -0.0980209, -0.0990297)),
        dot(curve, vec3f(-0.0528969, 1.1519, -0.0989612)),
        dot(curve, vec3f(-0.0529716, -0.0980434, 1.15107)),
    );
    let shown = pow(max(outset, vec3f(0.0)), vec3f(2.2));
    let back = vec3f(
        dot(vec3f(0.603203, 0.326327, 0.0479841), shown),
        dot(vec3f(0.0701292, 0.919895, 0.0127605), shown),
        dot(vec3f(0.0221824, 0.116076, 0.940793), shown),
    );
    return max(vec3f(
        dot(vec3f(1.70505, -0.621791, -0.0832584), back),
        dot(vec3f(-0.130257, 1.1408, -0.0105485), back),
        dot(vec3f(-0.0240033, -0.128969, 1.15297), back),
    ), vec3f(0.0));
}

fn shoulder(c: vec3f, knee: f32) -> vec3f {
    let peak = max(c.r, max(c.g, c.b));
    if (knee <= 0.0 || peak <= knee) {
        return c;
    }
    let room = max(0.01, 1.0 - knee);
    let compressed = knee + room * (1.0 - exp(-(peak - knee) / room));
    return c * compressed / peak;
}

// The scene at `uv`: one texel at native scale; bilinear with a light unsharp mask
// when the scene renders at a lower resolution.
fn scene_color(uv: vec2f, frag: vec2f) -> vec3f {
    if (post.params.w <= 0.0) {
        return textureLoad(scene, vec2i(frag), 0).rgb;
    }
    let t = view.scene.zw;
    let c = textureSampleLevel(scene, linear_sampler, uv, 0.0).rgb;
    let n = textureSampleLevel(scene, linear_sampler, uv + vec2f(0.0, -t.y), 0.0).rgb
        + textureSampleLevel(scene, linear_sampler, uv + vec2f(0.0, t.y), 0.0).rgb
        + textureSampleLevel(scene, linear_sampler, uv + vec2f(-t.x, 0.0), 0.0).rgb
        + textureSampleLevel(scene, linear_sampler, uv + vec2f(t.x, 0.0), 0.0).rgb;
    return max(c + (c - n * 0.25) * post.params.w, vec3f(0.0));
}

// Contact shade upsampled with bilinear weights times depth similarity (old
// `contactShade`, which compared reconstructed positions). Most of the screen has no
// shade: when all four texels are unshaded the weights are skipped.
fn contact_shade(uv: vec2f, depth: f32) -> f32 {
    let size = post.sizes.xy;
    let pixel = uv * size - 0.5;
    let base = floor(pixel);
    let f = pixel - base;
    let last = vec2i(size) - 1;
    var shades: array<f32, 4>;
    var lowest = 1.0;
    for (var i = 0; i < 4; i++) {
        let texel = clamp(vec2i(base) + vec2i(i % 2, i / 2), vec2i(0), last);
        shades[i] = textureLoad(contact_map, texel, 0).r;
        lowest = min(lowest, shades[i]);
    }
    if (lowest > 0.996) {
        return 1.0;
    }
    var sum = 0.0;
    var weight = 0.0;
    for (var i = 0; i < 4; i++) {
        let offset = vec2f(f32(i % 2), f32(i / 2));
        let tuv = (base + offset + 0.5) / size;
        let bilinear = mix(1.0 - f, f, offset);
        let w = bilinear.x * bilinear.y * exp(-abs(depth_at_uv(tuv) - depth) * 2.0) + 0.00001;
        sum += shades[i] * w;
        weight += w;
    }
    return sum / weight;
}

// Depth of field for close cameras: the world beyond a few dozen metres goes soft, as a
// small creature's eye focused near it would see the forest, and the third-person view
// reads as tiny against giant scenery. Off at RTS pitches (the view fade). A golden-angle
// disk over the scene, each tap weighted by its own blur so the sharp foreground never
// smears into the background.
const DOF_START: f32 = 40.0;
const DOF_FULL: f32 = 260.0;
const DOF_RADIUS: f32 = 0.006;
const DOF_TAPS: i32 = 24;

fn dof_luminance(c: vec3f) -> f32 {
    return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}

fn close_view() -> f32 {
    return clamp((view.forward.y + 0.65) / 0.3, 0.0, 1.0);
}

fn blur_of(depth: f32) -> f32 {
    return smoothstep(DOF_START, DOF_FULL, min(depth, 4000.0));
}

fn depth_of_field(uv: vec2f, frag: vec2f, color: vec3f, depth: f32, close: f32) -> vec3f {
    let blur = blur_of(depth) * close;
    if (blur < 0.01) {
        return color;
    }
    let radius = DOF_RADIUS * blur * vec2f(view.scene.y * view.scene.z, 1.0);
    // The disk turns per pixel, so its taps never line up into a repeated pattern, and
    // bright taps count less (a Karis average), so a single glint cannot stamp copies of
    // itself across the blur.
    let spin = fract(52.9829189 * fract(dot(floor(frag), vec2f(0.06711056, 0.00583715)))) * 6.2831853;
    let centre = 1.0 / (1.0 + dof_luminance(color));
    var sum = color * centre;
    var weight = centre;
    for (var i = 0; i < DOF_TAPS; i++) {
        let r = sqrt((f32(i) + 0.5) / f32(DOF_TAPS));
        let a = f32(i) * 2.39996 + spin;
        let tuv = uv + vec2f(cos(a), sin(a)) * r * radius;
        let tap = textureSampleLevel(scene, linear_sampler, tuv, 0.0).rgb;
        let w = blur_of(depth_at_uv(tuv)) / (1.0 + dof_luminance(tap));
        sum += tap * w;
        weight += w;
    }
    return mix(color, sum / weight, blur);
}

// The haze upsampled the same way.
fn haze_at(uv: vec2f, depth: f32) -> vec4f {
    let size = post.sizes.zw;
    let pixel = uv * size - 0.5;
    let base = floor(pixel);
    let f = pixel - base;
    var sum = vec4f(0.0);
    var weight = 0.0;
    var nearest = vec4f(0.0, 0.0, 0.0, 1.0);
    var nearest_gap = 1e30;
    // Depth differences count relative to the distance, so far views (close cameras looking
    // along the forest) keep their edges; a pixel no texel matches takes the closest one.
    let tolerance = max(0.67, min(depth, 4000.0) * 0.03);
    for (var y = 0; y < 2; y++) {
        for (var x = 0; x < 2; x++) {
            let offset = vec2f(f32(x), f32(y));
            let tuv = (base + offset + 0.5) / size;
            let bilinear = mix(1.0 - f, f, offset);
            // Beyond 4 km is sky (haze.wgsl), resolved edge pixels included.
            let gap = abs(min(depth_at_uv(tuv), 4000.0) - min(depth, 4000.0));
            let w = bilinear.x * bilinear.y * exp(-gap / tolerance);
            let texel = clamp(vec2i(base + offset), vec2i(0), vec2i(size) - 1);
            let value = textureLoad(haze_map, texel, 0);
            sum += value * w;
            weight += w;
            if (gap < nearest_gap) {
                nearest_gap = gap;
                nearest = value;
            }
        }
    }
    if (weight < 0.001) {
        return nearest;
    }
    return sum / weight;
}

@fragment
fn fs_main(in: FullscreenOut) -> @location(0) vec4f {
    var hdr = scene_color(in.uv, in.clip.xy);
    let effects = post.effects;
    let close = close_view();
    if (close > 0.0) {
        hdr = depth_of_field(in.uv, in.clip.xy, hdr, depth_at_uv(in.uv), close);
    }
    if (effects.x > 0.0 || effects.y > 0.0 || effects.z > 0.0) {
        let depth = depth_at_uv(in.uv);
        if (effects.x > 0.0) {
            hdr *= mix(1.0, contact_shade(in.uv, depth), effects.x);
        }
        var glow = vec3f(0.0);
        if (effects.y > 0.0) {
            // Bloom carries the canopy shade so highlights cannot light the shade back up.
            glow = (textureSampleLevel(bloom_near, linear_sampler, in.uv, 0.0).rgb * 0.2
                + textureSampleLevel(bloom_mid, linear_sampler, in.uv, 0.0).rgb * 0.3
                + textureSampleLevel(bloom_far, linear_sampler, in.uv, 0.0).rgb * 0.5)
                * effects.y * canopy_light(world_at(in.uv, depth));
        }
        if (effects.w <= 0.0) {
            hdr += glow;
        }
        if (effects.z > 0.0) {
            let fog = haze_at(in.uv, depth);
            hdr = hdr * fog.a + fog.rgb;
        }
        if (effects.w > 0.0) {
            // Unreal's order: the fog of war material works on the scene with its air, and
            // the bloom is added in the tone mapper's pass after it.
            if (post.fog_of_war.w > 0.0 && frame.fog.y > 0.5) {
                hdr = unreal_fog_of_war(hdr, world_at(in.uv, depth));
            }
            hdr += glow;
        }
    } else if (effects.w > 0.0 && post.fog_of_war.w > 0.0 && frame.fog.y > 0.5) {
        hdr = unreal_fog_of_war(hdr, world_at(in.uv, depth_at_uv(in.uv)));
    }
    if (effects.w > 0.0) {
        // The Unreal model: exposure and the vignette on the scene's light, the tone mapper,
        // display encoding, then the grade's look-up table.
        var light = hdr * effects.w;
        // Unreal's natural vignette (cos⁴ falloff), a circle whatever the aspect
        let dims = vec2f(textureDimensions(scene));
        let aspect = dims.x / dims.y;
        let pos = (in.uv * 2.0 - 1.0) * vec2f(1.0, 1.0 / aspect) * (sqrt(2.0) / sqrt(1.0 + aspect * aspect))
            * post.params.x;
        let falloff = 1.0 / (dot(pos, pos) + 1.0);
        light *= falloff * falloff;
        // Unreal's look-up table pass (its LUT combine shader): the
        // tone mapper first (here AgX), its result display-encoded, and the grading table looked up with
        // that (Unreal's 16³ tables at c × 15/16 + ½/16, mixed by its weights; ours is baked
        // into `grade` already mixed).
        let size = f32(textureDimensions(grade).x);
        let toned = clamp(srgb_encode(agx_tone(light)), vec3f(0.0), vec3f(1.0));
        let film = textureSampleLevel(grade, linear_sampler, toned * ((size - 1.0) / size) + 0.5 / size, 0.0).rgb;
        if (post.params.z > 0.5) {
            return vec4f(srgb_decode(film), 1.0);
        }
        // (their tone mapper leaves a luma in alpha for the anti-aliasing pass)
        return vec4f(film, clamp(dot(film, vec3f(0.299, 0.587, 0.114)), 0.0, 1.0));
    }
    var display = srgb_encode(max(hdr, vec3f(0.0)));
    display = clamp(shoulder(display, post.params.y), vec3f(0.0), vec3f(1.0));
    let size = f32(textureDimensions(grade).x);
    let lut_uv = display * ((size - 1.0) / size) + 0.5 / size;
    display = textureSampleLevel(grade, linear_sampler, lut_uv, 0.0).rgb;
    display *= 1.0 - smoothstep(0.15, 0.72, length(in.uv - 0.5)) * post.params.x;
    if (post.params.z > 0.5) {
        return vec4f(srgb_decode(display), 1.0);
    }
    return vec4f(display, 1.0);
}
