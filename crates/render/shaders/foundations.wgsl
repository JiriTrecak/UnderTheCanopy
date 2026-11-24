// Building foundations (D44, terrain/foundations.rs): the pad and bank under each building,
// shaded as the ground they stand on. Part of the terrain's shader (terrain/gpu.rs
// `TERRAIN_WGSL`), after terrain.wgsl.

// --- Building foundations (D44, `terrain/foundations.rs`) -----------------------------

// The terrain surface as its triangles draw it (diagonal from (x + 1, z) to (x, z + 1)).
fn ground_height(xz: vec2f) -> f32 {
    let span = terrain.grid.y;
    let g = clamp(xz - terrain.grid.x, vec2f(0.0), vec2f(span));
    let cell = min(floor(g), vec2f(span - 1.0));
    let f = g - cell;
    let i = vec2u(cell);
    let b = height_at(i.x + 1u, i.y);
    let c = height_at(i.x, i.y + 1u);
    if (f.x + f.y <= 1.0) {
        let a = height_at(i.x, i.y);
        return a + (b - a) * f.x + (c - a) * f.y;
    }
    let d = height_at(i.x + 1u, i.y + 1u);
    return d + (c - d) * (1.0 - f.x) + (b - d) * (1.0 - f.y);
}

struct FoundationRecord {
    // centre x, z; half width, depth
    rect: vec4f,
    // x: base height
    base: vec4f,
}

@group(2) @binding(1) var<storage, read> foundations: array<FoundationRecord>;

// The mound's shape: `FOUNDATION_*` (terrain/foundations.rs, shader.rs).
const HALF_PI: f32 = 1.5707964;

// How the bank's width varies along the rim (`foundations::ragged`).
fn ragged(edge: vec2f, center: vec2f) -> f32 {
    let s = edge.x + edge.y;
    let phase = center.x * 0.37 + center.y * 0.61;
    return 1.0 + 0.2 * sin(0.45 * s + phase) + 0.1 * sin(1.1 * s + 1.7 * phase);
}

// The radius of the rim's rounded corners.
fn corner_radius(f: FoundationRecord) -> f32 {
    return min(FOUNDATION_CORNER_SHARE * min(f.rect.z, f.rect.w), FOUNDATION_MAX_CORNER);
}

struct Spoke {
    edge: vec2f,
    out: vec2f,
}

// Spoke `k` around the rim (the footprint with rounded corners): a point on it and the
// outward direction. Each side has its straight samples, then the corner's arc.
fn spoke(f: FoundationRecord, k: u32) -> Spoke {
    let side = (k / FOUNDATION_SIDE_SPOKES) % 4u;
    let j = k % FOUNDATION_SIDE_SPOKES;
    var corners = array<vec2f, 4>(vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0));
    let r = corner_radius(f);
    let inner = f.rect.zw - vec2f(r);
    let ca = f.rect.xy + corners[side] * inner;
    let cb = f.rect.xy + corners[(side + 1u) % 4u] * inner;
    var turn = (f32(side) - 1.0) * HALF_PI;
    var s: Spoke;
    if (j <= FOUNDATION_SIDE_SEGMENTS) {
        s.out = vec2f(cos(turn), sin(turn));
        s.edge = mix(ca, cb, f32(j) / f32(FOUNDATION_SIDE_SEGMENTS)) + s.out * r;
    } else {
        turn += HALF_PI * f32(j - FOUNDATION_SIDE_SEGMENTS) / f32(FOUNDATION_CORNER_STEPS);
        s.out = vec2f(cos(turn), sin(turn));
        s.edge = cb + s.out * r;
    }
    return s;
}

// The bank's width at a rim point.
fn bank_width(f: FoundationRecord, edge: vec2f) -> f32 {
    let drop = max(f.base.x - FOUNDATION_LIFT - ground_height(edge), 0.0);
    return clamp(max(FOUNDATION_MIN_BANK, drop * FOUNDATION_BATTER) * ragged(edge, f.rect.xy), FOUNDATION_MIN_BANK, FOUNDATION_MAX_BANK);
}

// A point of the pad or bank along spoke `s`: `u` < 0 lies on the pad, 0 is the rim, 1
// the toe, where the bank meets the ground tangentially.
fn bank_point(f: FoundationRecord, s: Spoke, width: f32, u: f32) -> vec3f {
    let top = f.base.x - FOUNDATION_LIFT;
    let p = s.edge + s.out * width * u;
    if (u <= 0.0) {
        return vec3f(p.x, top, p.y);
    }
    let t = smoothstep(0.0, 1.0, min(u, 1.0));
    return vec3f(p.x, mix(top, ground_height(p) - FOUNDATION_TOE_SINK, t), p.y);
}

struct FoundationVertex {
    world: vec3f,
    normal: vec3f,
    // 0 on the pad and at the rim, 1 at the toe
    toe: f32,
}

fn foundation_vertex(vid: u32, inst: u32) -> FoundationVertex {
    let f = foundations[inst];
    var v: FoundationVertex;
    if (vid >= FOUNDATION_BANK_VERTICES) {
        // The pad: a fan from the centre to the rim.
        let i = vid - FOUNDATION_BANK_VERTICES;
        let k = (i / 3u + select(0u, 1u, i % 3u == 2u)) % FOUNDATION_SPOKES;
        var p = f.rect.xy;
        if (i % 3u != 0u) {
            p = spoke(f, k).edge;
        }
        v.world = vec3f(p.x, f.base.x - FOUNDATION_LIFT, p.y);
        v.normal = vec3f(0.0, 1.0, 0.0);
        v.toe = 0.0;
        return v;
    }
    let quad = vid / 6u;
    var corners = array<vec2u, 6>(
        vec2u(0u, 0u), vec2u(0u, 1u), vec2u(1u, 0u),
        vec2u(1u, 0u), vec2u(0u, 1u), vec2u(1u, 1u),
    );
    let o = corners[vid % 6u];
    let k = (quad / FOUNDATION_BANDS + o.x) % FOUNDATION_SPOKES;
    let u = f32(quad % FOUNDATION_BANDS + o.y) / f32(FOUNDATION_BANDS);
    let s = spoke(f, k);
    let w = bank_width(f, s.edge);
    v.world = bank_point(f, s, w, u);
    v.toe = u;
    // Smooth normals: central differences across the rings (onto the pad at the rim, so
    // the shoulder is lit as the pad) and the neighbouring spokes.
    let du = 0.5 / f32(FOUNDATION_BANDS);
    let down = bank_point(f, s, w, u + du) - bank_point(f, s, w, u - du);
    let sa = spoke(f, (k + 1u) % FOUNDATION_SPOKES);
    let sb = spoke(f, (k + FOUNDATION_SPOKES - 1u) % FOUNDATION_SPOKES);
    var along = bank_point(f, sa, bank_width(f, sa.edge), u) - bank_point(f, sb, bank_width(f, sb.edge), u);
    if (dot(along.xz, along.xz) < 1e-6) {
        along = vec3f(-s.out.y, 0.0, s.out.x);
    }
    var n = normalize(cross(along, down));
    if (n.y < 0.0) {
        n = -n;
    }
    v.normal = n;
    return v;
}

struct FoundationOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) toe: f32,
}

@vertex
fn vs_foundation(@builtin(vertex_index) vid: u32, @builtin(instance_index) inst: u32) -> FoundationOut {
    let v = foundation_vertex(vid, inst);
    var out: FoundationOut;
    out.world = v.world;
    out.normal = v.normal;
    out.toe = v.toe;
    out.clip = frame.view_proj * vec4f(v.world, 1.0);
    return out;
}

@vertex
fn vs_foundation_shadow(@builtin(vertex_index) vid: u32, @builtin(instance_index) inst: u32) -> @builtin(position) vec4f {
    return frame.view_proj * vec4f(foundation_vertex(vid, inst).world, 1.0);
}

// The pad and the mound are the ground itself: the terrain's composite at the same place
// (its layers, world-space mapping and cliff rule exactly as the terrain's there), lit
// with the mound's normal, which turns into the terrain's towards the toe so the two
// meet without a seam.
@fragment
fn fs_foundation(in: FoundationOut) -> SceneOut {
    let world = in.world;
    let ground_normal = terrain_normal(world.xz);
    let dx = dpdx(world);
    let dy = dpdy(world);
    let g = ground_at(world, world.xz, ground_normal, dx.xz, dy.xz, dx.y, dy.y);
    let bank = normalize(in.normal);
    var n = normalize(mix(bank, ground_normal, smoothstep(0.55, 1.0, in.toe)));
    n = normalize(vec3f(n.x, max(n.y, 0.05), n.z));
    let tangent = 2.0 * (g.nh.rgb - 0.50196) * vec3f(1.0, 1.0, 0.55);
    var surface: Surface;
    surface.position = world;
    surface.normal = normalize(ground_basis(n) * tangent);
    surface.albedo = g.ar.rgb;
    surface.roughness = g.ar.a;
    surface.metalness = g.om.y;
    surface.occlusion = g.om.x;
    surface.backside = 0.0;
    surface.specular = 1.0 - g.painted;
    surface.model = LIGHT_STANDARD;
    let view = normalize(frame.eye.xyz - world);
    let color = surface_light(surface, view, in.clip.xy);
    return scene_out(vec4f(color, 1.0), world);
}
