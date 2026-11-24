// The effect editor's node previews (D113, crates/render/src/graph_thumbs.rs): effect graph
// part records drawn as the game draws them (lib/parts.wgsl), into cells of a thumbnail
// atlas, each cell with its own camera, over a faint ground disc on the zinc stage. No
// scene: no fog, no depth, no light. Needs Parts.

struct ThumbView {
    view_proj: mat4x4f,
    eye: vec4f,
    right: vec4f,
    up: vec4f,
}

@group(0) @binding(0) var<uniform> view: ThumbView;
@group(1) @binding(0) var effect_texture: texture_2d<f32>;
@group(1) @binding(1) var effect_sampler: sampler;
@group(2) @binding(0) var<storage, read> parts: array<vec4f>;
@group(2) @binding(1) var<uniform> draw: GraphDraw;

// The ground disc under the effect.
const MODE_GROUND: u32 = 9u;
const GROUND_RADIUS: f32 = 6.0;

struct VsOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec4f,
    @location(2) uv2: vec2f,
    @location(3) shade: vec4f,
}

@vertex
fn vs_thumb(@builtin(vertex_index) vertex: u32, @builtin(instance_index) instance: u32) -> VsOut {
    var out: VsOut;
    if (draw.ints.w == MODE_GROUND) {
        let corner = CORNERS[vertex];
        let world = vec3f(corner.x * GROUND_RADIUS, 0.0, corner.y * GROUND_RADIUS);
        out.clip = view.view_proj * vec4f(world, 1.0);
        out.uv = corner;
        out.color = vec4f(0.0);
        return out;
    }
    let camera = PartCamera(view.view_proj, view.eye.xyz, view.right.xyz, view.up.xyz);
    let p = part_corner(vertex, instance, camera);
    if (!p.shown) {
        out.clip = vec4f(2.0, 2.0, 2.0, 1.0);
        return out;
    }
    out.clip = p.clip;
    out.uv = p.uv;
    out.uv2 = p.uv2;
    out.color = p.color;
    out.shade = vec4f(p.shade, p.blend);
    return out;
}

@fragment
fn fs_thumb(in: VsOut) -> @location(0) vec4f {
    if (draw.ints.w == MODE_GROUND) {
        let fade = 1.0 - smoothstep(0.2, 1.0, length(in.uv));
        return vec4f(vec3f(0.035, 0.035, 0.04) * fade, fade);
    }
    let s = part_shade(in.color, part_texel(in.uv, in.uv2, in.shade.w), in.shade.xyz);
    let alpha = max(s.alpha, 0.0);
    if (alpha <= 0.0) {
        discard;
    }
    return vec4f(s.color * alpha, min(alpha, 1.0) * (1.0 - clamp(s.additive, 0.0, 1.0)));
}
