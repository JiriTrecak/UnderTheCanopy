// The painted backdrop beyond the map (`backdrop.rs`): the sky, rings of painted trunk
// cards around the map, and a canopy ceiling of painted leaf cut-outs. Everything painted
// is flat colour lit here like the map, so it follows the day, the night and any
// atmosphere: the rings sink into the deep forest's shade with depth, the leaves let the
// sun through, and the sky in the gaps is the atmosphere's. Coverage comes from the
// paintings' alpha (alpha to coverage), so no sorting is needed. Like a sky they are never
// cut by the camera's far plane: what lies beyond it is drawn at the far plane. The haze
// pass (haze.wgsl) lets the sun's shafts through the canopy's painted gaps.

struct ForestFrame {
    // map size, view fade, daylight, 0
    params: vec4f,
    haze: vec4f,
    // haze start, end
    range: vec4f,
    // rgb sun tint
    sun: vec4f,
}

struct Layer {
    // centre x, z, radius (canopy: half extent), foot (canopy: height)
    place: vec4f,
    // ring: trunks, variants, width, depth; canopy: 0, 1 / scale, cos and sin of its turn
    shape: vec4f,
    // rgb deep shade albedo, light
    shade: vec4f,
    // ring: spread, jitter, seed, the height trunks reach at least; canopy: droop, depth,
    // offset x, z; sky: 0, brightness
    extra: vec4f,
    // canopy: its clearings' spacing, size, share; ring: the canopy's lowest layer, half
    // extent and droop (0 without a canopy)
    holes: vec4f,
}

@group(1) @binding(0) var<uniform> forest: ForestFrame;
@group(1) @binding(1) var<uniform> layer: Layer;
@group(1) @binding(2) var image: texture_2d<f32>;
@group(1) @binding(3) var image_sampler: sampler;

const CANOPY_QUADS: u32 = 48u;
const SKY_AROUND: u32 = 48u;
const SKY_UP: u32 = 16u;
const TAU: f32 = 6.2831853;
// Reverse-Z depths at the far plane: the sky just behind the backdrop.
const FAR_SKY: f32 = 5e-8;
// What lies beyond the far plane is drawn just inside it, still nearer in front of
// farther (a reverse-Z depth of FAR_SKY + FAR_REACH / distance), so the rings and the
// canopy keep their order under any camera's far plane.
const FAR_REACH: f32 = 1e-4;

fn projected(world: vec3f) -> vec4f {
    var clip = frame.view_proj * vec4f(world, 1.0);
    if (clip.w > 0.0) {
        clip.z = max(clip.z, clip.w * FAR_SKY + FAR_REACH);
    }
    return clip;
}

struct VsOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) uv: vec2f,
    // trunk cards: across the card (0–1), up it in heights of its painting, its variant,
    // up it (0–1)
    @location(2) card: vec4f,
}

fn quad_corner(v: u32) -> vec2f {
    return array<vec2f, 6>(
        vec2f(0.0, 0.0), vec2f(1.0, 0.0), vec2f(0.0, 1.0),
        vec2f(1.0, 0.0), vec2f(1.0, 1.0), vec2f(0.0, 1.0),
    )[v % 6u];
}

// Only towards the horizon: dissolved away as the camera pitches down to RTS views.
fn hidden(clip: vec4f) -> bool {
    let fade = forest.params.y;
    let dither = fract(dot(floor(clip.xy), vec2f(0.75487766, 0.56984029)));
    return fade < 0.01 || dither > fade;
}

// --- The sky ---------------------------------------------------------------------------

@vertex
fn vs_sky(@builtin(vertex_index) v: u32) -> VsOut {
    let quad = v / 6u;
    let cell = vec2f(f32(quad % SKY_AROUND), f32(quad / SKY_AROUND)) + quad_corner(v);
    let around = cell.x / f32(SKY_AROUND) * TAU;
    // From a little below the horizon to the zenith.
    let up = mix(-0.25, 1.5707963, cell.y / f32(SKY_UP));
    let direction = vec3f(cos(up) * cos(around), sin(up), cos(up) * sin(around));
    var out: VsOut;
    out.world = frame.eye.xyz + direction * 4000.0;
    out.uv = vec2f(0.0);
    var clip = frame.view_proj * vec4f(out.world, 1.0);
    clip.z = clip.w * FAR_SKY;
    out.clip = clip;
    return out;
}

@fragment
fn fs_sky(in: VsOut) -> SceneOut {
    if (hidden(in.clip)) {
        discard;
    }
    // The atmosphere's sky, brightest overhead, glowing round the sun.
    let direction = normalize(in.world - frame.eye.xyz);
    let towards = max(dot(direction, frame.sun_direction.xyz), 0.0);
    let glow = frame.sun.rgb * (pow(towards, 24.0) * 0.08 + pow(towards, 4.0) * 0.02);
    let sky = frame.sky.rgb * mix(0.55, 1.0, clamp(direction.y, 0.0, 1.0)) + glow;
    var out: SceneOut;
    out.color = vec4f(sky * layer.extra.y, 1.0);
    out.depth = encode_depth(view_depth(in.world));
    return out;
}

// --- The rings of trunk cards ----------------------------------------------------------

// PCG (O'Neill): a well-mixed 32-bit hash.
fn pcg(n: u32) -> u32 {
    let s = n * 747796405u + 2891336453u;
    let w = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u;
    return (w >> 22u) ^ w;
}

// Four values in 0..1 for trunk `n` of the ring with layout `seed`.
fn hash4(n: u32, seed: u32) -> vec4f {
    var out = vec4f(0.0);
    let base = pcg(seed * 0x9e3779b9u ^ n);
    for (var i = 0u; i < 4u; i++) {
        out[i] = f32(pcg(base + i) >> 8u) / 16777216.0;
    }
    return out;
}

// Which painting trunk `n` takes. Neighbours never take the same kind of tree: with an
// even number of four or more the atlas holds each kind twice, its two paintings half the
// atlas apart (kinds = variants / 2).
fn ring_variant(n: u32, count: u32, variants: f32, seed: u32) -> f32 {
    let v = min(floor(hash4(n, seed).w * variants), variants - 1.0);
    let previous = min(floor(hash4((n + count - 1u) % count, seed).w * variants), variants - 1.0);
    let half = variants * 0.5;
    let kinds = select(variants, half, variants >= 4.0 && fract(half) == 0.0);
    return select(v, (v + 1.0) % variants, (v % kinds) == (previous % kinds));
}

// One trunk card per six vertices, spread round the ring with its own place, width,
// depth and variant; it faces the map's centre. Taller than its painting, it goes on
// up past the canopy in the painting's upper bark (fs_ring).
@vertex
fn vs_ring(@builtin(vertex_index) v: u32) -> VsOut {
    let trunk = v / 6u;
    let corner = quad_corner(v);
    let seed = u32(layer.extra.z);
    let h = hash4(trunk, seed);
    let count = layer.shape.x;
    let variants = layer.shape.y;
    let angle = (f32(trunk) + 0.15 + h.x * 0.7) / count * TAU;
    let r = layer.place.z + (h.y - 0.5) * layer.extra.y;
    let width = layer.shape.z * (1.0 + (h.z - 0.5) * 2.0 * layer.extra.x);
    let size = vec2f(textureDimensions(image));
    let tall = size.y / (size.x / variants);
    let around = vec2f(cos(angle), sin(angle));
    let along = vec2f(-around.y, around.x);
    let foot = layer.place.xy + around * r + along * (corner.x - 0.5) * width;
    var out: VsOut;
    let painted = width * tall;
    let height = max(painted, layer.extra.w - layer.place.w);
    out.world = vec3f(foot.x, layer.place.w + corner.y * height, foot.y);
    let variant = ring_variant(trunk, u32(count), variants, seed);
    out.uv = vec2f(0.0);
    out.card = vec4f(corner.x, corner.y * height / painted, variant, corner.y);
    out.clip = projected(out.world);
    return out;
}

// The share of a trunk painting at its top that repeats, mirrored, above it.
const RING_UPPER: f32 = 0.45;

// A painting's coverage sharpened to its edge within about a pixel, so far, filtered-down
// cards keep a crisp outline instead of a faint box (alpha to coverage).
fn coverage(alpha: f32) -> f32 {
    return clamp((alpha - 0.5) / max(fwidth(alpha), 0.0001) + 0.5, 0.0, 1.0);
}

fn lit(albedo: vec3f, world: vec3f, normal: vec3f, backside: f32, clip: vec2f) -> vec3f {
    var surface: Surface;
    surface.position = world;
    surface.normal = normal;
    surface.albedo = albedo;
    surface.roughness = 1.0;
    surface.metalness = 0.0;
    surface.occlusion = 1.0;
    surface.backside = backside;
    surface.specular = 0.0;
    surface.model = LIGHT_STANDARD;
    return surface_light(surface, normalize(frame.eye.xyz - world), clip);
}

@fragment
fn fs_ring(in: VsOut) -> SceneOut {
    if (hidden(in.clip)) {
        discard;
    }
    // Up the painting from its foot; above it its upper bark again, mirrored, so the trunk
    // carries on without a seam or a stretch. Sampled with the unfolded gradients, so the
    // folds keep their mip.
    let up = in.card.y;
    let above = max(up - 1.0, 0.0) / RING_UPPER;
    let fold = 1.0 - abs(fract(above * 0.5) * 2.0 - 1.0);
    let v = select(1.0 - up, fold * RING_UPPER, up > 1.0);
    let variants = layer.shape.y;
    let uv = vec2f((in.card.z + in.card.x) / variants, v);
    let along = vec2f(in.card.x / variants, -up);
    let texel = textureSampleGrad(image, image_sampler, uv, dpdx(along), dpdy(along));
    // Roots that reach the card's sides fade out before its edge.
    // Its top, high above the canopy, fades out where a gap might show it.
    let side = smoothstep(0.0, 0.07, in.card.x) * smoothstep(0.0, 0.07, 1.0 - in.card.x)
        * (1.0 - smoothstep(0.85, 1.0, in.card.w));
    let alpha = coverage(texel.a * side);
    if (alpha < 0.01) {
        discard;
    }
    // Deeper rings stand further into the forest's shade; every trunk faces the map's
    // centre, so a ring towards the sun stands backlit.
    let albedo = mix(texel.rgb, layer.shade.rgb, layer.shape.w) * layer.shade.w;
    let normal = normalize(vec3f(layer.place.x - in.world.x, 0.0, layer.place.y - in.world.z));
    // Deeper in, less of the day reaches it; and up under the canopy, in its shade, the
    // trunk darkens into the leaves.
    var shaded = 0.0;
    if (layer.holes.x > 0.0) {
        let half = forest.params.x * 0.5;
        let beyond = max(length(in.world.xz - layer.place.xy) - half, 0.0) / max(layer.holes.y - half, 1.0);
        let under = layer.holes.x - layer.holes.z * beyond * beyond;
        shaded = smoothstep(under * 0.35, under, in.world.y);
    }
    let color = lit(albedo, in.world, normal, 0.0, in.clip.xy) * mix(1.0, 0.3, layer.shape.w)
        * mix(1.0, 0.2, shaded);
    return scene_out(vec4f(color, alpha), in.world);
}

// --- The canopy ------------------------------------------------------------------------

// The canopy's clearings: on a grid of `spacing` world units, a share of cells holds a round
// hole of about `size` across through every layer. 1 inside a hole, 0 outside. (backdrop.wgsl
// and haze.wgsl share this.)
fn clearing_hash(cell: vec2f) -> vec4f {
    let q = vec4f(
        dot(cell, vec2f(127.1, 311.7)),
        dot(cell, vec2f(269.5, 183.3)),
        dot(cell, vec2f(419.2, 371.9)),
        dot(cell, vec2f(73.1, 157.9)),
    );
    return fract(sin(q) * 43758.5453);
}

fn clearing(xz: vec2f, holes: vec4f) -> f32 {
    if (holes.x <= 0.0) {
        return 0.0;
    }
    let cell = floor(xz / holes.x);
    var open = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let c = cell + vec2f(f32(x), f32(y));
            let h = clearing_hash(c);
            if (h.z < holes.z) {
                let centre = (c + 0.2 + h.xy * 0.6) * holes.x;
                let r = holes.y * (0.35 + 0.4 * h.w);
                open = max(open, 1.0 - smoothstep(r * 0.45, r, length(xz - centre)));
            }
        }
    }
    return open;
}


// Each layer is a grid that bends down beyond the map, by `droop` metres at its rim, so the
// far canopy faces the eye instead of lying edge-on; the painting turns and shifts per
// layer so no two line up.
@vertex
fn vs_ceiling(@builtin(vertex_index) v: u32) -> VsOut {
    let quad = v / 6u;
    let cell = vec2f(f32(quad % CANOPY_QUADS), f32(quad / CANOPY_QUADS)) + quad_corner(v);
    let xz = layer.place.xy + (cell / f32(CANOPY_QUADS) * 2.0 - 1.0) * layer.place.z;
    let half = forest.params.x * 0.5;
    let beyond = max(length(xz - layer.place.xy) - half, 0.0) / max(layer.place.z - half, 1.0);
    var out: VsOut;
    out.world = vec3f(xz.x, layer.place.w - layer.extra.x * beyond * beyond, xz.y);
    let turned = vec2f(xz.x * layer.shape.z - xz.y * layer.shape.w, xz.x * layer.shape.w + xz.y * layer.shape.z);
    out.uv = turned * layer.shape.y + layer.extra.zw;
    out.clip = projected(out.world);
    return out;
}

@fragment
fn fs_ceiling(in: VsOut) -> SceneOut {
    // Seen only from below.
    if (hidden(in.clip) || frame.eye.y > in.world.y) {
        discard;
    }
    // Farther off and flatter to the eye, a blurrier mip: the leaves and the sky between
    // them stay, without shimmering.
    let sight = in.world - frame.eye.xyz;
    let dist = length(sight);
    let flat = 1.0 - abs(sight.y) / max(dist, 0.001);
    let bias = 1.0 + clamp(log2(max(dist, 1.0) / 300.0), 0.0, 3.0) + flat;
    var texel = textureSampleBias(image, image_sampler, in.uv, bias);
    // Clearings go through every layer: the sky shows there and the shafts fall through.
    texel.a *= 1.0 - clearing(in.world.xz, layer.holes);
    // Only its far rim, where it bends down to the forest floor, closes into shade.
    let far = smoothstep(forest.range.y, forest.range.y * 2.5, dist);
    if (texel.a < 0.04 && far < 0.5) {
        discard;
    }
    // Leaves are thin: the sun above shines through them. Farther off they lie deeper in
    // the forest's shade.
    // Seen from the side, near the horizon, it is the dark underside of a deep mass of
    // leaves: the light comes through only overhead.
    let side = smoothstep(0.7, 0.97, flat);
    let deep = max(max(layer.extra.y * smoothstep(forest.range.x, forest.range.y * 2.0, dist) * 0.6, side * 0.8), far);
    let albedo = mix(texel.rgb, layer.shade.rgb, deep) * layer.shade.w;
    let color = lit(albedo, in.world, vec3f(0.0, -1.0, 0.0), 1.0, in.clip.xy) * mix(1.0, 0.3, deep);
    return scene_out(vec4f(color, mix(texel.a, 1.0, far)), in.world);
}

