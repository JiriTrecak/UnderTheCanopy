// Effect graph particles (D113, crates/fx): the part records the graph kernels write each
// step, drawn as billboards (lib/parts.wgsl) in the effects pass over the resolved scene:
// soft where they meet the scene, premultiplied with their additivity (1 adds light, 0
// covers), under the fog of war, the world fog and the frame shade. Needs Frame and Parts.

struct EffectView {
    right: vec4f,
    up: vec4f,
}

@group(1) @binding(0) var effect_texture: texture_2d<f32>;
@group(1) @binding(1) var effect_sampler: sampler;
@group(2) @binding(0) var<storage, read> parts: array<vec4f>;
@group(2) @binding(1) var<uniform> draw: GraphDraw;
@group(2) @binding(2) var<uniform> view: EffectView;
@group(3) @binding(0) var scene_depth: texture_2d<f32>;
@group(3) @binding(1) var scene_copy: texture_2d<f32>;

struct VsOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) uv: vec2f,
    @location(2) color: vec4f,
    @location(3) uv2: vec2f,
    // Additivity, erosion threshold, heat, cross-fade.
    @location(4) shade: vec4f,
}

@vertex
fn vs_graph(@builtin(vertex_index) vertex: u32, @builtin(instance_index) instance: u32) -> VsOut {
    var out: VsOut;
    let camera = PartCamera(frame.view_proj, frame.eye.xyz, view.right.xyz, view.up.xyz);
    let p = part_corner(vertex, instance, camera);
    if (!p.shown) {
        out.clip = vec4f(2.0, 2.0, 2.0, 1.0);
        return out;
    }
    out.clip = p.clip;
    out.world = p.world;
    out.uv = p.uv;
    out.uv2 = p.uv2;
    out.color = p.color;
    out.shade = vec4f(p.shade, p.blend);
    return out;
}

// How much of a fragment at `world` shows in front of the scene: 0 behind a surface,
// rising to 1 over `soft` metres in front of it (0: a hard cut, with a hair of slack for
// marks lying on surfaces).
fn depth_fade(clip: vec4f, world: vec3f, soft: f32) -> f32 {
    let stored = textureLoad(scene_depth, vec2i(clip.xy), 0).rg;
    let gap = stored.r + stored.g - view_depth(world);
    if (soft <= 0.0) {
        return select(0.0, 1.0, gap >= -0.02);
    }
    return clamp(gap / soft, 0.0, 1.0);
}

@fragment
fn fs_graph(in: VsOut) -> @location(0) vec4f {
    let texel = part_texel(in.uv, in.uv2, in.shade.w);
    if (draw.look.z > 0.5) {
        // Distortion: the scene behind, pushed by the texture's red and green (0.5 none)
        // as far as the colour's alpha says.
        let push = (texel.rg * 2.0 - 1.0) * in.color.a;
        let size = vec2f(textureDimensions(scene_copy));
        let at = clamp(in.clip.xy + push * size.y * 0.03, vec2f(0.0), size - 1.0);
        let fade = depth_fade(in.clip, in.world, draw.look.y);
        if (fade <= 0.0) {
            discard;
        }
        return vec4f(textureLoad(scene_copy, vec2i(at), 0).rgb * fade, fade);
    }
    // Additive parts add their colour times the texture's colour, weighted by its alpha
    // (as PopcornFX's Additive: a coloured flipbook's background is bled colour at alpha
    // 0); covering parts use the alpha as coverage.
    let s = part_shade(in.color, texel, in.shade.xyz);
    let alpha = s.alpha * depth_fade(in.clip, in.world, draw.look.y);
    if (alpha <= 0.0) {
        discard;
    }
    let additive = clamp(s.additive, 0.0, 1.0);
    // Sunk into a void's abyss, covering light takes its colour and added light goes out.
    let abyss = frame.abyss.rgb * (1.0 - additive);
    let lit = mix(s.color * frame_shade(in.world), abyss, abyss_depth(in.world));
    let coverage = min(alpha, 1.0) * (1.0 - additive);
    // The world fog dims the effect's light and lays its own colour over what it covers.
    let fog = world_fog(in.world);
    return vec4f(lit * alpha * fog.a + fog.rgb * coverage, coverage);
}
