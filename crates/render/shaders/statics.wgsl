// Static models (scenery, stamps, standing resources): instanced per model section,
// drawn from the GPU-culled visible lists, shaded by the shared material (lib/material).

struct ModelInfo {
    // xyz quantisation origin; w: top of the model (sway height)
    position_min: vec4f,
    // xyz quantisation extent; w: 1 when the trunk sways
    position_extent: vec4f,
    // uv origin xy, uv extent zw
    uv: vec4f,
    // leaf flutter amplitude, speed, canopy height (0: no cutaway), crown plant height
    wind: vec4f,
    // The idle clip's skin offset in `idle_skin` (main stream, depth stream), its first
    // matrix in `idle_frames`, joints per frame
    anim: vec4u,
    // clip seconds, baked frames, 1 when the model loops its idle clip (D118)
    clip: vec4f,
}

struct Instance {
    r0: vec4f,
    r1: vec4f,
    r2: vec4f,
    // rgb: owner colour; a: 1 when owned
    color: vec4f,
    // rgb: the placement's albedo tint (white without one)
    tint: vec4f,
    // x: where its own vertex colours start in `paints`, y: 1 with them (statics.rs: painted
    // placements of one geometry)
    paint: vec4f,
}

@group(2) @binding(0) var<storage, read> instances: array<Instance>;
@group(2) @binding(1) var<storage, read> visible: array<u32>;
@group(2) @binding(2) var<uniform> model: ModelInfo;
// Idle clips of animated scenery (D118): each vertex's joints (a byte each) and weights
// (unorm8 ×4), then the clips' model-space matrices, three rows each, at 30 Hz.
@group(2) @binding(3) var<storage, read> idle_skin: array<vec2u>;
@group(2) @binding(4) var<storage, read> idle_frames: array<vec4f>;
// Painted placements' own vertex colours (RGBA8 a vertex), from `Instance.paint.x`.
@group(2) @binding(9) var<storage, read> paints: array<u32>;
// The ground's own material as a picture from above (ground_picture.rs, where
// `frame.ground_picture` says): its base colour (sRGB-encoded) and specular, then its
// normal's two level components and roughness. Rock painted into the ground reads it
// (Unreal's runtime virtual texture).
@group(2) @binding(8) var ground_picture_map: texture_2d_array<f32>;

struct VertexIn {
    @location(0) position: vec4f,
    @location(1) normal: vec2f,
    @location(2) uv: vec2f,
    @location(3) color: vec4f,
    @location(4) leaf: vec4f,
    // xyz the tangent, w the bitangent's side (0 without tangents)
    @location(6) tangent: vec4f,
}

struct VsOut {
    // invariant: the occlusion prepass and the forward pass place it exactly alike
    @builtin(position) @invariant clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) color: vec4f,
    @location(4) @interpolate(flat) instance: u32,
    @location(6) tangent: vec4f,
}

// `VsOut` for the lit pass after a depth prepass: it must place every vertex exactly as
// the prepass (it tests depth for equality), so the position is invariant.
struct VsOutInvariant {
    @builtin(position) @invariant clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) color: vec4f,
    @location(4) @interpolate(flat) instance: u32,
    @location(6) tangent: vec4f,
}

struct Placed {
    world: vec3f,
    local: vec3f,
    // Turns model-space normals with the idle clip (identity without one).
    pose_normals: mat3x3f,
}

// Salt of the idle clip's phase (`placement_phase`).
const IDLE_SALT: u32 = 0x1d1eu;
// Salt of the emissive pulse's phase.
const PULSE_SALT: u32 = 0x9157u;

// The idle clip's blended joint matrix of a vertex now: every placement plays it from its
// own point (`placement_phase`), between two baked frames.
fn idle_pose(vertex: u32, skin_offset: u32, anchor: vec3f) -> Affine {
    let skin = idle_skin[skin_offset + vertex];
    let joints = vec4u(skin.x & 255u, (skin.x >> 8u) & 255u, (skin.x >> 16u) & 255u, skin.x >> 24u);
    let weights = unpack4x8unorm(skin.y);
    let duration = max(model.clip.x, 1e-3);
    let t = time_seconds() + placement_phase(anchor, IDLE_SALT) * duration;
    let at = (t - floor(t / duration) * duration) * 30.0;
    let last = max(u32(model.clip.y), 1u) - 1u;
    let a = min(u32(at), last);
    let b = min(a + 1u, last);
    let blend = clamp(at - f32(a), 0.0, 1.0);
    let fa = model.anim.z + a * model.anim.w;
    let fb = model.anim.z + b * model.anim.w;
    var r0 = vec4f(0.0);
    var r1 = vec4f(0.0);
    var r2 = vec4f(0.0);
    for (var i = 0u; i < 4u; i++) {
        let w = weights[i];
        if (w > 0.0) {
            let ia = (fa + joints[i]) * 3u;
            let ib = (fb + joints[i]) * 3u;
            r0 += mix(idle_frames[ia], idle_frames[ib], blend) * w;
            r1 += mix(idle_frames[ia + 1u], idle_frames[ib + 1u], blend) * w;
            r2 += mix(idle_frames[ia + 2u], idle_frames[ib + 2u], blend) * w;
        }
    }
    return Affine(r0, r1, r2);
}

// Model space → world, with the idle clip, leaf flutter and trunk sway. `vertex`: the
// vertex's index in its stream, `skin_offset` that stream's skin in `idle_skin`.
fn place(m: Affine, q: vec3f, leaf: vec4f, foliage: bool, vertex: u32, skin_offset: u32) -> Placed {
    let t = time_seconds();
    let anchor = affine_translation(m);
    var local = dequantize(q, model.position_min.xyz, model.position_extent.xyz);
    var pose_normals = mat3x3f(vec3f(1.0, 0.0, 0.0), vec3f(0.0, 1.0, 0.0), vec3f(0.0, 0.0, 1.0));
    if (model.clip.z > 0.5) {
        let pose = idle_pose(vertex, skin_offset, anchor);
        local = affine_point(pose, local);
        pose_normals = normal_matrix(pose);
    }
    if (foliage) {
        local = leaf_flutter(local, leaf, anchor, model.wind.x, t);
    }
    var world = affine_point(m, local);
    if (model.position_extent.w > 0.5) {
        let scale_y = length(vec3f(m.r0.y, m.r1.y, m.r2.y));
        world = trunk_sway(world, anchor, local.y, max(model.position_min.w, 0.1), scale_y, t);
    }
    var out: Placed;
    out.world = world;
    out.local = local;
    out.pose_normals = pose_normals;
    return out;
}

// Inverse-transpose of the instance's linear part (correct under non-uniform scale).
fn normal_matrix(m: Affine) -> mat3x3f {
    let a = vec3f(m.r0.x, m.r1.x, m.r2.x);
    let b = vec3f(m.r0.y, m.r1.y, m.r2.y);
    let c = vec3f(m.r0.z, m.r1.z, m.r2.z);
    return mat3x3f(cross(b, c), cross(c, a), cross(a, b));
}

@vertex
fn vs_main(in: VertexIn, @builtin(instance_index) slot: u32, @builtin(vertex_index) vertex_id: u32) -> VsOut {
    return vertex(in, slot, vertex_id);
}

@vertex
fn vs_lit(in: VertexIn, @builtin(instance_index) slot: u32, @builtin(vertex_index) vertex_id: u32) -> VsOutInvariant {
    let v = vertex(in, slot, vertex_id);
    return VsOutInvariant(v.clip, v.world, v.normal, v.uv, v.color, v.instance, v.tangent);
}

fn vertex(in: VertexIn, slot: u32, vertex_id: u32) -> VsOut {
    let id = visible[slot];
    let inst = instances[id];
    let m = Affine(inst.r0, inst.r1, inst.r2);
    let foliage = has(FOLIAGE);
    let placed = place(m, in.position.xyz, in.leaf, foliage, vertex_id, model.anim.x);
    var normal = normalize(normal_matrix(m) * (placed.pose_normals * oct_decode(in.normal)));
    if (foliage && material.light.y > 0.0 && in.leaf.a > 0.0) {
        let rotation = mat3x3f(
            normalize(vec3f(m.r0.x, m.r1.x, m.r2.x)),
            normalize(vec3f(m.r0.y, m.r1.y, m.r2.y)),
            normalize(vec3f(m.r0.z, m.r1.z, m.r2.z)),
        );
        var radial = vec3f(placed.local.x, 0.0, placed.local.z);
        radial = select(vec3f(1.0, 0.0, 0.0), normalize(radial), length(radial) > 1e-4);
        let up = normalize(rotation * radial + vec3f(0.0, 1.0, 0.0));
        let crown = normalize(mix(vec3f(0.0, 1.0, 0.0), up, clamp((model.wind.w - 0.8) / 2.6, 0.0, 1.0)));
        normal = normalize(mix(normal, crown, material.light.y));
    }
    var out: VsOut;
    out.world = placed.world;
    out.clip = frame.view_proj * vec4f(placed.world, 1.0);
    out.normal = normal;
    out.uv = model.uv.xy + in.uv * model.uv.zw + material_uv_offset();
    out.color = in.color;
    if (inst.paint.y > 0.5) {
        out.color = unpack4x8unorm(paints[u32(inst.paint.x) + vertex_id]);
    }
    out.instance = id;
    // the tangent turns with the placement as a direction does
    let posed = placed.pose_normals * in.tangent.xyz;
    let turned = vec3f(dot(m.r0.xyz, posed), dot(m.r1.xyz, posed), dot(m.r2.xyz, posed));
    out.tangent = vec4f(turned * inverseSqrt(max(dot(turned, turned), 1e-12)), in.tangent.w);
    return out;
}

// What a rock fragment reads of the ground it stands in (`MaterialFragment.ground` and the
// two beside it): the picture's values under it and how far its paint gives way to them.
fn ground_under(f: MaterialFragment, paint: f32) -> MaterialFragment {
    var out = f;
    let at = ground_picture_at(f.world.xz);
    if (rock_shaded() && at.z >= 0.0) {
        let encoded = textureSampleLevel(ground_picture_map, repeat_sampler, at.xy, i32(at.z), 0.0);
        let colour = vec4f(srgb_decode(encoded.rgb), encoded.a);
        let packed = textureSampleLevel(ground_picture_map, repeat_sampler, at.xy, i32(at.z) + 1, 0.0);
        let level = packed.xy * 2.0 - 1.0;
        out.ground_colour = colour;
        out.ground_normal = vec4f(level.x, sqrt(max(1.0 - dot(level, level), 0.0)), level.y, packed.z);
        // the picture's alpha is 0 where no ground was drawn
        out.ground = (1.0 - paint) * packed.a;
    }
    return out;
}

// The shaded fragment of a section (cutaway and alpha test aside).
fn lit(in: VsOut, front: bool) -> vec4f {
    var f: MaterialFragment;
    f.frag = in.clip;
    f.world = in.world;
    f.normal = in.normal;
    f.uv = in.uv;
    f.color = in.color;
    f.owner = instances[in.instance].color;
    f.front = front;
    f.tint = instances[in.instance].tint.rgb;
    f.phase = placement_phase(affine_translation(Affine(instances[in.instance].r0, instances[in.instance].r1, instances[in.instance].r2)), PULSE_SALT);
    // Scenery never works: active emission stays dark (D65).
    f.activity = 0.0;
    if (has(FOLIAGE)) {
        f.tint *= foliage_variation(instances[in.instance]);
    }
    f.tangent = in.tangent;
    return shade_material(ground_under(f, in.color.r));
}

fn cut(instance: u32, clip: vec4f, world: vec3f) -> bool {
    return cut_away(instance, clip.xy, world) || above_rts(instance, world);
}

// Sections the cutaway may open, alpha-tested and blended sections.
@fragment
fn fs_main(in: VsOut, @builtin(front_facing) front: bool) -> SceneOut {
    if (cut(in.instance, in.clip, in.world)) {
        discard;
    }
    let shaded = lit(in, front);
    if (has(ALPHA_MASK) && shaded.a <= 0.5) {
        discard;
    }
    return material_out(shaded, in.world);
}

// Water drops (D227): the scene and its depth as the opaque pass left them (the copies
// the water reads), drawn after the water.
@group(3) @binding(0) var drop_scene: texture_2d<f32>;
@group(3) @binding(1) var drop_depth: texture_2d<f32>;
@group(3) @binding(2) var drop_sampler: sampler;

// How far a drop shifts what shows through it, in its own radii: a ball of water flips and
// magnifies the world behind it like a lens.
const DROP_LENS: f32 = 1.4;
// Water's reflectance head on (index 1.33).
const DROP_F0: f32 = 0.02;

fn drop_depth_at(uv: vec2f) -> f32 {
    let d = textureSampleLevel(drop_depth, drop_sampler, uv, 0.0);
    return d.r + d.g;
}

// A drop of water: the scene behind it seen through it, bent the other way (a drop is a
// lens) and tinted by its colour; the sky reflected at its rim by Fresnel; the sun's
// sharp highlight; its own glow (the material's emission) strongest at the rim.
@fragment
fn fs_drop(in: VsOut) -> SceneOut {
    let n = normalize(in.normal);
    let view = normalize(frame.eye.xyz - in.world);
    let nv = clamp(dot(n, view), 0.0, 1.0);
    let inst = instances[in.instance];
    // its radius: half the model's width, as placed
    let radius = 0.5 * model.position_extent.x * length(inst.r0.xyz);
    let lo = 0.5 * frame.viewport.zw;
    let hi = vec2f(1.0) - lo;
    let uv = clamp(in.clip.xy * frame.viewport.zw, lo, hi);
    // the normal across the view, carried to the screen at the drop's distance
    let across = n - view * dot(n, view);
    let here = frame.view_proj * vec4f(in.world, 1.0);
    let there = frame.view_proj * vec4f(in.world - across * radius * DROP_LENS, 1.0);
    let shift = (there.xy / there.w - here.xy / here.w) * vec2f(0.5, -0.5);
    let depth = view_depth(in.world);
    var ruv = clamp(uv + shift, lo, hi);
    // what the lens would show stands in front of the drop: what lies straight behind it
    if (drop_depth_at(ruv) < depth) {
        ruv = uv;
    }
    let tint = material.base_color.rgb;
    let seen = textureSampleLevel(drop_scene, drop_sampler, ruv, 0.0).rgb * tint;
    let fresnel = DROP_F0 + (1.0 - DROP_F0) * pow(1.0 - nv, 5.0);
    let r = reflect(-view, n);
    let sky = environment_irradiance(r);
    let h = normalize(view + frame.sun_direction.xyz);
    let sun = frame.sun.rgb * pow(max(dot(n, h), 0.0), 2500.0) * 4.0
        * sun_visibility(in.world, n, in.clip.xy);
    // its glow lives in the rim, where a real drop catches the light round it
    let rim = pow(1.0 - nv, 3.0);
    let glow = material.emissive.rgb * rim;
    // What shows through is fogged already (the copy is the finished opaque scene): only
    // the drop's own light takes the fog, added as an additive surface's is.
    let own = sky * fresnel + sun + glow;
    let fogged_own = max(fogged(in.world, own) - fogged(in.world, vec3f(0.0)), vec3f(0.0));
    var out: SceneOut;
    // toward the edge a drop turns light back inside it (total internal reflection), so
    // its outline reads dark round a clear middle
    let clear = mix(0.45, 1.0, smoothstep(0.05, 0.6, nv));
    out.color = vec4f(seen * (1.0 - fresnel) * clear + fogged_own, 1.0);
    out.depth = encode_depth(depth);
    return out;
}

// The occlusion prepass (occlusion.rs): what `fs_main` will shade, its shading normal and
// depth: a masked texel counts as `fs_main` counts it.
@fragment
fn fs_occlusion(in: VsOut, @builtin(front_facing) front: bool) -> OcclusionOut {
    if (cut(in.instance, in.clip, in.world)) {
        discard;
    }
    if (has(ALPHA_MASK) && mask_coverage(albedo_of(in.uv, in.color, instances[in.instance].color).a, in.clip.xy) < 0.5) {
        discard;
    }
    var f: MaterialFragment;
    f.frag = in.clip;
    f.world = in.world;
    f.normal = in.normal;
    f.uv = in.uv;
    f.color = in.color;
    f.front = front;
    f.tangent = in.tangent;
    return occlusion_out(material_normal(ground_under(f, in.color.r)), in.world);
}

// Opaque sections nothing can cut: no discard, so the GPU shades only the visible
// surface, never hidden back faces or models behind models.
@fragment
fn fs_opaque(in: VsOut, @builtin(front_facing) front: bool) -> SceneOut {
    return scene_out(lit(in, front), in.world);
}

// Opaque sections of canopy models the cutaway or the RTS ceiling may cut this frame draw
// twice: a depth prepass (`fs_prepass_cut`, which carries the discards) settles which
// samples they cover, then this pass shades exactly those samples (depth equal, no
// writes) without a discard.
@fragment
fn fs_lit(in: VsOutInvariant, @builtin(front_facing) front: bool) -> SceneOut {
    let v = VsOut(in.clip, in.world, in.normal, in.uv, in.color, in.instance, in.tangent);
    return scene_out(lit(v, front), in.world);
}

// The prepass places vertices exactly as `vs_lit` (the same computation, invariant) and
// passes on only what the cutaway reads.
struct PrepassOut {
    @builtin(position) @invariant clip: vec4f,
    @location(0) world: vec3f,
    @location(1) @interpolate(flat) instance: u32,
}

@vertex
fn vs_prepass(in: VertexIn, @builtin(instance_index) slot: u32, @builtin(vertex_index) vertex_id: u32) -> PrepassOut {
    let id = visible[slot];
    let inst = instances[id];
    let m = Affine(inst.r0, inst.r1, inst.r2);
    let placed = place(m, in.position.xyz, in.leaf, has(FOLIAGE), vertex_id, model.anim.x);
    var out: PrepassOut;
    out.world = placed.world;
    out.clip = frame.view_proj * vec4f(placed.world, 1.0);
    out.instance = id;
    return out;
}

@fragment
fn fs_prepass_cut(in: PrepassOut) {
    if (cut(in.instance, in.clip, in.world)) {
        discard;
    }
}

// Foliage variation: every instance of a foliage model gets its own value and warmth from
// a hash of where it stands, so a field of one leaf or fern model never reads as a
// repeated pattern. Value ±18 %, a shift between cooler-green-brown and warmer-red.
fn foliage_variation(inst: Instance) -> vec3f {
    let at = vec2f(inst.r0.w, inst.r2.w);
    let h1 = fract(sin(dot(at, vec2f(12.9898, 78.233))) * 43758.5453);
    let h2 = fract(sin(dot(at, vec2f(39.3468, 11.135))) * 24634.6345);
    let value = 0.82 + 0.36 * h1;
    let warm = h2 * 2.0 - 1.0;
    return value * vec3f(1.0 + 0.08 * warm, 1.0, 1.0 - 0.14 * warm);
}

// The scenery cutaway (cutaway.rs, old `sceneryCutaway`): a canopy model at least 7.5 m
// tall stipples away in front of the viewer's units, never behind them or under their
// feet; the mask is filtered by hand (its texels are unfilterable floats).
fn cut_away(id: u32, frag: vec2f, world: vec3f) -> bool {
    if (model.wind.z <= 0.0 || frame.cutaway.x < 0.5) {
        return false;
    }
    let inst = instances[id];
    let scale_y = length(vec3f(inst.r0.y, inst.r1.y, inst.r2.y));
    if (model.wind.z * scale_y < 7.5) {
        return false;
    }
    let size = vec2f(textureDimensions(cutaway_mask));
    let pixel = frag * frame.viewport.zw * size - 0.5;
    let base = floor(pixel);
    let f = pixel - base;
    let depth = view_depth(world);
    var amount = 0.0;
    for (var y = 0; y < 2; y++) {
        for (var x = 0; x < 2; x++) {
            let offset = vec2f(f32(x), f32(y));
            let w = mix(1.0 - f, f, offset);
            let texel = clamp(vec2i(base + offset), vec2i(0), vec2i(size) - 1);
            let cut = textureLoad(cutaway_mask, texel, 0).rg;
            amount += w.x * w.y * cut.g * smoothstep(0.4, 1.2, cut.r - depth);
        }
    }
    return dither_discard(amount, frag);
}

// Giants above the RTS view: a canopy model's parts more than `RTS_CEILING` above its
// base are not drawn, so a tree can rise into the canopy without covering the map from
// above. statics.rs keeps its own `RTS_CEILING` in step.
// Shadows keep the whole tree, so its crown still shades the ground.
const RTS_CEILING: f32 = 75.0;

fn above_rts(id: u32, world: vec3f) -> bool {
    return model.wind.z > 0.0 && world.y - instances[id].r1.w >= RTS_CEILING;
}

// --- Shadows -------------------------------------------------------------------------

struct DepthOut {
    @builtin(position) clip: vec4f,
    // Height above the instance's base (the giants' shadow ceiling).
    @location(0) height: f32,
}

@vertex
fn vs_depth(@location(0) position: vec4f, @builtin(instance_index) slot: u32, @builtin(vertex_index) vertex_id: u32) -> DepthOut {
    let inst = instances[visible[slot]];
    let m = Affine(inst.r0, inst.r1, inst.r2);
    let placed = place(m, position.xyz, vec4f(0.0), false, vertex_id, model.anim.y);
    var out: DepthOut;
    out.clip = frame.view_proj * vec4f(placed.world, 1.0);
    out.height = placed.world.y - inst.r1.w;
    return out;
}

// A giant's parts above the atmosphere's shadow ceiling cast no shadow (D64): the playable
// ground's light is the map's, never a crown's or a cap's; the bole or stalk below keeps its
// long shadow.
fn above_shadow_ceiling(height: f32) -> bool {
    return model.wind.z > 0.0 && height > frame.shadow.y;
}

@fragment
fn fs_depth(in: DepthOut) {
    if (above_shadow_ceiling(in.height)) {
        discard;
    }
}

struct MaskedOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) height: f32,
}

@vertex
fn vs_masked(in: VertexIn, @builtin(instance_index) slot: u32, @builtin(vertex_index) vertex_id: u32) -> MaskedOut {
    let inst = instances[visible[slot]];
    let m = Affine(inst.r0, inst.r1, inst.r2);
    let placed = place(m, in.position.xyz, in.leaf, has(FOLIAGE), vertex_id, model.anim.x);
    var out: MaskedOut;
    out.clip = frame.view_proj * vec4f(placed.world, 1.0);
    out.uv = model.uv.xy + in.uv * model.uv.zw + material_uv_offset();
    out.height = placed.world.y - inst.r1.w;
    return out;
}

@fragment
fn fs_masked(in: MaskedOut) {
    if (masked_out(in.uv) || above_shadow_ceiling(in.height)) {
        discard;
    }
}
