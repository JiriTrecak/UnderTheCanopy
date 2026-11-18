// The quick light bake (bake.rs, D186): every ground texel and probe counts the sky it sees
// along a batch of sky directions, each drawn as a depth map of the static scene. A point is
// open to the sky along a direction where it lies at or above the map's depth there.

struct Batch {
    // the batch's first direction, its directions, ground texels, probes
    counts: vec4u,
    // the maps' texels across and down, 1 / across
    map: vec4f,
    // the probe volume: its origin (xyz) and step; its probes along x, height and z
    probe_origin: vec4f,
    probe_size: vec4u,
    // how far a ground texel's test point is lifted along its normal and towards the sky
    offsets: vec4f,
}

struct Direction {
    view_proj: mat4x4f,
    // xyz towards the sky; w 1 / its height (the cosine to the vertical)
    towards: vec4f,
}

@group(0) @binding(0) var<uniform> batch: Batch;
@group(0) @binding(1) var<storage, read> directions: array<Direction>;
@group(0) @binding(2) var maps: texture_depth_2d_array;
// per ground texel: its position (w 1), its normal
@group(0) @binding(3) var<storage, read> ground: array<vec4f>;
// per ground texel and probe: the directions it sees, weighted (xyz), and their weight (w)
@group(0) @binding(4) var<storage, read_write> ground_counts: array<vec4f>;
@group(0) @binding(5) var<storage, read_write> probe_counts: array<vec4f>;

// How much of `p` the batch's map `layer` (direction `k`) leaves open to the sky: four depth
// comparisons, bilinear, so the counts change smoothly between texels.
fn open_sky(k: u32, layer: u32, p: vec3f) -> f32 {
    let clip = directions[k].view_proj * vec4f(p, 1.0);
    let uv = vec2f(clip.x * 0.5 + 0.5, 0.5 - clip.y * 0.5);
    let t = uv * batch.map.xy - 0.5;
    let i = vec2i(floor(t));
    let f = t - floor(t);
    let last = vec2i(batch.map.xy) - 1;
    var open = vec4f(0.0);
    for (var c = 0; c < 4; c++) {
        let at = clamp(i + vec2i(c & 1, c >> 1), vec2i(0), last);
        let depth = textureLoad(maps, at, i32(layer), 0);
        open[c] = select(0.0, 1.0, clip.z <= depth);
    }
    return mix(mix(open.x, open.y, f.x), mix(open.z, open.w, f.x), f.y);
}

// `open_sky` with one comparison, at the nearest texel (probes: they lie two metres apart).
fn open_sky_nearest(k: u32, layer: u32, p: vec3f) -> f32 {
    let clip = directions[k].view_proj * vec4f(p, 1.0);
    let uv = vec2f(clip.x * 0.5 + 0.5, 0.5 - clip.y * 0.5);
    let at = clamp(vec2i(uv * batch.map.xy), vec2i(0), vec2i(batch.map.xy) - 1);
    return select(0.0, 1.0, clip.z <= textureLoad(maps, at, i32(layer), 0));
}

@compute @workgroup_size(64)
fn ground_sky(@builtin(global_invocation_id) id: vec3u) {
    let i = id.x;
    if (i >= batch.counts.z) {
        return;
    }
    let position = ground[2u * i];
    let normal = ground[2u * i + 1u].xyz;
    var sum = ground_counts[i];
    for (var j = 0u; j < batch.counts.y; j++) {
        let k = batch.counts.x + j;
        let towards = directions[k].towards;
        let facing = dot(normal, towards.xyz);
        if (facing <= 0.0) {
            continue;
        }
        // cosine-weighted about the vertical, counted about the texel's own normal
        let weight = facing * towards.w;
        let p = position.xyz + normal * batch.offsets.x + towards.xyz * batch.offsets.y;
        let open = open_sky(k, j, p) * weight;
        sum += vec4f(towards.xyz * open, open);
    }
    ground_counts[i] = sum;
}

@compute @workgroup_size(64)
fn probe_sky(@builtin(global_invocation_id) id: vec3u) {
    let i = id.x;
    if (i >= batch.counts.w) {
        return;
    }
    let n = batch.probe_size.xyz;
    let x = i % n.x;
    let z = (i / n.x) % n.z;
    let y = i / (n.x * n.z);
    let p = batch.probe_origin.xyz + (vec3f(f32(x), f32(y), f32(z)) + 0.5) * batch.probe_origin.w;
    var sum = probe_counts[i];
    for (var j = 0u; j < batch.counts.y; j++) {
        let k = batch.counts.x + j;
        let towards = directions[k].towards.xyz;
        let open = open_sky_nearest(k, j, p);
        sum += vec4f(towards * open, open);
    }
    probe_counts[i] = sum;
}

// --- One bounce ---------------------------------------------------------------------------
// The sun's light sent back by the static scene: from each ground texel and probe, rays along
// some of the sky directions (and, for a probe, their mirrors downwards) march over the scene's
// top surface (its depth from straight above) until they enter it; the surface there sends
// back its albedo times the sun on it (its shadow from the sun's own depth map) over pi. A ray
// that rises out of the scene sees the sky, which the sky light already gives.

struct Bounce {
    // the scene from straight above, and along the sun
    zenith: mat4x4f,
    sun_view: mat4x4f,
    // rgb the sun's irradiance (lux); w the albedo where no picture (< 0: the picture)
    sun: vec4f,
    // xyz towards the sun
    to_sun: vec4f,
    // height at depth 0 and at depth 1 of the view from above; its texels across, down
    zenith_y: vec4f,
    // the albedo picture's ground: x, z of its low corner, 1 / its width, 1 / its depth
    picture: vec4f,
    // metres a step, steps, the highest top, every how many sky directions a ray
    march: vec4f,
    // the sun map's texels across and down
    sun_map: vec4f,
}

@group(1) @binding(0) var<uniform> bounce: Bounce;
@group(1) @binding(1) var zenith_map: texture_depth_2d;
@group(1) @binding(2) var sun_map: texture_depth_2d;
@group(1) @binding(3) var albedo: texture_2d<f32>;
// per ground texel: the bounce as a lightmap holds it (rgb)
@group(1) @binding(4) var<storage, read_write> ground_bounce: array<vec4f>;
// per probe: the bounce's linear harmonics, its constant (rgb) then along x, y, z (rgb)
@group(1) @binding(5) var<storage, read_write> probe_bounce: array<vec4f>;

// The scene's top at world (x, z).
fn top_at(xz: vec2f) -> f32 {
    let clip = bounce.zenith * vec4f(xz.x, 0.0, xz.y, 1.0);
    let uv = vec2f(clip.x * 0.5 + 0.5, 0.5 - clip.y * 0.5);
    let size = vec2i(bounce.zenith_y.zw);
    let at = clamp(vec2i(uv * bounce.zenith_y.zw), vec2i(0), size - 1);
    let depth = textureLoad(zenith_map, at, 0);
    return mix(bounce.zenith_y.x, bounce.zenith_y.y, depth);
}

// The sun's share at `p` (four comparisons in its map, bilinear).
fn sunlit(p: vec3f) -> f32 {
    let clip = bounce.sun_view * vec4f(p, 1.0);
    let uv = vec2f(clip.x * 0.5 + 0.5, 0.5 - clip.y * 0.5);
    let t = uv * bounce.sun_map.xy - 0.5;
    let i = vec2i(floor(t));
    let f = t - floor(t);
    let last = vec2i(bounce.sun_map.xy) - 1;
    var lit = vec4f(0.0);
    for (var c = 0; c < 4; c++) {
        let at = clamp(i + vec2i(c & 1, c >> 1), vec2i(0), last);
        lit[c] = select(0.0, 1.0, clip.z <= textureLoad(sun_map, at, 0));
    }
    return mix(mix(lit.x, lit.y, f.x), mix(lit.z, lit.w, f.x), f.y);
}

fn albedo_at(xz: vec2f) -> vec3f {
    if (bounce.sun.w >= 0.0) {
        return vec3f(bounce.sun.w);
    }
    let size = vec2i(textureDimensions(albedo));
    let uv = (xz - bounce.picture.xy) * bounce.picture.zw;
    let at = clamp(vec2i(uv * vec2f(size)), vec2i(0), size - 1);
    return textureLoad(albedo, at, 0).rgb;
}

// The light coming back along `d` from `p`: what the ray first enters sends back (rgb), and
// 1 when it entered something (0: it reached the sky).
fn bounce_along(p: vec3f, d: vec3f) -> vec4f {
    let step = bounce.march.x;
    var prev = p;
    var prev_top = top_at(p.xz);
    // a point under the top (under a rock, inside one) sees nothing until its ray is out
    var out = p.y >= prev_top - 0.25;
    for (var s = 1u; s <= u32(bounce.march.y); s++) {
        let q = p + d * (f32(s) * step);
        if (q.y > bounce.march.z) {
            return vec4f(0.0);
        }
        let top = top_at(q.xz);
        if (!out) {
            out = q.y >= top;
        } else if (q.y < top) {
            // entered through a wall (the top rose past the ray in one step) or through the top
            var n: vec3f;
            var at = q;
            if (prev.y >= prev_top && top - prev_top > step) {
                n = normalize(vec3f(-d.x, 0.0, -d.z) + vec3f(1e-5, 0.0, 0.0));
                at = vec3f(q.x, max(q.y, prev_top), q.z);
            } else {
                let e = 0.5;
                n = normalize(vec3f(
                    top_at(q.xz - vec2f(e, 0.0)) - top_at(q.xz + vec2f(e, 0.0)),
                    2.0 * e,
                    top_at(q.xz - vec2f(0.0, e)) - top_at(q.xz + vec2f(0.0, e)),
                ));
                at = vec3f(q.x, top, q.z);
            }
            let facing = max(dot(n, bounce.to_sun.xyz), 0.0);
            if (facing <= 0.0) {
                return vec4f(0.0, 0.0, 0.0, 1.0);
            }
            let lit = sunlit(at + n * 0.3);
            let light = albedo_at(at.xz) * bounce.sun.rgb * (facing * lit / 3.14159265);
            return vec4f(light, 1.0);
        }
        prev = q;
        prev_top = top;
    }
    return vec4f(0.0);
}

@compute @workgroup_size(64)
fn ground_bounce_main(@builtin(global_invocation_id) id: vec3u) {
    let i = id.x;
    if (i >= batch.counts.z) {
        return;
    }
    let position = ground[2u * i];
    let normal = ground[2u * i + 1u].xyz;
    let p = position.xyz + normal * batch.offsets.x;
    let every = u32(bounce.march.w);
    let rays = arrayLength(&directions) / every;
    var sum = vec3f(0.0);
    for (var j = 0u; j < rays; j++) {
        let towards = directions[j * every + every / 2u].towards;
        let facing = dot(normal, towards.xyz);
        if (facing <= 0.0) {
            continue;
        }
        // as the sky's count: cosine-weighted about the vertical, counted about the normal
        sum += bounce_along(p, towards.xyz).rgb * (facing * towards.w);
    }
    ground_bounce[i] = vec4f(sum / f32(rays), 0.0);
}

@compute @workgroup_size(64)
fn probe_bounce_main(@builtin(global_invocation_id) id: vec3u) {
    let i = id.x;
    if (i >= batch.counts.w) {
        return;
    }
    let n = batch.probe_size.xyz;
    let x = i % n.x;
    let z = (i / n.x) % n.z;
    let y = i / (n.x * n.z);
    let p = batch.probe_origin.xyz + (vec3f(f32(x), f32(y), f32(z)) + 0.5) * batch.probe_origin.w;
    let every = u32(bounce.march.w);
    let rays = arrayLength(&directions) / every;
    // each hemisphere cosine-weighted about its pole: a ray stands for pi / (rays cos) of the
    // sphere; the constant term is the mean over the sphere (1 / 4 pi), the linear terms
    // 3 / 4 pi of the first moments times the 2 / 3 of the cosine lobe (1 / 2 pi)
    var constant = vec3f(0.0);
    var along_x = vec3f(0.0);
    var along_y = vec3f(0.0);
    var along_z = vec3f(0.0);
    for (var j = 0u; j < rays; j++) {
        let towards = directions[j * every + every / 2u].towards;
        let share = 3.14159265 / f32(rays) * min(towards.w, 8.0);
        for (var side = 0u; side < 2u; side++) {
            let d = select(towards.xyz, vec3f(towards.x, -towards.y, towards.z), side == 1u);
            let light = bounce_along(p, d).rgb * share;
            constant += light / 12.5663706;
            along_x += light * (d.x / 6.28318531);
            along_y += light * (d.y / 6.28318531);
            along_z += light * (d.z / 6.28318531);
        }
    }
    probe_bounce[4u * i] = vec4f(constant, 0.0);
    probe_bounce[4u * i + 1u] = vec4f(along_x, 0.0);
    probe_bounce[4u * i + 2u] = vec4f(along_y, 0.0);
    probe_bounce[4u * i + 3u] = vec4f(along_z, 0.0);
}
