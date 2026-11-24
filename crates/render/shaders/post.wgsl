// The final pass (renderer §4.1, step 9): upscale from the render scale with light
// sharpening, the fog of war on the scene's light, bloom, then the exposure, the natural
// vignette, the AgX tone curve, display encoding and the grade's look-up table.

struct Post {
    // x: vignette, y: exposure, z: 1 when the output view encodes sRGB, w: sharpening
    // (0 at native scale)
    params: vec4f,
    // x: bloom strength (0: none)
    effects: vec4f,
    // the fog of war: rgb its colour; w: metres between the rings of its edge's blur (0: none)
    fog_of_war: vec4f,
    // x: repeats of the edge's noise per metre; y, z: the strength's multiplier and sum;
    // w: texels across the blurred sight (`fog_seen`)
    fog_noise: vec4f,
}

@group(1) @binding(2) var scene: texture_2d<f32>;
@group(1) @binding(3) var grade: texture_3d<f32>;
@group(1) @binding(4) var linear_sampler: sampler;
@group(1) @binding(5) var<uniform> post: Post;
@group(1) @binding(7) var bloom_near: texture_2d<f32>;
@group(1) @binding(8) var bloom_mid: texture_2d<f32>;
@group(1) @binding(9) var bloom_far: texture_2d<f32>;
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
    let light = textureSampleLevel(fog_of_war_map, frame_sampler, clamp(uv, vec2f(0.0), vec2f(1.0)), 0.0).r;
    return clamp((light - 0.35294) / 0.64706, 0.0, 1.0);
}

// The fog of war, a post-process material that runs on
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
// A low-resolution level read with a 3 x 3 tent of bilinear taps a texel apart: a smooth
// upsample, with none of plain bilinear's blocks.
fn tent(level: texture_2d<f32>, uv: vec2f) -> vec3f {
    let texel = 1.0 / vec2f(textureDimensions(level));
    var sum = vec3f(0.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let weight = select(1.0, 2.0, x == 0) * select(1.0, 2.0, y == 0);
            sum += textureSampleLevel(level, linear_sampler, uv + vec2f(f32(x), f32(y)) * texel, 0.0).rgb * weight;
        }
    }
    return sum / 16.0;
}

@fragment
fn fs_sight(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    return vec4f(blurred_sight(frag.xy / post.fog_noise.w), 0.0, 0.0, 1.0);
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

@fragment
fn fs_main(in: FullscreenOut) -> @location(0) vec4f {
    var hdr = scene_color(in.uv, in.clip.xy);
    // Unreal's order: the fog of war material works on the scene with its air, and the bloom
    // is added in the tone mapper's pass after it.
    if (post.fog_of_war.w > 0.0 && frame.fog.y > 0.5) {
        hdr = unreal_fog_of_war(hdr, world_at(in.uv, depth_at_uv(in.uv)));
    }
    if (post.effects.x > 0.0) {
        hdr += (tent(bloom_near, in.uv) * 0.2 + tent(bloom_mid, in.uv) * 0.3
            + tent(bloom_far, in.uv) * 0.5) * post.effects.x;
    }
    // (The base colour alone, a measuring view, leaves untoned: audit.rs.)
    if ((frame.counts.y & AUDIT_SHOW_ALBEDO) != 0u) {
        let plain = clamp(srgb_encode(hdr), vec3f(0.0), vec3f(1.0));
        if (post.params.z > 0.5) {
            return vec4f(hdr, 1.0);
        }
        return vec4f(plain, clamp(dot(plain, vec3f(0.299, 0.587, 0.114)), 0.0, 1.0));
    }
    // The exposure and the vignette on the scene's light, the tone mapper, display encoding,
    // then the grade's look-up table.
    var light = hdr * post.params.y;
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
    // (the tone mapper leaves a luma in alpha for the anti-aliasing pass)
    return vec4f(film, clamp(dot(film, vec3f(0.299, 0.587, 0.114)), 0.0, 1.0));
}
