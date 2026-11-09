// The water's mirror (water/mirror.rs, D126): the finished scene at half size with its
// view depth in alpha, then a chain of smaller copies. The water reads it the next frame
// where a reflected ray meets a wall, sharper where the ray ran short and blurrier the
// farther it ran (contact-hardening reflections).

@group(0) @binding(0) var scene: texture_2d<f32>;
// The resolved linear depth: the view depth rounded to half precision and the rest.
@group(0) @binding(1) var scene_depth: texture_2d<f32>;

// The smaller levels' layout has only these two.
@group(0) @binding(2) var larger: texture_2d<f32>;
@group(0) @binding(3) var linear_sampler: sampler;

struct VsOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    let uv = vec2f(f32((vid << 1u) & 2u), f32(vid & 2u));
    var out: VsOut;
    out.clip = vec4f(uv * 2.0 - 1.0, 0.0, 1.0);
    out.uv = vec2f(uv.x, 1.0 - uv.y);
    return out;
}

// The first level: four scene pixels averaged; the nearest of their depths.
@fragment
fn fs_build(in: VsOut) -> @location(0) vec4f {
    let size = vec2i(textureDimensions(scene));
    let at = vec2i(in.clip.xy) * 2;
    var color = vec3f(0.0);
    var depth = 1e9;
    for (var k = 0; k < 4; k++) {
        let p = min(at + vec2i(k & 1, k >> 1), size - 1);
        color += textureLoad(scene, p, 0).rgb;
        let d = textureLoad(scene_depth, p, 0).rg;
        depth = min(depth, d.r + d.g);
    }
    return vec4f(color * 0.25, depth);
}

// Each smaller level: the larger one filtered down (its alpha is not read).
@fragment
fn fs_down(in: VsOut) -> @location(0) vec4f {
    return textureSampleLevel(larger, linear_sampler, in.uv, 0.0);
}
