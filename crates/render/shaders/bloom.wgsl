// Bloom: a chain of levels from half the scene's size down by halves, each a 13-tap
// downsample of the one before (Jimenez's filter, as Unreal's and most engines' bloom); the
// first keeps only what exceeds a soft threshold and weights its groups by 1 / (1 + luma)
// (Karis), so a single bright pixel cannot flicker the glow.

struct Bloom {
    // threshold, knee, tap radius, 1 on the first level
    params: vec4f,
    // source texel size
    texel: vec4f,
}

@group(1) @binding(2) var<uniform> bloom: Bloom;
@group(1) @binding(3) var source: texture_2d<f32>;
@group(1) @binding(4) var source_sampler: sampler;

fn bright(uv: vec2f) -> vec3f {
    let color = max(textureSampleLevel(source, source_sampler, uv, 0.0).rgb, vec3f(0.0));
    if (bloom.params.w < 0.5) {
        return color;
    }
    let threshold = bloom.params.x;
    let knee = bloom.params.y;
    let peak = max(color.r, max(color.g, color.b));
    var soft = clamp(peak - threshold + knee, 0.0, 2.0 * knee);
    soft = soft * soft / (4.0 * knee + 0.00001);
    return color * (max(peak - threshold, soft) / max(peak, 0.00001));
}

fn tap(uv: vec2f, x: f32, y: f32) -> vec3f {
    return bright(uv + vec2f(x, y) * bloom.texel.xy * bloom.params.z);
}

fn luma(c: vec3f) -> f32 {
    return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}

@fragment
fn fs_main(in: FullscreenOut) -> @location(0) vec4f {
    let uv = in.uv;
    let a = tap(uv, -2.0, -2.0);
    let b = tap(uv, 0.0, -2.0);
    let c = tap(uv, 2.0, -2.0);
    let d = tap(uv, -1.0, -1.0);
    let e = tap(uv, 1.0, -1.0);
    let f = tap(uv, -2.0, 0.0);
    let g = tap(uv, 0.0, 0.0);
    let h = tap(uv, 2.0, 0.0);
    let i = tap(uv, -1.0, 1.0);
    let j = tap(uv, 1.0, 1.0);
    let k = tap(uv, -2.0, 2.0);
    let l = tap(uv, 0.0, 2.0);
    let m = tap(uv, 2.0, 2.0);
    // five overlapping boxes: the inner one half, the four corner ones an eighth each
    let boxes = array<vec3f, 5>(
        (d + e + i + j) * 0.25,
        (a + b + f + g) * 0.25,
        (b + c + g + h) * 0.25,
        (f + g + k + l) * 0.25,
        (g + h + l + m) * 0.25,
    );
    let weights = array<f32, 5>(0.5, 0.125, 0.125, 0.125, 0.125);
    var sum = vec3f(0.0);
    var total = 0.0;
    for (var n = 0; n < 5; n++) {
        let karis = select(1.0, 1.0 / (1.0 + luma(boxes[n])), bloom.params.w > 0.5);
        sum += boxes[n] * weights[n] * karis;
        total += weights[n] * karis;
    }
    return vec4f(sum / max(total, 0.00001), 1.0);
}
