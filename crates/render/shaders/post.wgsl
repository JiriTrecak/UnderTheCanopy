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
    // x: clarity, y: bloom threshold, z: bloom knee, w: 1 when the bloom chain is a plain
    // blur (clarity on), so bloom thresholds its blurred levels
    finish: vec4f,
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

// Depth of field for close cameras, as a lens focused on what the camera follows: sharp
// at the focus distance (`view.forward.w`), softening behind it towards the forest and in
// front of it, the circle of confusion of a thin lens, (d − f) / d, signed (near < 0). A
// golden-angle disk gathers each pixel's neighbours; a neighbour counts only as far as its
// own blur reaches (scatter as gather), and one behind a sharper pixel no further than
// that pixel's blur, so sharp edges stay clean. Off at RTS pitches (the view fade).
// Off for now (Jiri, 2026-11-13: the blur reads badly).
const DOF_ON: bool = false;
const DOF_MAX: f32 = 0.0045;
const DOF_TAPS: i32 = 32;

fn dof_luminance(c: vec3f) -> f32 {
    return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}

fn close_view() -> f32 {
    return clamp((view.forward.y + 0.65) / 0.3, 0.0, 1.0);
}

// The signed circle of confusion at `depth`: 0 in focus, towards 1 far behind, below 0
// in front (a lens close to the ground blurs what passes right before it).
fn confusion(depth: f32) -> f32 {
    let focus = max(view.forward.w, 1.0);
    let d = max(min(depth, 4000.0), 0.1);
    return clamp((d - focus) / d, -1.0, 1.0);
}

fn depth_of_field(uv: vec2f, frag: vec2f, color: vec3f, depth: f32, close: f32) -> vec3f {
    let centre_coc = abs(confusion(depth)) * close;
    if (centre_coc < 0.02) {
        return color;
    }
    let aspect = vec2f(view.scene.y * view.scene.z, 1.0);
    let reach = DOF_MAX * centre_coc;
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
        let tuv = uv + vec2f(cos(a), sin(a)) * r * reach * aspect;
        let tap_depth = depth_at_uv(tuv);
        var tap_coc = abs(confusion(tap_depth)) * close;
        if (tap_depth > depth) {
            tap_coc = min(tap_coc, centre_coc);
        }
        // Counts as far as its own blur reaches this pixel.
        let covers = clamp((tap_coc - r * centre_coc) / max(centre_coc * 0.25, 0.001) + 1.0, 0.0, 1.0);
        let tap = textureSampleLevel(scene, linear_sampler, tuv, 0.0).rgb;
        let w = covers / (1.0 + dof_luminance(tap));
        sum += tap * w;
        weight += w;
    }
    return sum / weight;
}

// The haze upsampled to the scene with a joint bilateral filter (as three-good-godrays'
// compositor): the 4 × 4 low-resolution texels around the pixel, each weighted by a
// Gaussian of its distance and by how close its depth lies to the pixel's, relative to
// that depth, so light behind an edge never bleeds onto it; a pixel no texel matches
// takes the closest one.
fn haze_at(uv: vec2f, depth: f32) -> vec4f {
    let size = post.sizes.zw;
    let pixel = uv * size - 0.5;
    let base = floor(pixel);
    let f = pixel - base;
    let d = min(depth, 4000.0);
    var sum = vec4f(0.0);
    var weight = 0.0;
    var nearest = vec4f(0.0, 0.0, 0.0, 1.0);
    var nearest_gap = 1e30;
    for (var y = -1; y <= 2; y++) {
        for (var x = -1; x <= 2; x++) {
            let offset = vec2f(f32(x), f32(y));
            let texel = clamp(vec2i(base + offset), vec2i(0), vec2i(size) - 1);
            let tuv = (vec2f(texel) + 0.5) / size;
            // Beyond 4 km is sky (haze.wgsl), resolved edge pixels included.
            let gap = abs(min(depth_at_uv(tuv), 4000.0) - d);
            let relative = gap / max(d * 0.02, 0.05);
            let spread = offset - f;
            let w = exp(-0.5 * dot(spread, spread)) * exp(-0.5 * relative * relative);
            let value = textureLoad(haze_map, texel, 0);
            sum += value * w;
            weight += w;
            if (gap < nearest_gap) {
                nearest_gap = gap;
                nearest = value;
            }
        }
    }
    if (weight < 0.0001) {
        return nearest;
    }
    return sum / weight;
}

fn chain_luminance(c: vec3f) -> f32 {
    return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}

// What of a blurred level exceeds bloom's soft threshold (bloom.wgsl `bright`).
fn over_threshold(color: vec3f) -> vec3f {
    let threshold = post.finish.y;
    let knee = post.finish.z;
    let peak = max(color.r, max(color.g, color.b));
    var soft = clamp(peak - threshold + knee, 0.0, 2.0 * knee);
    soft = soft * soft / (4.0 * knee + 0.00001);
    return color * (max(peak - threshold, soft) / max(peak, 0.00001));
}

// Local contrast: the pixel's brightness against its wide surroundings' (the bloom
// chain's two widest levels), raised by `amount` as a ratio, so darks beside lights
// deepen and lights beside darks brighten; hues hold, and the ratio is bounded so no
// halo grows around strong edges.
fn clarity(uv: vec2f, color: vec3f, amount: f32) -> vec3f {
    let around = textureSampleLevel(bloom_mid, linear_sampler, uv, 0.0).rgb * 0.4
        + textureSampleLevel(bloom_far, linear_sampler, uv, 0.0).rgb * 0.6;
    let ratio = (chain_luminance(color) + 0.02) / (chain_luminance(around) + 0.02);
    return color * clamp(pow(ratio, amount), 0.6, 1.7);
}

@fragment
fn fs_main(in: FullscreenOut) -> @location(0) vec4f {
    var hdr = scene_color(in.uv, in.clip.xy);
    if (post.finish.x > 0.0) {
        hdr = clarity(in.uv, hdr, post.finish.x);
    }
    let effects = post.effects;
    let close = close_view();
    if (DOF_ON && close > 0.0) {
        hdr = depth_of_field(in.uv, in.clip.xy, hdr, depth_at_uv(in.uv), close);
    }
    if (effects.x > 0.0 || effects.y > 0.0 || effects.z > 0.0) {
        let depth = depth_at_uv(in.uv);
        if (effects.x > 0.0) {
            hdr *= mix(1.0, contact_shade(in.uv, depth), effects.x);
        }
        if (effects.y > 0.0) {
            // Bloom carries the canopy shade so highlights cannot light the shade back up.
            var glow = textureSampleLevel(bloom_near, linear_sampler, in.uv, 0.0).rgb * 0.2
                + textureSampleLevel(bloom_mid, linear_sampler, in.uv, 0.0).rgb * 0.3
                + textureSampleLevel(bloom_far, linear_sampler, in.uv, 0.0).rgb * 0.5;
            if (post.finish.w > 0.5) {
                glow = over_threshold(glow);
            }
            hdr += glow * effects.y * canopy_light(world_at(in.uv, depth));
        }
        if (effects.z > 0.0) {
            let fog = haze_at(in.uv, depth);
            hdr = hdr * fog.a + fog.rgb;
        }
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
