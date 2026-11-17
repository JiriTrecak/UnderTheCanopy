// Unreal's screen-space ambient occlusion at quality 90: three levels at shader quality 4,
// its passes (setup, the quarter and half resolution steps and the final one). Spaces: view space x right, y up, z into
// the screen; depths in Unreal's centimetres; ScreenPos −1…1 with y up.
//
// The input is the occlusion prepass: the shading normal (0–1) and the view depth of what the
// forward pass will shade. The result, one f32 a pixel, goes into the frame's volume buffer
// (`screen_occlusion` in frame.wgsl reads it).

struct Params {
    // the view's axes in the world: a world normal's x, y and z in view space are its dots
    right: vec4f,
    up: vec4f,
    forward: vec4f,
    // 1 / tan(half the horizontal view), width / height, depth units to centimetres, the mip
    // threshold (their AmbientOcclusionMipThreshold)
    view: vec4f,
    // power, bias / 1000, intensity, mip blend
    look: vec4f,
    // their radius in the shader at the full, half and quarter level; the fade's scale
    radius: vec4f,
    // the fade's add; depths from here on are nothing (the cleared prepass)
    fade: vec4f,
    // where the result starts in `result` (words), its width in pixels, the directions the
    // picture's own level samples (6, or 3 under their shader quality 4)
    place: vec4u,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var scene_normal: texture_2d<f32>;
@group(0) @binding(2) var scene_depth: texture_2d<f32>;
@group(0) @binding(3) var farthest: texture_2d<f32>;
@group(0) @binding(4) var farthest_out: texture_storage_2d<r32float, write>;
@group(0) @binding(5) var setup_half: texture_2d<f32>;
@group(0) @binding(6) var setup_half_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(7) var setup_quarter: texture_2d<f32>;
@group(0) @binding(8) var setup_quarter_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(9) var occlusion_quarter: texture_2d<f32>;
@group(0) @binding(10) var occlusion_quarter_out: texture_storage_2d<r32float, write>;
@group(0) @binding(11) var occlusion_half: texture_2d<f32>;
@group(0) @binding(12) var occlusion_half_out: texture_storage_2d<r32float, write>;
@group(0) @binding(13) var<storage, read_write> result: array<u32>;
// The full level before its denoise (`cs_denoise`).
@group(0) @binding(14) var open_full_out: texture_storage_2d<r32float, write>;
@group(0) @binding(15) var open_full: texture_2d<f32>;

// Their setup texture keeps depth in half floats over this.
const DEPTH_SCALE: f32 = 131072.0;
// Their sample set (six directions on the unit disc), walked in three steps each way.
const DIRECTIONS = array<vec2f, 6>(
    vec2f(0.000, 0.200),
    vec2f(0.325, 0.101),
    vec2f(0.272, -0.396),
    vec2f(-0.385, -0.488),
    vec2f(-0.711, 0.274),
    vec2f(0.060, 0.900),
);
// Unreal's three-sample set (shader quality 3 and under, at the picture's own level).
const DIRECTIONS3 = array<vec2f, 3>(
    vec2f(0.0, -0.43),
    vec2f(0.406, 0.5698),
    vec2f(-0.58, 0.814),
);
// Their randomization texture (Unreal's SystemTextures: sixteen rotation-and-scale bases
// repeating 4 × 4, as a sampler returns its two signed bytes), [y % 4][x % 4].
const BASES = array<vec2f, 16>(
    vec2f(0.94117647, 0.50196081), vec2f(0.26274511, 0.85882354), vec2f(0.57647061, 0.87843138), vec2f(0.88235295, 0.75686276),
    vec2f(0.34901962, 0.86666667), vec2f(0.77254903, 0.77254903), vec2f(0.011764706, 0.59607846), vec2f(0.14901961, 0.8509804),
    vec2f(0.68235296, 0.94117647), vec2f(0.50196081, 0.94901961), vec2f(0.88235295, 0.57647061), vec2f(0.11764706, 0.65882355),
    vec2f(0.16078432, 0.72941178), vec2f(0.94901961, 0.68627453), vec2f(0.40392157, 0.98039216), vec2f(0.76078433, 0.89019608),
);

fn clamped(p: vec2i, size: vec2u) -> vec2i {
    return clamp(p, vec2i(0), vec2i(size) - 1);
}

// Their depth similarity.
fn alike(a: f32, b: f32, scale: f32) -> f32 {
    return clamp(1.0 - abs(a - b) * scale, 0.0, 1.0);
}

// What the 8-bit targets of their passes keep.
fn stored(v: f32) -> f32 {
    return round(clamp(v, 0.0, 1.0) * 255.0) / 255.0;
}

// The prepass's depth in centimetres.
fn depth_at(p: vec2i) -> f32 {
    return textureLoad(scene_depth, clamped(p, textureDimensions(scene_depth)), 0).r * params.view.z;
}

// The prepass's normal as their final pass decodes its 10-bit buffer (× 2 − 1, not unit).
fn normal_at(p: vec2i) -> vec3f {
    return textureLoad(scene_normal, clamped(p, textureDimensions(scene_normal)), 0).rgb * 2.0 - 1.0;
}

// The first level down: each texel from its 2 × 2 of the picture: the farthest depth (also
// their depth pyramid's first level, which every occlusion sample reads) and the normals
// weighted by how near each depth is to it.
@compute @workgroup_size(8, 8)
fn cs_setup_half(@builtin(global_invocation_id) id: vec3u) {
    let size = textureDimensions(setup_half_out);
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }
    let p = vec2i(id.xy) * 2;
    var depths: array<f32, 4>;
    var normals: array<vec3f, 4>;
    var far = 0.0;
    for (var i = 0; i < 4; i++) {
        let q = p + vec2i(i & 1, i >> 1);
        depths[i] = depth_at(q);
        let n = normal_at(q);
        normals[i] = n * inverseSqrt(max(dot(n, n), 1e-20)) * 0.5 + 0.5;
        far = max(far, depths[i]);
    }
    let threshold = params.view.w / 2.0;
    var sum = vec4f(0.0001);
    for (var i = 0; i < 4; i++) {
        sum += vec4f(normals[i], 1.0) * alike(depths[i], far, threshold);
    }
    textureStore(farthest_out, vec2i(id.xy), vec4f(far, 0.0, 0.0, 0.0));
    textureStore(setup_half_out, vec2i(id.xy), vec4f(sum.rgb / sum.w, far / DEPTH_SCALE));
}

// The second level down, from the first's setup.
@compute @workgroup_size(8, 8)
fn cs_setup_quarter(@builtin(global_invocation_id) id: vec3u) {
    let size = textureDimensions(setup_quarter_out);
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }
    let above = textureDimensions(setup_half);
    let p = vec2i(id.xy) * 2;
    var taps: array<vec4f, 4>;
    var far = 0.0;
    for (var i = 0; i < 4; i++) {
        let t = textureLoad(setup_half, clamped(p + vec2i(i & 1, i >> 1), above), 0);
        let n = t.rgb * 2.0 - 1.0;
        taps[i] = vec4f(n * inverseSqrt(max(dot(n, n), 1e-20)) * 0.5 + 0.5, t.a * DEPTH_SCALE);
        far = max(far, taps[i].a);
    }
    let threshold = params.view.w / 4.0;
    var sum = vec4f(0.0001);
    for (var i = 0; i < 4; i++) {
        sum += vec4f(taps[i].rgb, 1.0) * alike(taps[i].a, far, threshold);
    }
    textureStore(setup_quarter_out, vec2i(id.xy), vec4f(sum.rgb / sum.w, far / DEPTH_SCALE));
}

// The farthest depth at a ScreenPos: their depth pyramid's first level, read at its texel.
fn horizon_depth(at: vec2f) -> f32 {
    let size = textureDimensions(farthest);
    let uv = vec2f(at.x * 0.5 + 0.5, 0.5 - at.y * 0.5);
    return textureLoad(farthest, clamped(vec2i(floor(uv * vec2f(size))), size), 0).r;
}

// One pixel of a level: its unoccluded share from the six directions (their WedgeWithNormal
// samples: on each side the largest of three steps of how far the neighbouring depth rises
// over the pixel's own plane, squared away from 1). `normal` as the pass decodes it (not
// unit), `scale` the level's size against the picture (1, 2 or 4), `radius` its radius.
fn open_share(pixel: vec2u, size: vec2u, depth: f32, normal: vec3f, scale: f32, radius: f32, count: i32) -> f32 {
    let uv = (vec2f(pixel) + 0.5) / vec2f(size);
    let screen = vec2f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    let fov = vec3f(params.view.x, params.view.y * params.view.x, 1.0);
    let unfov = 1.0 / fov;
    var nv = vec3f(dot(normal, params.right.xyz), dot(normal, params.up.xyz), dot(normal, params.forward.xyz));
    nv *= inverseSqrt(max(dot(nv, nv), 1e-20));
    // the bias lifts the pixel off its own surface
    let position = vec3f(screen * depth, depth) + params.look.y * depth * scale * (nv * fov);
    let basis = BASES[(pixel.y % 4u) * 4u + (pixel.x % 4u)] * 2.0 - 1.0;
    let turned = basis * (radius * depth);
    let per_depth = fov.xy / position.z;
    let base_x = turned * per_depth;
    let base_y = vec2f(-turned.y, turned.x) * per_depth;
    let centre = position.xy / position.z;
    let scaled_normal = nv * (0.08 * depth);
    var sum = 0.0001;
    for (var i = 0; i < count; i++) {
        var direction = DIRECTIONS[i];
        if (count == 3) {
            direction = DIRECTIONS3[i];
        }
        let local = direction.x * base_x + direction.y * base_y;
        var sides = vec2f(0.0);
        for (var step = 1; step <= 3; step++) {
            let reach = local * (f32(step) / 3.0);
            let left = centre + reach;
            let right = centre - reach;
            let zl = horizon_depth(left);
            let zr = horizon_depth(right);
            let dl = (vec3f(left * zl, zl) - position) * unfov;
            let dr = (vec3f(right * zr, zr) - position) * unfov;
            sides = max(sides, vec2f(
                clamp(dot(dl, scaled_normal) / dot(dl, dl), 0.0, 1.0),
                clamp(dot(dr, scaled_normal) / dot(dr, dr), 0.0, 1.0),
            ));
        }
        sum += (1.0 - sides.x) * (1.0 - sides.x) + (1.0 - sides.y) * (1.0 - sides.y);
    }
    // (their constants: for six directions and for three)
    return sum * select(0.0833326, 0.166664, count == 3);
}

// The quarter level: no level below it.
@compute @workgroup_size(8, 8)
fn cs_quarter(@builtin(global_invocation_id) id: vec3u) {
    let size = textureDimensions(occlusion_quarter_out);
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }
    let own = textureLoad(setup_quarter, vec2i(id.xy), 0);
    let depth = own.a * DEPTH_SCALE;
    var open = 1.0;
    if (depth < params.fade.y) {
        open = open_share(id.xy, size, depth, own.rgb * 2.0 - 1.0, 4.0, params.radius.z, 6);
    }
    textureStore(occlusion_quarter_out, vec2i(id.xy), vec4f(stored(open), 0.0, 0.0, 0.0));
}

// The half level: its own samples mixed with the quarter's, read over 3 × 3 of its texels and
// weighted by likeness of depth and normal.
@compute @workgroup_size(8, 8)
fn cs_half(@builtin(global_invocation_id) id: vec3u) {
    let size = textureDimensions(occlusion_half_out);
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }
    let own = textureLoad(setup_half, vec2i(id.xy), 0);
    let depth = own.a * DEPTH_SCALE;
    var open = 1.0;
    if (depth < params.fade.y) {
        let normal = own.rgb * 2.0 - 1.0;
        open = open_share(id.xy, size, depth, normal, 2.0, params.radius.y, 6);
        let below = textureDimensions(occlusion_quarter);
        let at = (vec2f(id.xy) + 0.5) / vec2f(size) * vec2f(below);
        var weights = 0.0001;
        var mixed = 0.0001;
        for (var j = -1; j <= 1; j++) {
            for (var i = -1; i <= 1; i++) {
                let q = clamped(vec2i(floor(at + vec2f(f32(i), f32(j)))), below);
                let s = textureLoad(setup_quarter, q, 0);
                let w = max(1.0 - abs(s.a * DEPTH_SCALE - depth) * 0.003, 0.0)
                    * clamp(dot(s.rgb * 2.0 - 1.0, normal), 0.0, 1.0);
                weights += w;
                mixed += textureLoad(occlusion_quarter, q, 0).r * w;
            }
        }
        open = mix(open, mixed / weights, params.look.w);
    }
    textureStore(occlusion_half_out, vec2i(id.xy), vec4f(stored(open), 0.0, 0.0, 0.0));
}

// The half level when it is the lowest (Unreal's quality of two levels, at scale
// 2): six directions, nothing mixed in.
@compute @workgroup_size(8, 8)
fn cs_half_alone(@builtin(global_invocation_id) id: vec3u) {
    let size = textureDimensions(occlusion_half_out);
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }
    let own = textureLoad(setup_half, vec2i(id.xy), 0);
    let depth = own.a * DEPTH_SCALE;
    var open = 1.0;
    if (depth < params.fade.y) {
        open = open_share(id.xy, size, depth, own.rgb * 2.0 - 1.0, 2.0, params.radius.y, 6);
    }
    textureStore(occlusion_half_out, vec2i(id.xy), vec4f(stored(open), 0.0, 0.0, 0.0));
}

// The picture's own level: its samples mixed with the half's (2 × 2), faded with distance,
// then their power and intensity.
@compute @workgroup_size(8, 8)
fn cs_full(@builtin(global_invocation_id) id: vec3u) {
    let size = textureDimensions(scene_depth);
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }
    let depth = depth_at(vec2i(id.xy));
    var open = 1.0;
    if (depth < params.fade.y) {
        let normal = normal_at(vec2i(id.xy));
        open = open_share(id.xy, size, depth, normal, 1.0, params.radius.x, i32(params.place.z));
        let below = textureDimensions(occlusion_half);
        let at = (vec2f(id.xy) + 0.5) / vec2f(size) * vec2f(below);
        var weights = 0.0001;
        var mixed = 0.0001;
        for (var k = 0; k < 4; k++) {
            let offset = vec2f(f32(k & 1) - 0.5, f32(k >> 1) - 0.5);
            let q = clamped(vec2i(floor(at + offset)), below);
            let s = textureLoad(setup_half, q, 0);
            let w = max(1.0 - abs(s.a * DEPTH_SCALE - depth) * 0.003, 0.0)
                * clamp(dot(s.rgb * 2.0 - 1.0, normal), 0.0, 1.0);
            weights += w;
            mixed += textureLoad(occlusion_half, q, 0).r * w;
        }
        open = mix(open, mixed / weights, params.look.w);
    }
    textureStore(open_full_out, vec2i(id.xy), vec4f(open, 0.0, 0.0, 0.0));
}

// The full level's denoise, then the fade, power and intensity. Unreal rotates its samples by
// a 4 x 4 noise texture and leaves the dots to its temporal anti-aliasing; with FXAA they stay
// a fixed grid of dots in the shade. One 4 x 4 average, weighted by depth so no occlusion
// bleeds across an edge, takes exactly that tile out.
@compute @workgroup_size(8, 8)
fn cs_denoise(@builtin(global_invocation_id) id: vec3u) {
    let size = textureDimensions(scene_depth);
    if (id.x >= size.x || id.y >= size.y) {
        return;
    }
    let depth = depth_at(vec2i(id.xy));
    var open = 1.0;
    if (depth < params.fade.y) {
        var sum = 0.0;
        var weights = 0.0;
        for (var y = -2; y <= 1; y++) {
            for (var x = -2; x <= 1; x++) {
                let q = clamped(vec2i(id.xy) + vec2i(x, y), size);
                let w = max(1.0 - abs(depth_at(q) - depth) / (depth * 0.03 + 5.0), 0.0);
                sum += textureLoad(open_full, q, 0).r * w;
                weights += w;
            }
        }
        open = sum / max(weights, 0.0001);
        open = mix(open, 1.0, clamp(depth * params.radius.w + params.fade.x, 0.0, 1.0));
        open = 1.0 - (1.0 - pow(abs(open), params.look.x)) * params.look.z;
    }
    result[params.place.x + id.y * params.place.y + id.x] = bitcast<u32>(stored(open));
}
