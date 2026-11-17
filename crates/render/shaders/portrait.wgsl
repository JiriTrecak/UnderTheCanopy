// The portrait's tone pass (portrait.rs): the HDR model, its light premultiplied by its
// coverage over a transparent background, through the portrait's exposure and the world's
// AgX tone curve (lib/color.wgsl `agx_tone`) into the sRGB portrait image, premultiplied.

@group(0) @binding(0) var lit: texture_2d<f32>;
// x: the portrait's exposure
@group(0) @binding(1) var<uniform> tone: vec4f;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(uv * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let c = textureLoad(lit, vec2i(frag.xy), 0);
    let alpha = clamp(c.a, 0.0, 1.0);
    if (alpha <= 0.0) {
        return vec4f(0.0);
    }
    let shown = clamp(agx_tone(max(c.rgb, vec3f(0.0)) / alpha * tone.x), vec3f(0.0), vec3f(1.0));
    return vec4f(shown * alpha, alpha);
}
