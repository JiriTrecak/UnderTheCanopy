// Ground details (details.rs, D133): flat cut-outs lying on the ground, lit like it. A
// piece's colour is straight, bled past its edge, its coverage in alpha (the pack stores
// images un-premultiplied, D26); its relief holds a normal (red and
// green, along the image's right and down) and a height (blue) the sun shades it by and
// that casts a short contact shadow, on the piece and on the ground beside it.

struct Record {
    // The piece in the atlas: corner and size.
    rect: vec4f,
    // The image's right on the ground (x, z).
    tangent: vec2f,
    // Metres across and down the image.
    extent: vec2f,
    // Metres the relief's white stands up.
    relief: f32,
    pad0: f32,
    pad1: f32,
    pad2: f32,
}

@group(1) @binding(0) var<storage, read> records: array<Record>;
@group(1) @binding(1) var detail_albedo: texture_2d<f32>;
@group(1) @binding(2) var detail_relief: texture_2d<f32>;
@group(1) @binding(3) var detail_sampler: sampler;

// How dark a contact shadow gets: the share of the light it takes.
const CONTACT: f32 = 0.62;
// The coverage a piece's square holds outside the piece (2.5 of 255).
const COVER_FLOOR: f32 = 0.0098;
// Height taps towards the sun.
const TAPS: i32 = 5;

struct DetailOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) local: vec2f,
    @location(2) slope: vec2f,
    @location(3) @interpolate(flat) record: u32,
}

@vertex
fn vs_main(
    @location(0) position: vec3f,
    @location(1) local: vec2f,
    @location(2) slope: vec2f,
    @location(3) record: u32,
) -> DetailOut {
    var out: DetailOut;
    out.world = position;
    out.local = local;
    out.slope = slope;
    out.record = record;
    out.clip = frame.view_proj * vec4f(position, 1.0);
    return out;
}

@fragment
fn fs_main(in: DetailOut) -> SceneOut {
    let d = records[in.record];
    let uv = d.rect.xy + in.local * d.rect.zw;
    let texel = textureSample(detail_albedo, detail_sampler, uv);
    // A piece's square keeps a trace of coverage everywhere, so its colour survives the
    // cook past the edge; that trace is no coverage.
    let cover = clamp((texel.a - COVER_FLOOR) / (1.0 - COVER_FLOOR), 0.0, 1.0);
    let relief = textureSample(detail_relief, detail_sampler, uv);

    // The ground's frame under the piece: its normal, the image's right and down on it.
    let up = normalize(vec3f(in.slope.x, sqrt(max(1.0 - dot(in.slope, in.slope), 0.04)), in.slope.y));
    let flat_right = vec3f(d.tangent.x, 0.0, d.tangent.y);
    let right = normalize(flat_right - up * dot(flat_right, up));
    let down = cross(right, up);

    // How much of the sun the relief towards it hides: a ray from the surface to the sun
    // against the height, over the reach of the tallest shadow.
    let sun = frame.sun_direction.xyz;
    let to_sun = vec3f(dot(sun, right), dot(sun, down), dot(sun, up));
    let rise = max(to_sun.z, 0.12);
    let reach = d.relief / rise;
    let step_uv = to_sun.xy * reach / max(d.extent, vec2f(0.001));
    let here = relief.b * d.relief;
    let soft = d.relief * 0.2 + 0.0001;
    var hidden = 0.0;
    for (var i = 0; i < TAPS; i++) {
        let t = (f32(i) + 0.6) / f32(TAPS);
        let at = clamp(in.local + step_uv * t, vec2f(0.0), vec2f(1.0));
        let h = textureSample(detail_relief, detail_sampler, d.rect.xy + at * d.rect.zw).b * d.relief;
        hidden = max(hidden, (h - here - reach * t * rise) / soft);
    }
    // Only where the sun reaches at all, and none once it is at the horizon.
    let open = sun_visibility(in.world, up, in.clip.xy) * smoothstep(0.02, 0.2, to_sun.z);
    let shadow = clamp(hidden, 0.0, 1.0) * open * CONTACT;

    let bump = relief.xy * 2.0 - 1.0;
    let normal = normalize(right * bump.x + down * bump.y
        + up * sqrt(max(1.0 - dot(bump, bump), 0.05)));
    var surface: Surface;
    surface.position = in.world;
    surface.normal = normal;
    surface.albedo = texel.rgb;
    surface.roughness = 0.9;
    surface.metalness = 0.0;
    surface.occlusion = 1.0;
    surface.backside = 0.0;
    surface.specular = 1.0;
    surface.model = LIGHT_STANDARD;
    // lit as the ground under it is: its baked light too (D186), where the ground has one
    surface = with_ground_light(surface);
    let lit = surface_light(surface, normalize(frame.eye.xyz - in.world), in.clip.xy);

    // The piece under its own shadow, and the shadow alone on the ground beside it.
    let alpha = cover + (1.0 - cover) * shadow;
    if (alpha < 0.004) {
        discard;
    }
    let seen = lit * frame_shade(in.world) * cover * (1.0 - shadow);
    let sunk = mix(seen, frame.abyss.rgb * alpha, abyss_depth(in.world));
    var out: SceneOut;
    out.color = vec4f(fogged_premultiplied(in.world, sunk, alpha), alpha);
    out.depth = encode_depth(view_depth(in.world));
    return out;
}
