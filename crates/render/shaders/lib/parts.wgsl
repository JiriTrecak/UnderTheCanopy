// Effect graph part records (D113, crates/fx): how a renderer's records become quads and
// how their texels are shaded. The game's effects pass (graph_parts.wgsl) and the editor's
// node previews (graph_thumbs.wgsl) both draw through these, so a preview is what the game
// draws. A shader using this module declares `parts` (the part records), `draw` (a
// `GraphDraw`), `effect_texture` and `effect_sampler`.
//
// A part record is five vec4s: world position and size, colour, world axis and rotation
// (degrees), frame and visibility (ribbons: the chain's index and texture coordinate),
// then the shading: additivity (below 0: the renderer's blend), erosion threshold, heat
// and the next flipbook frame.

struct GraphDraw {
    // First part record, this renderer's index, renderers per particle, mode.
    ints: vec4u,
    // Flipbook columns and rows, textured (0/1), frames cross-fade (0/1).
    flip: vec4u,
    // Additivity (1 adds light), soft fade (m), distortion (0/1), white-hot core (0–1).
    look: vec4f,
    // Erosion softness, ramp keys (0: no ramp), height as a share of width, a column's top
    // as a share of its foot.
    shade: vec4f,
    // The ramp's keys: position, then linear rgb.
    ramp: array<vec4f, 8>,
}

const MODE_CAMERA: u32 = 0u;
const MODE_AXIS: u32 = 1u;
const MODE_SPHEROID: u32 = 2u;
const MODE_PLANE: u32 = 3u;
const MODE_RIBBON: u32 = 4u;
const MODE_COLUMN: u32 = 5u;
const PART_VEC4S: u32 = 5u;
// A column's sides (six vertices each); mirrors `COLUMN_SIDES` in graph_fx.rs.
const COLUMN_SIDES: u32 = 24u;

var<private> CORNERS: array<vec2f, 6> = array<vec2f, 6>(
    vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0),
    vec2f(-1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0),
);

fn rotate2(v: vec2f, angle: f32) -> vec2f {
    let c = cos(angle);
    let s = sin(angle);
    return vec2f(v.x * c - v.y * s, v.x * s + v.y * c);
}

// The camera a part is drawn for.
struct PartCamera {
    view_proj: mat4x4f,
    eye: vec3f,
    right: vec3f,
    up: vec3f,
}

// A corner of a part's quad.
struct PartCorner {
    clip: vec4f,
    world: vec3f,
    // This frame's and the next frame's texture coordinates, and how far towards the next.
    uv: vec2f,
    uv2: vec2f,
    blend: f32,
    color: vec4f,
    // Additivity, erosion threshold, heat.
    shade: vec3f,
    shown: bool,
}

fn part_index(instance: u32) -> u32 {
    return draw.ints.x + (instance * draw.ints.z + draw.ints.y) * PART_VEC4S;
}

fn frame_uv(uv: vec2f, frame: f32) -> vec2f {
    let columns = max(draw.flip.x, 1u);
    let rows = max(draw.flip.y, 1u);
    if (columns * rows <= 1u) {
        return uv;
    }
    let index = u32(max(frame, 0.0)) % (columns * rows);
    let cell = vec2f(f32(index % columns), f32(index / columns));
    return (uv + cell) / vec2f(f32(columns), f32(rows));
}

fn part_corner(vertex: u32, instance: u32, camera: PartCamera) -> PartCorner {
    var out: PartCorner;
    let r = part_index(instance);
    let a = parts[r];
    let colour = parts[r + 1u];
    let b = parts[r + 2u];
    let c = parts[r + 3u];
    let s = parts[r + 4u];
    out.shown = c.y >= 0.5;
    if (!out.shown) {
        return out;
    }
    out.shade = s.xyz;
    let corner = CORNERS[vertex % 6u];
    if (draw.ints.w == MODE_RIBBON) {
        // A strip segment from this point to the next of its chain.
        let rn = draw.ints.x + (bitcast<u32>(b.x) * draw.ints.z + draw.ints.y) * PART_VEC4S;
        let a2 = parts[rn];
        let colour2 = parts[rn + 1u];
        let b2 = parts[rn + 2u];
        let c2 = parts[rn + 3u];
        if (c2.y < 0.5 || bitcast<u32>(c2.z) != bitcast<u32>(c.z) + 1u) {
            out.shown = false;
            return out;
        }
        let t = corner.y * 0.5 + 0.5;
        let along = a2.xyz - a.xyz;
        let length_ = length(along);
        let dir = select(camera.up, along / max(length_, 1e-6), length_ > 1e-6);
        let point = mix(a.xyz, a2.xyz, t);
        let to_eye = normalize(camera.eye - point);
        var across = cross(dir, to_eye);
        let across_length = length(across);
        across = select(camera.right, across / max(across_length, 1e-6), across_length > 1e-5);
        out.world = point + across * corner.x * mix(a.w, a2.w, t) * 0.5;
        out.clip = camera.view_proj * vec4f(out.world, 1.0);
        out.uv = vec2f(mix(b.w, b2.w, t), 0.5 - corner.x * 0.5);
        out.uv2 = out.uv;
        out.color = mix(colour, colour2, t);
        return out;
    }
    let center = a.xyz;
    let half = a.w * 0.5;
    let axis = b.xyz;
    if (draw.ints.w == MODE_COLUMN) {
        // One side of an open column around the axis, as tall as the axis is long and
        // centred on the part, the texture wrapped once around it.
        let length_ = length(axis);
        let along = select(vec3f(0.0, 1.0, 0.0), axis / length_, length_ > 1e-6);
        let helper = select(vec3f(1.0, 0.0, 0.0), vec3f(0.0, 0.0, 1.0), abs(along.x) > 0.9);
        let t = normalize(cross(along, helper));
        let bt = cross(along, t);
        let around = (f32(vertex / 6u) + corner.x * 0.5 + 0.5) / f32(COLUMN_SIDES);
        let up = corner.y * 0.5 + 0.5;
        let angle = around * 6.28318530718;
        let radius = mix(1.0, draw.shade.w, up) * half;
        out.world = center + along * (up - 0.5) * length_ + (t * cos(angle) + bt * sin(angle)) * radius;
        out.clip = camera.view_proj * vec4f(out.world, 1.0);
        let uv = vec2f(around, 1.0 - up);
        out.uv = frame_uv(uv, c.x);
        out.uv2 = frame_uv(uv, s.w);
        out.blend = select(0.0, fract(max(c.x, 0.0)), draw.flip.w != 0u);
        out.color = colour;
        return out;
    }
    let rotation = radians(b.w);
    // A sprite taller or shorter than it is wide.
    let shaped = corner * vec2f(1.0, draw.shade.z);
    var world = center;
    switch draw.ints.w {
        case MODE_AXIS, MODE_SPHEROID: {
            // Along the axis (its full length), `size` wide across it and the view.
            let length_ = length(axis);
            let along = select(camera.up, axis / length_, length_ > 1e-6);
            let to_eye = normalize(camera.eye - center);
            var across = cross(along, to_eye);
            let across_length = length(across);
            across = select(camera.right, across / across_length, across_length > 1e-5);
            var reach = length_ * 0.5;
            if (draw.ints.w == MODE_SPHEROID) {
                reach += half;
            }
            world = center + along * corner.y * reach + across * corner.x * half;
        }
        case MODE_PLANE: {
            // Flat across the axis (its normal), turned by the rotation.
            let normal = select(vec3f(0.0, 1.0, 0.0), normalize(axis), length(axis) > 1e-6);
            let helper = select(vec3f(1.0, 0.0, 0.0), vec3f(0.0, 0.0, 1.0), abs(normal.x) > 0.9);
            let t = normalize(cross(normal, helper));
            let bt = cross(normal, t);
            let q = rotate2(shaped, rotation) * half;
            world = center + t * q.x + bt * q.y;
        }
        default: {
            let q = rotate2(shaped, rotation) * half;
            world = center + camera.right * q.x + camera.up * q.y;
        }
    }
    let uv = vec2f(corner.x * 0.5 + 0.5, 0.5 - corner.y * 0.5);
    out.uv = frame_uv(uv, c.x);
    out.uv2 = frame_uv(uv, s.w);
    out.blend = select(0.0, fract(max(c.x, 0.0)), draw.flip.w != 0u);
    out.world = world;
    out.clip = camera.view_proj * vec4f(world, 1.0);
    out.color = colour;
    return out;
}

// The texel under a part: its texture (cross-faded into the next frame), or the built-in
// soft dot.
fn part_texel(uv: vec2f, uv2: vec2f, blend: f32) -> vec4f {
    if (draw.flip.z == 0u) {
        let r = length(uv * 2.0 - 1.0);
        return vec4f(vec3f(1.0 - smoothstep(0.0, 1.0, r)), 1.0 - smoothstep(0.7, 1.0, r));
    }
    var texel = textureSample(effect_texture, effect_sampler, uv);
    if (draw.flip.w != 0u) {
        texel = mix(texel, textureSample(effect_texture, effect_sampler, uv2), blend);
    }
    return texel;
}

// The ramp's colour at `x` (0–1), linear between its keys.
fn ramp_at(x: f32) -> vec3f {
    let keys = u32(draw.shade.y);
    var colour = draw.ramp[0].yzw;
    for (var i = 1u; i < keys; i += 1u) {
        let a = draw.ramp[i - 1u];
        let b = draw.ramp[i];
        if (x >= b.x) {
            colour = b.yzw;
        } else if (x > a.x) {
            colour = mix(a.yzw, b.yzw, (x - a.x) / max(b.x - a.x, 1e-6));
        }
    }
    return colour;
}

// A part's colour, alpha and additivity at a texel.
struct PartShade {
    color: vec3f,
    alpha: f32,
    additive: f32,
}

fn part_shade(color: vec4f, texel: vec4f, shade: vec3f) -> PartShade {
    var out: PartShade;
    out.additive = select(draw.look.x, shade.x, shade.x >= 0.0);
    if (draw.shade.y > 0.5) {
        // The texture's brightness, heated, picks the colour from the ramp.
        out.color = color.rgb * ramp_at(clamp(texel.r * shade.z, 0.0, 1.0));
    } else {
        out.color = color.rgb * texel.rgb;
    }
    out.alpha = color.a * texel.a;
    if (shade.y > 0.0) {
        // Erosion: thin parts of the sprite go first, its dense centre last.
        let w = max(draw.shade.x, 1e-3);
        out.alpha *= smoothstep(shade.y - w, shade.y + w, texel.a);
    }
    if (draw.look.w > 0.0 && draw.look.x > 0.5) {
        // A white-hot core: where the sprite is densest its colour burns towards white at
        // its brightest channel.
        let density = out.alpha / max(color.a, 1e-4);
        let heat = draw.look.w * smoothstep(0.35, 0.95, density);
        let peak = max(out.color.r, max(out.color.g, out.color.b));
        out.color = mix(out.color, vec3f(peak), heat);
    }
    return out;
}
