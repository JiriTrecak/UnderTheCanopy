// The landscape (docs/renderer.md, the lighting model, D182), drawn as Unreal draws one: a heightmap
// grid whose ground is up to eight layers mixed per pixel by painted weight maps, each layer
// its own albedo, normal and mask (roughness in green) at its own tiling, normal strength and
// roughness. Lit by `surface_light` like every surface.

struct Land {
    // x, z of the first sample, spacing in metres, sample count across (x)
    grid: vec4f,
    // sample count down (z), layers, 1 with baked light, 1 for the height lerp chain
    counts: vec4u,
    // baked light: quads per section, sections across (u, v), 0
    lightmap: vec4f,
    // per layer: repeats per metre, normal intensity, roughness multiplier, fixed roughness (< 0: none)
    layer: array<vec4f, 8>,
    // per layer: albedo tint times brightness, desaturation (negative saturates)
    look: array<vec4f, 8>,
    // per layer: blend amount, blend contrast (the height lerp chain)
    blend: array<vec4f, 8>,
    // baked light: Unreal's scale and bias inside a section (quads), 1 when set
    lightmap_uv: vec4f,
    // decals: x, z of the cells' corner, cell metres, cells across x (0: none)
    decal: vec4f,
    // decals: cells across z, first decal layer, where the decals and the cells start in
    // `decals`
    decal_counts: vec4u,
    // per layer: rotation and second rotation (turns), 1 with a second rotation, 1 height blended
    turn: array<vec4f, 8>,
    // per layer: occlusion intensity and amount, specularity (< 0: none), from albedo
    shade: array<vec4f, 8>,
    // per layer: the layer whose height the roughness weight blends with
    rough_height: array<vec4u, 8>,
    // texture frame: origin, 1 when set, the tile noise's layer of `mask_layers`; its axes (u row, v row)
    uv_origin: vec4f,
    uv_axes: vec4f,
    // tile noise: repeats per metre, channel, 1 when set; 1 with Unreal's specular
    noise: vec4f,
    // the virtual texture's texel (metres), 1 when set; 1 with stored normals
    texel: vec4f,
    // the point the virtual texture pass's view vectors run to (xyz), 1 when set
    vt_view: vec4f,
}

@group(1) @binding(0) var<uniform> land: Land;
@group(1) @binding(1) var heights: texture_2d<f32>;
// the eight layers' weights, four a layer
@group(1) @binding(2) var weights: texture_2d_array<f32>;
@group(1) @binding(4) var albedo_layers: texture_2d_array<f32>;
@group(1) @binding(5) var normal_layers: texture_2d_array<f32>;
@group(1) @binding(6) var mask_layers: texture_2d_array<f32>;
@group(1) @binding(7) var land_repeat: sampler;
@group(1) @binding(8) var land_clamp: sampler;
@group(1) @binding(9) var lightmaps: texture_2d_array<f32>;
@group(1) @binding(10) var sky_occlusion: texture_2d_array<f32>;

// One section's baked light: Unreal's high-quality lightmap decode (two coefficients' scale
// and add), its place in the atlas (scale xy, bias zw), its textures (lightmap, sky + 1).
struct LightmapSection {
    scale0: vec4f,
    add0: vec4f,
    scale1: vec4f,
    add1: vec4f,
    coord: vec4f,
    // lightmap, sky occlusion + 1, shadow map + 1 (a layer of the lightmaps); the layers the
    // section mixes (bit i: layer i) with bit 31 set, 0 when not given
    textures: vec4u,
    // the shadow map's place (scale xy, bias zw); x: its inverse penumbra
    shadow: vec4f,
    shadow_look: vec4f,
}
@group(1) @binding(11) var<storage, read> sections: array<LightmapSection>;
@group(1) @binding(12) var section_index: texture_2d<u32>;
// Decals (landscape.rs `decal_buffer`): materials, decals, cells, then the cells' lists.
@group(1) @binding(13) var<storage, read> decals: array<vec4f>;

// Unreal's desaturation weights.
const GREY = vec3f(0.3, 0.59, 0.11);

// One layer's images at one rotation: albedo, the mask, and the normal's slopes along the
// texture frame's u and v.
struct LayerSample {
    albedo: vec3f,
    mask: vec4f,
    normal: vec3f,
}

fn layer_sample(i: u32, base: vec2f, gx: vec2f, gy: vec2f, turns: f32) -> LayerSample {
    // Unreal's CustomRotator: about the middle of a repeat, then the normal turned back
    let a = turns * 6.2831853;
    let c = cos(a);
    let s = sin(a);
    let rot = mat2x2f(vec2f(c, s), vec2f(-s, c));
    let uv = rot * (base - 0.5) + 0.5;
    let rx = rot * gx;
    let ry = rot * gy;
    var out: LayerSample;
    out.albedo = textureSampleGrad(albedo_layers, land_repeat, uv, i, rx, ry).rgb;
    out.mask = textureSampleGrad(mask_layers, land_repeat, uv, i, rx, ry);
    let nm = textureSampleGrad(normal_layers, land_repeat, uv, i, rx, ry).rg * 2.0 - 1.0;
    // the image's slopes (green back to DirectX's) in the turned frame, into the frame's; z
    // rebuilt from them as their two-channel normal maps are
    out.normal = vec3f(transpose(rot) * vec2f(nm.x, -nm.y), sqrt(max(1.0 - dot(nm, nm), 0.0)));
    return out;
}

fn mix_sample(a: LayerSample, b: LayerSample, t: f32) -> LayerSample {
    return LayerSample(mix(a.albedo, b.albedo, t), mix(a.mask, b.mask, t), mix(a.normal, b.normal, t));
}

// The texture frame at a ground point (metres).
fn land_uv(xz: vec2f) -> vec2f {
    let d = xz - land.uv_origin.xy;
    return vec2f(dot(land.uv_axes.xy, d), dot(land.uv_axes.zw, d));
}

fn land_uv_dir(d: vec2f) -> vec2f {
    return vec2f(dot(land.uv_axes.xy, d), dot(land.uv_axes.zw, d));
}

struct Baked {
    // luminance times colour, before the directionality
    light: vec3f,
    // the directionality's terms against (n.x, n.y, −n.z, 1)
    sh: vec4f,
    // the sky as baked: xyz the bent normal (ours, unit), w the share of sky seen
    sky: vec4f,
    // the stationary sun's baked shadow (its share of light); below 0 without one
    shadow: f32,
}

// Unreal's baked light at a point (LightmapCommon.ush): log luminance and its residual,
// The layers the section under `world` mixes (LightmapSection.textures.w), 0 when unknown.
fn section_layers(world: vec3f) -> u32 {
    if (land.counts.z == 0u) {
        return 0u;
    }
    let c = f32(land.counts.x) - 1.0 - (world.z - land.grid.y) / land.grid.z;
    let r = (world.x - land.grid.x) / land.grid.z;
    let su = i32(floor(c / land.lightmap.x));
    let sv = i32(floor(r / land.lightmap.x));
    if (su < 0 || sv < 0 || su >= i32(land.lightmap.y) || sv >= i32(land.lightmap.z)) {
        return 0u;
    }
    let id = textureLoad(section_index, vec2i(su, sv), 0).r;
    if (id == 0u) {
        return 0u;
    }
    return sections[id - 1u].textures.w;
}

// colour and the SH directionality; the stationary sky light's bent normal and occlusion;
// the stationary sun's static shadow (a distance field sharpened over its penumbra).
fn baked_light(world: vec3f) -> Baked {
    var out = Baked(vec3f(0.0), vec4f(0.0), vec4f(0.0, 1.0, 0.0, 1.0), -1.0);
    if (land.counts.z == 0u) {
        return out;
    }
    let fi = (world.x - land.grid.x) / land.grid.z;
    let fj = (world.z - land.grid.y) / land.grid.z;
    // their grid: columns run along our z reversed, rows along our x
    let c = f32(land.counts.x) - 1.0 - fj;
    let r = fi;
    let q = land.lightmap.x;
    let su = i32(floor(c / q));
    let sv = i32(floor(r / q));
    if (su < 0 || sv < 0 || su >= i32(land.lightmap.y) || sv >= i32(land.lightmap.z)) {
        return out;
    }
    let id = textureLoad(section_index, vec2i(su, sv), 0).r;
    if (id == 0u) {
        return out;
    }
    let sec = sections[id - 1u];
    let lx = (c - f32(su) * q) / q;
    let ly = (r - f32(sv) * q) / q;
    var ul = (lx * q + 0.5) / (q + 1.0);
    var vl = (ly * q + 0.5) / (q + 1.0);
    if (land.lightmap_uv.z > 0.5) {
        // Unreal's: past the border each lightmap carries from its neighbours
        ul = lx * q * land.lightmap_uv.x + land.lightmap_uv.y;
        vl = ly * q * land.lightmap_uv.x + land.lightmap_uv.y;
    }
    // inside the section's own part of the atlas by half a texel, so filtering never
    // reaches a neighbour's light
    let texel = 1.0 / vec2f(textureDimensions(lightmaps).xy) * vec2f(1.0, 2.0);
    let uv = clamp(vec2f(ul, vl) * sec.coord.xy + sec.coord.zw, sec.coord.zw + texel * 0.5,
        sec.coord.zw + sec.coord.xy - texel * 0.5);
    let l0 = textureSampleLevel(lightmaps, land_clamp, vec2f(uv.x, uv.y * 0.5), sec.textures.x, 0.0);
    let l1 = textureSampleLevel(lightmaps, land_clamp, vec2f(uv.x, uv.y * 0.5 + 0.5), sec.textures.x, 0.0);
    var log_l = l0.w + l1.w * (1.0 / 255.0) - (0.5 / 255.0);
    log_l = log_l * sec.scale0.w + sec.add0.w;
    let uvw = l0.rgb * l0.rgb * sec.scale0.rgb + sec.add0.rgb;
    let lum = exp2(log_l) - 0.01858136;
    out.sh = l1 * sec.scale1 + sec.add1;
    out.light = uvw * lum;
    if (sec.textures.y > 0u) {
        let so = textureSampleLevel(sky_occlusion, land_clamp, uv, sec.textures.y - 1u, 0.0);
        // their bent normal (x, y, z) is ours (y, z, −x)
        let bent = so.rgb * 2.0 - 1.0;
        out.sky = vec4f(normalize(vec3f(bent.y, bent.z, -bent.x) + vec3f(0.0, 1e-5, 0.0)), so.a * so.a);
    }
    if (sec.textures.z > 0u) {
        let at = clamp(vec2f(ul, vl) * sec.shadow.xy + sec.shadow.zw, sec.shadow.zw + texel * vec2f(0.5, 0.25),
            sec.shadow.zw + sec.shadow.xy - texel * vec2f(0.5, 0.25));
        let d = textureSampleLevel(lightmaps, land_clamp, at, sec.textures.z - 1u, 0.0).r;
        let f = clamp(d * sec.shadow_look.x + (0.5 - 0.5 * sec.shadow_look.x), 0.0, 1.0);
        out.shadow = f * f;
    }
    return out;
}

struct LandOut {
    // invariant: the occlusion prepass and the forward pass place it exactly alike
    @builtin(position) @invariant clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    // the virtual texture's texel the material is evaluated at (metres)
    @location(3) @interpolate(flat) texel: f32,
}

// Where the ground's picture is drawn this frame (landscape.rs `PictureStrips`): per rectangle,
// the world x and z of its low corner and their texel in the picture; its texel's size in
// metres and 1 / the picture's texels across.
struct PictureStrip {
    place: vec4f,
    scale: vec4f,
}

struct PictureStrips {
    strips: array<PictureStrip, 8>,
}

@group(1) @binding(14) var<uniform> picture_strips: PictureStrips;
// The ground's picture, read (its forward and occlusion passes; landscape.rs `GroundPicture`):
// each level's colour, then each level's normal.
@group(2) @binding(0) var ground_picture_map: texture_2d_array<f32>;

fn land_size() -> vec2i {
    return vec2i(i32(land.grid.w), i32(land.counts.x));
}

fn land_height(p: vec2i) -> f32 {
    return textureLoad(heights, clamp(p, vec2i(0), land_size() - 1), 0).r;
}

// The stored normal's x and y (along the texture frame's u and v) between samples, as
// Unreal's landscape passes read their heightmap's normal channels.
fn land_stored_normal(uv: vec2f) -> vec2f {
    let g = uv * vec2f(land_size()) - 0.5;
    let i = vec2i(floor(g));
    let f = g - floor(g);
    let last = land_size() - 1;
    let a = textureLoad(heights, clamp(i, vec2i(0), last), 0).gb;
    let b = textureLoad(heights, clamp(i + vec2i(1, 0), vec2i(0), last), 0).gb;
    let c = textureLoad(heights, clamp(i + vec2i(0, 1), vec2i(0), last), 0).gb;
    let d = textureLoad(heights, clamp(i + vec2i(1, 1), vec2i(0), last), 0).gb;
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}

fn land_vertex(vid: u32) -> vec2i {
    let n = u32(land.grid.w);
    return vec2i(i32(vid % n), i32(vid / n));
}

fn land_world(p: vec2i) -> vec3f {
    return vec3f(land.grid.x + f32(p.x) * land.grid.z, land_height(p), land.grid.y + f32(p.y) * land.grid.z);
}

fn land_out(vid: u32) -> LandOut {
    let p = land_vertex(vid);
    let world = land_world(p);
    let s = land.grid.z;
    let n = normalize(vec3f(
        land_height(p - vec2i(1, 0)) - land_height(p + vec2i(1, 0)),
        2.0 * s,
        land_height(p - vec2i(0, 1)) - land_height(p + vec2i(0, 1)),
    ));
    var out: LandOut;
    out.clip = frame.view_proj * vec4f(world, 1.0);
    out.world = world;
    out.normal = n;
    out.uv = (vec2f(p) + 0.5) / vec2f(land_size());
    out.texel = land.texel.x;
    return out;
}

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> LandOut {
    return land_out(vid);
}

// The ground from straight above, over the square `frame.ground_picture` names: the pass
// that draws its material into the ground's picture (landscape.rs `GroundPicture`).
@vertex
fn vs_picture(@builtin(vertex_index) vid: u32, @builtin(instance_index) strip: u32) -> LandOut {
    var out = land_out(vid);
    let s = picture_strips.strips[strip];
    let t = ((out.world.xz - s.place.xy) / s.scale.x + s.place.zw) * s.scale.y;
    out.clip = vec4f(t.x * 2.0 - 1.0, 1.0 - t.y * 2.0, 0.5, 1.0);
    out.texel = s.scale.x;
    return out;
}

@vertex
fn vs_shadow(@builtin(vertex_index) vid: u32) -> @builtin(position) vec4f {
    return frame.view_proj * vec4f(land_world(land_vertex(vid)), 1.0);
}

// The ground's surface at a fragment: its layers and decals, its baked light.
fn ground_surface(in: LandOut) -> Surface {
    var s = ground_cached(in);
    // our own bake in place of the imported one (D186): the ground's baked light, where it
    // has none the probes'
    if ((frame.counts.y & 4096u) != 0u) {
        s.model = LIGHT_STANDARD;
        return with_ground_light(s);
    }
    // its own baked light, lit as every lightmapped surface (lighting.wgsl LIGHT_LIGHTMAP)
    let baked = baked_light(in.world);
    s.lightmap = baked.light;
    s.lightmap_sh = baked.sh;
    s.sky_bent = baked.sky;
    s.static_shadow = baked.shadow;
    return s;
}

// The ground's material at a fragment as its picture holds it (Unreal's main pass reads its
// virtual texture at level 0, bilinear): its base colour and specular, its normal's two level
// components and its roughness; the material itself where the picture does not hold the place
// yet or holds no ground (holes).
fn ground_cached(in: LandOut) -> Surface {
    let at = ground_picture_at(in.world.xz);
    if (at.z >= 0.0) {
        let layer = i32(at.z);
        let packed = textureSampleLevel(ground_picture_map, repeat_sampler, at.xy, layer + 2, 0.0);
        if (packed.a > 0.99) {
            let c = textureSampleLevel(ground_picture_map, repeat_sampler, at.xy, layer, 0.0);
            let level = packed.xy * 2.0 - 1.0;
            var s: Surface;
            s.position = in.world;
            s.normal = vec3f(level.x, sqrt(max(1.0 - dot(level, level), 0.0)), level.y);
            s.albedo = srgb_decode(c.rgb);
            s.roughness = clamp(packed.z, 0.05, 1.0);
            s.metalness = 0.0;
            s.occlusion = 1.0;
            s.backside = 0.0;
            s.specular = c.a * 2.0;
            s.model = LIGHT_LIGHTMAP;
            return s;
        }
    }
    return ground_material(in);
}

// The ground's material at a fragment: its layers and decals.
fn ground_material(in: LandOut) -> Surface {
    let wa = textureSample(weights, land_clamp, in.uv, 0);
    let wb = textureSample(weights, land_clamp, in.uv, 1);
    let w = array<f32, 8>(wa.r, wa.g, wa.b, wa.a, wb.r, wb.g, wb.b, wb.a);
    var total = 0.0;
    for (var i = 0u; i < land.counts.y; i++) {
        total += w[i];
    }
    total = max(total, 1e-4);
    let du = normalize(land.uv_axes.xy);
    let dv = normalize(land.uv_axes.zw);
    // The ground's normal in the landscape's own frame (x along u, y along v, z up): the
    // stored one, z rebuilt, or the heights' own.
    let mesh_n = normalize(in.normal);
    var nl = vec3f(dot(du, mesh_n.xz), dot(dv, mesh_n.xz), mesh_n.y);
    if (land.texel.z > 0.5) {
        let st = land_stored_normal(in.uv);
        nl = vec3f(st, sqrt(max(1.0 - dot(st, st), 0.0)));
    }
    // Unreal's landscape tangent frame: x from the normal's x and z alone, y their cross
    let tan_x = normalize(vec3f(nl.z, 0.0, -nl.x));
    let tan_y = cross(nl, tan_x);
    // derivatives taken once, outside the layer loop's non-uniform flow
    let ddx_xz = dpdx(in.world.xz);
    let ddy_xz = dpdy(in.world.xz);
    // the texture frame and its world directions (u, v) on the ground
    let fuv = land_uv(in.world.xz);
    // the frame's derivatives: the screen's, or Unreal's virtual texture texel (its layers
    // drawn at that size, read back at its finest level whatever the distance)
    let vt = land.texel.y > 0.5;
    let fgx = select(land_uv_dir(ddx_xz), vec2f(in.texel, 0.0), vt);
    let fgy = select(land_uv_dir(ddy_xz), vec2f(0.0, in.texel), vt);
    // Unreal's random tile rotation picks between a layer's two rotations by this noise
    var tile = 0.0;
    if (land.noise.z > 0.5) {
        let nuv = fuv * land.noise.x;
        let nz = textureSampleGrad(mask_layers, land_repeat, nuv, u32(land.uv_origin.w), fgx * land.noise.x, fgy * land.noise.x);
        tile = nz[u32(land.noise.y)];
    }
    var albedo = vec3f(0.0);
    var detail = vec3f(0.0);
    var rough = 0.0;
    var spec = 0.0;
    // Unreal's landscape layer blend: a height blended layer's weight becomes
    // clamp(2 weight - 1 + amount height^contrast, 0.0001, 1) with its height the mask's
    // alpha; a weight blended layer keeps its weight; then all are normalised. Without
    // height blended layers (or with land.counts.w == 0) the weights mix linearly.
    var hw = array<f32, 8>(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    var hsum = 0.0;
    var colours = array<vec3f, 8>();
    var normals = array<vec3f, 8>();
    var roughs = array<f32, 8>();
    var specs = array<f32, 8>();
    var heights = array<f32, 8>(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    var raw = array<f32, 8>(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    // Unreal mixes every layer its section's material owns, whatever the painted weight (a
    // height blended layer shows wherever 2 weight - 1 + its height term is above 0); without
    // that knowledge, the layers painted here.
    let owned = section_layers(in.world);
    for (var i = 0u; i < land.counts.y; i++) {
        let wi = w[i] / total;
        if (owned == 0u && wi <= 0.002) {
            continue;
        }
        if (owned != 0u && (owned & (1u << i)) == 0u) {
            continue;
        }
        let l = land.layer[i];
        let tn = land.turn[i];
        let sh = land.shade[i];
        let base = fuv * l.x;
        let gx = fgx * l.x;
        let gy = fgy * l.x;
        var ls = layer_sample(i, base, gx, gy, tn.x);
        if (tn.z > 0.5) {
            // the second rotation's sample where the noise, raised by its height, says
            let second = layer_sample(i, base, gx, gy, tn.y);
            let pick = clamp(5.0 * (second.mask.a * tile + clamp(tile, 0.0, 1.0)) - 2.0, 0.0, 1.0);
            ls = mix_sample(ls, second, pick);
        }
        let look = land.look[i];
        let grey = dot(ls.albedo, GREY);
        // desaturated, times the tint and brightness, then the mask's occlusion
        let occlusion = select(min(pow(ls.mask.b, sh.x), 1.0), 0.0, ls.mask.b <= 0.0);
        colours[i] = max(mix(ls.albedo, vec3f(grey), look.w), vec3f(0.0)) * look.rgb * mix(occlusion, 1.0, sh.y);
        // the slopes along u and v, times the layer's normal intensity
        normals[i] = vec3f(ls.normal.xy * l.y, ls.normal.z);
        // a negative multiplier reads the mask's green as gloss
        let m = ls.mask;
        // not clamped per layer: their pass mixes the layers' products (one multiplies by 11)
        // and only what it stores is held to 0–1
        let from_mask = select(m.g * l.z, clamp(1.0 + m.g * l.z, 0.0, 1.0), l.z < 0.0);
        roughs[i] = select(from_mask, l.w, l.w >= 0.0);
        specs[i] = mix(sh.z, ls.albedo.r, sh.w);
        let height = select(pow(max(m.a, 0.0), land.blend[i].y) * land.blend[i].x, 0.0, m.a <= 0.0);
        heights[i] = height;
        raw[i] = wi;
        hw[i] = select(wi, clamp(2.0 * wi - 1.0 + height, 0.0001, 1.0), tn.w > 0.5 && land.counts.w == 1u);
        hsum += hw[i];
    }
    hsum = max(hsum, 1e-4);
    // Unreal's virtual texture specular: their pass mixes each layer's specularity by a
    // fresnel of the view vector, lerp(f, specular, f) with
    // f = saturate(((1 - max(N.V, 0))^0.7 * 0.96 + 0.04) * 1.2 - 0.1), N the ground's stored
    // normal. V is the virtual texture pass's own view vector. Unreal draws the virtual texture
    // in an orthographic view and applies no view origin there (FViewMatrices leaves
    // PreViewTranslation at 0), so V runs from the ground to the world's origin: nearly level
    // over most of a map, which leaves every layer close to its own specularity. Without that
    // origin, from straight above.
    var nv_vt = nl.z;
    if (land.vt_view.w > 0.5) {
        let stored = vec3f(du.x * nl.x + dv.x * nl.y, nl.z, du.y * nl.x + dv.y * nl.y);
        nv_vt = dot(stored, normalize(land.vt_view.xyz - in.world));
    }
    nv_vt = max(nv_vt, 0.0);
    let slope_f = pow(max(1.0 - nv_vt, 1e-4), 0.7) * 0.96 + 0.04;
    let fv = clamp(slope_f * 1.2 - 0.1, 0.0, 1.0);
    // Their roughness blend: the same height blend, with each layer's height taken from the
    // layer the material wires into it (land.rough_height)
    var rw = array<f32, 8>(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    var rsum = 0.0;
    for (var i = 0u; i < land.counts.y; i++) {
        if (hw[i] <= 0.0) {
            continue;
        }
        let blended = land.turn[i].w > 0.5 && land.counts.w == 1u;
        rw[i] = select(raw[i], clamp(2.0 * raw[i] - 1.0 + heights[land.rough_height[i].x], 0.0001, 1.0), blended);
        rsum += rw[i];
    }
    rsum = max(rsum, 1e-4);
    for (var i = 0u; i < land.counts.y; i++) {
        let k = hw[i] / hsum;
        if (k > 0.0) {
            albedo += colours[i] * k;
            detail += normals[i] * k;
            spec += mix(fv, specs[i], fv) * k;
        }
        rough += roughs[i] * rw[i] / rsum;
    }
    // their virtual texture holds 8-bit values: the mixed roughness and specular end at 0–1
    rough = clamp(rough, 0.0, 1.0);
    spec = clamp(spec, 0.0, 1.0);
    // The layers' normal through the ground's frame into the world, a unit normal as their
    // virtual texture stores it.
    let layered = tan_x * detail.x + tan_y * detail.y + nl * detail.z;
    var normal = normalize(vec3f(du * layered.x + dv * layered.y, layered.z).xzy);
    // Decals painted over it, in order, as Unreal's virtual texture takes them.
    if (land.decal.w > 0.0) {
        let cx = i32(floor((in.world.x - land.decal.x) / land.decal.z));
        let cz = i32(floor((in.world.z - land.decal.y) / land.decal.z));
        if (cx >= 0 && cz >= 0 && cx < i32(land.decal.w) && cz < i32(land.decal_counts.x)) {
            let cell = decals[land.decal_counts.w + u32(cz) * u32(land.decal.w) + u32(cx)];
            let cells_end = land.decal_counts.w + land.decal_counts.x * u32(land.decal.w);
            for (var k = 0u; k < u32(cell.y); k++) {
                let at = u32(cell.x) + k;
                let packed = decals[cells_end + at / 4u];
                let id = u32(packed[at % 4u]);
                let d0 = decals[land.decal_counts.z + id * 2u];
                let d1 = decals[land.decal_counts.z + id * 2u + 1u];
                let off = in.world.xz - d0.xy;
                let uv = vec2f(dot(d0.zw, off), dot(d1.xy, off)) + 0.5;
                if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) {
                    continue;
                }
                if (d1.z < 0.0) {
                    // a hole in the landscape: what lies below shows
                    if (length(uv - 0.5) < 0.5) {
                        discard;
                    }
                    continue;
                }
                let mat = u32(d1.z);
                let look = decals[mat * 2u];
                let params = decals[mat * 2u + 1u];
                let layer = land.decal_counts.y + mat;
                // derivatives of the decal's uv: its map applied to the world's
                let tx = select(ddx_xz, vec2f(in.texel, 0.0), vt);
                let ty = select(ddy_xz, vec2f(0.0, in.texel), vt);
                let gx = vec2f(dot(d0.zw, tx), dot(d1.xy, tx));
                let gy = vec2f(dot(d0.zw, ty), dot(d1.xy, ty));
                let a = textureSampleGrad(albedo_layers, land_clamp, uv, layer, gx, gy);
                let grey = dot(a.rgb, GREY);
                let m = textureSampleGrad(mask_layers, land_clamp, uv, layer, gx, gy);
                // Unreal's decal pass: desaturated, brightness and tint, the mask's blue as
                // occlusion at half strength
                let colour = max(mix(a.rgb, vec3f(grey), look.w), vec3f(0.0)) * look.rgb * mix(clamp(m.b, 0.0, 1.0), 1.0, 0.5);
                let n2 = textureSampleGrad(normal_layers, land_clamp, uv, layer, gx, gy).rg * 2.0 - 1.0;
                // z rebuilt from the two channels, as their decal pass does
                let nm = vec3f(n2, sqrt(max(1.0 - dot(n2, n2), 0.0)));
                // the decal's texture axes on the ground
                let tu = normalize(d0.zw);
                let tv = normalize(d1.xy);
                let xy = (nm.x * tu - nm.y * tv) * params.x;
                albedo = mix(albedo, colour, a.a);
                // its specularity is its albedo's red
                spec = mix(spec, a.r, a.a);
                // its normal lies in the world's frame (their decals are level planes), blended
                // over the stored one
                normal = mix(normal, normalize(vec3f(xy.x, nm.z, xy.y)), a.a);
                // their decal pass's roughness: the mask's green times its intensity plus its
                // amount, through its contrast
                rough = mix(rough, clamp(mix(-params.w, 1.0 + params.w, m.g * params.y + params.z), 0.0, 1.0), a.a);
            }
        }
    }
    var s: Surface;
    s.position = in.world;
    // Their virtual texture keeps the normal's two level components (and z's sign); their main
    // pass rebuilds the third from them, so a decal fading in leaves no shortened normal.
    let level = normal.xz;
    s.normal = vec3f(level.x, sqrt(max(1.0 - dot(level, level), 0.0)), level.y);
    s.albedo = albedo;
    s.roughness = clamp(rough, 0.05, 1.0);
    s.metalness = 0.0;
    s.occlusion = 1.0;
    s.backside = 0.0;
    // Unreal's specularity 0.5 is our full specular
    s.specular = select(1.0, spec * 2.0, land.noise.w > 0.5);
    s.model = LIGHT_LIGHTMAP;
    return s;
}

@fragment
fn fs_main(in: LandOut) -> SceneOut {
    let s = ground_surface(in);
    let view = normalize(frame.eye.xyz - in.world);
    return scene_out(vec4f(surface_light(s, view, in.clip.xy), 1.0), in.world);
}

// The ground's picture: its base colour and specular (Unreal's, 0.5 the usual); its normal's
// two level components, its roughness, and 1 where ground was drawn.
struct PictureOut {
    @location(0) colour: vec4f,
    @location(1) normal: vec4f,
}

@fragment
fn fs_picture(in: LandOut) -> PictureOut {
    let s = ground_material(in);
    var out: PictureOut;
    // (sRGB-encoded here: the picture is one plain texture for colour and normal alike)
    out.colour = vec4f(srgb_encode(s.albedo), s.specular * 0.5);
    out.normal = vec4f(s.normal.xz * 0.5 + 0.5, s.roughness, 1.0);
    return out;
}

// The occlusion prepass (occlusion.rs): the ground's shading normal and depth.
@fragment
fn fs_occlusion(in: LandOut) -> OcclusionOut {
    return occlusion_out(ground_surface(in).normal, in.world);
}
