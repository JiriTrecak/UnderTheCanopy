// The glow of the caustics' lines: their light blurred across the repeating texture, one
// axis a pass. The first pass blurs the sharp lines along x (`fs_across`); the second
// blurs that along y and keeps the sharp lines beside it (`fs_down`), so the water reads
// each line's crisp core (r) and the light dimming round it (g).

@group(0) @binding(0) var blurred: texture_2d<f32>;
@group(0) @binding(1) var sharp: texture_2d<f32>;

// Texels of spread (the Gaussian's sigma) and how far the taps reach either side.
const SIGMA: f32 = 2.5;
const REACH: i32 = 7;

struct VsOut {
    @builtin(position) clip: vec4f,
}

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    let uv = vec2f(f32((vid << 1u) & 2u), f32(vid & 2u));
    var out: VsOut;
    out.clip = vec4f(uv * 2.0 - 1.0, 0.0, 1.0);
    return out;
}

fn blur(at: vec2i, step: vec2i) -> f32 {
    let size = vec2i(textureDimensions(blurred));
    var sum = 0.0;
    var total = 0.0;
    for (var i = -REACH; i <= REACH; i++) {
        let w = exp(-f32(i * i) / (2.0 * SIGMA * SIGMA));
        let texel = ((at + step * i) % size + size) % size;
        sum += textureLoad(blurred, texel, 0).r * w;
        total += w;
    }
    return sum / total;
}

@fragment
fn fs_across(in: VsOut) -> @location(0) vec4f {
    return vec4f(blur(vec2i(in.clip.xy), vec2i(1, 0)), 0.0, 0.0, 1.0);
}

@fragment
fn fs_down(in: VsOut) -> @location(0) vec4f {
    let at = vec2i(in.clip.xy);
    return vec4f(textureLoad(sharp, at, 0).r, blur(at, vec2i(0, 1)), 0.0, 1.0);
}
