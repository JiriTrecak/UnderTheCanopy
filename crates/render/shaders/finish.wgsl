// What follows the tone mapper under the Unreal model (post.rs, `light.unreal.finish`): the
// tone mapper writes its display colour with a luma in alpha into an 8-bit picture; Unreal's
// FXAA reads that; a luma sharpen reads the anti-aliased picture and the
// scene's depth and writes the frame.

struct Finish {
    // the sharpen's intensity, clamp, relaxation and depth threshold (centimetres)
    sharpen: vec4f,
    // x: 1 when the output view encodes sRGB; y: 1 when the sharpen writes the picture the
    // upscale reads (the scene renders below the output's size); z: the upscale's unsharp mask
    output: vec4f,
}

@group(1) @binding(2) var picture: texture_2d<f32>;
@group(1) @binding(3) var linear_sampler: sampler;
@group(1) @binding(4) var<uniform> finish: Finish;

fn fxaa_tap(uv: vec2f) -> vec4f {
    let inset = 0.5 / vec2f(textureDimensions(picture));
    return textureSampleLevel(picture, linear_sampler, clamp(uv, inset, 1.0 - inset), 0.0);
}

// Unreal's FXAA 3.11 "console" pass (FXAA_PRESET 0 to 2: every anti-aliasing quality under
// Epic), on the display colour with the
// tone mapper's luma in alpha. The taps' reach (half a pixel, two pixels), the sharpness (8)
// and the thresholds (0.125, 0.05) are Unreal's own values for the pass.
@fragment
fn fs_fxaa(in: FullscreenOut) -> @location(0) vec4f {
    let uv = in.uv;
    let px = 1.0 / vec2f(textureDimensions(picture));
    // the four corners of the pixel: each tap the mean of four pixels
    let nw = fxaa_tap(uv + vec2f(-0.5, -0.5) * px).a;
    let sw = fxaa_tap(uv + vec2f(-0.5, 0.5) * px).a;
    let ne = fxaa_tap(uv + vec2f(0.5, -0.5) * px).a + 1.0 / 384.0;
    let se = fxaa_tap(uv + vec2f(0.5, 0.5) * px).a;
    let m = fxaa_tap(uv);
    let hi = max(max(nw, sw), max(ne, se));
    let lo = min(min(nw, sw), min(ne, se));
    if (max(m.a, hi) - min(m.a, lo) < max(hi * 0.125, 0.05)) {
        return vec4f(m.rgb, 1.0);
    }
    let se_nw = se - nw;
    let sw_ne = sw - ne;
    // along the edge (the 1/384 on one corner keeps this from being zero)
    let dir = normalize(vec2f(sw_ne + se_nw, sw_ne - se_nw));
    let a = fxaa_tap(uv - dir * 0.5 * px) + fxaa_tap(uv + dir * 0.5 * px);
    let dir2 = clamp(dir / (min(abs(dir.x), abs(dir.y)) * 8.0), vec2f(-2.0), vec2f(2.0));
    let b = (fxaa_tap(uv - dir2 * 2.0 * px) + fxaa_tap(uv + dir2 * 2.0 * px)) * 0.25 + a * 0.25;
    if (b.a < lo || b.a > hi) {
        return vec4f(a.rgb * 0.5, 1.0);
    }
    return vec4f(b.rgb, 1.0);
}

fn sharpen_tap(pixel: vec2i) -> vec3f {
    let last = vec2i(textureDimensions(picture)) - 1;
    return textureLoad(picture, clamp(pixel, vec2i(0), last), 0).rgb;
}

// Depth along the view at a pixel of the picture, in Unreal's centimetres.
fn sharpen_depth(pixel: vec2i) -> f32 {
    let size = vec2i(textureDimensions(picture));
    let uv = (vec2f(clamp(pixel, vec2i(0), size - 1)) + 0.5) / vec2f(size);
    return min(depth_at_uv(uv), 100000.0) * 100.0;
}

// A sharpening post-process material: a luma sharpen of the anti-aliased display colour against its four
// neighbours' brightest and darkest, held back where the neighbours' depths differ by more
// than the threshold, inside its depth window (0 to 500 m).
@fragment
fn fs_sharpen(in: FullscreenOut) -> @location(0) vec4f {
    let pixel = vec2i(in.clip.xy);
    let weights = vec3f(0.299, 0.587, 0.114);
    let c = sharpen_tap(pixel);
    let luma = dot(c, weights);
    let l_left = dot(sharpen_tap(pixel + vec2i(-1, 0)), weights);
    let l_right = dot(sharpen_tap(pixel + vec2i(1, 0)), weights);
    let l_up = dot(sharpen_tap(pixel + vec2i(0, -1)), weights);
    let l_down = dot(sharpen_tap(pixel + vec2i(0, 1)), weights);
    let lo = min(min(l_left, l_right), min(l_up, l_down)) - 0.000001;
    let hi = max(max(l_left, l_right), max(l_up, l_down));
    let d_left = sharpen_depth(pixel + vec2i(-1, 0));
    let d_right = sharpen_depth(pixel + vec2i(1, 0));
    let d_up = sharpen_depth(pixel + vec2i(0, -1));
    let d_down = sharpen_depth(pixel + vec2i(0, 1));
    let reach = max(max(d_left, d_right), max(d_up, d_down)) - min(min(d_left, d_right), min(d_up, d_down));
    let edge = clamp(finish.sharpen.w / (reach + 0.00001), 0.0, 1.0);
    var s = edge * (2.0 * luma - lo - hi) * clamp(finish.sharpen.z / (hi - lo), 0.0, 1.0) * finish.sharpen.x;
    s = clamp(s, -finish.sharpen.y, finish.sharpen.y);
    // (the depth window, by the left neighbour's depth: 0 to 50000 cm, no fall-off outside)
    if (abs(d_left - 25000.0) >= 50000.0) {
        s = 0.0;
    }
    let display = max(c * (luma / (luma + 0.0001)) * (1.0 + s), vec3f(0.0));
    if (finish.output.x > 0.5 && finish.output.y < 0.5) {
        return vec4f(srgb_decode(display), 1.0);
    }
    return vec4f(display, 1.0);
}

// The finished picture up to the output's size when the scene renders smaller: bilinear with
// a light unsharp mask (the render scale's own upscale, post.wgsl `scene_color`).
@fragment
fn fs_upscale(in: FullscreenOut) -> @location(0) vec4f {
    let t = 1.0 / vec2f(textureDimensions(picture));
    let c = textureSampleLevel(picture, linear_sampler, in.uv, 0.0).rgb;
    let n = textureSampleLevel(picture, linear_sampler, in.uv + vec2f(0.0, -t.y), 0.0).rgb
        + textureSampleLevel(picture, linear_sampler, in.uv + vec2f(0.0, t.y), 0.0).rgb
        + textureSampleLevel(picture, linear_sampler, in.uv + vec2f(-t.x, 0.0), 0.0).rgb
        + textureSampleLevel(picture, linear_sampler, in.uv + vec2f(t.x, 0.0), 0.0).rgb;
    let display = clamp(c + (c - n * 0.25) * finish.output.z, vec3f(0.0), vec3f(1.0));
    if (finish.output.x > 0.5) {
        return vec4f(srgb_decode(display), 1.0);
    }
    return vec4f(display, 1.0);
}
