// The cliff kits' rock (D193, terrain/rocks.rs): face rocks, lip slabs and rubble laid along
// the walls, instanced. Part of the terrain's shader (terrain/gpu.rs `TERRAIN_WGSL`), after
// terrain.wgsl.

// --- Rock kit rock (`terrain/rocks.rs`) -----------------------------------------------

struct RockInfo {
    // 1 / tile, 1 / band, roughness
    params: vec3f,
    // the rock texture's albedo and normal layers in the tile arrays (NONE: no normal), how
    // its tops are coloured (`RockTops`: 1 a lip slab's ground, 2 bare stone), w 1 when the
    // rocks carry their own colour
    tiles: vec4u,
    // the faces' grade: a gain and a saturation on the rock's own colour
    grade: vec4f,
}

@group(2) @binding(2) var<uniform> rock: RockInfo;

// How up-facing slab rock (its lit normal's y) takes the ground's paint: none below the
// first, all above the second, a little on the slopes between.
const ROCK_UP: vec2f = vec2f(0.35, 0.95);

struct RockOut {
    // invariant: the occlusion prepass and the forward pass place it exactly alike
    @builtin(position) @invariant clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(3) below: f32,
    @location(4) tint: vec3f,
    @location(5) uv: vec2f,
    @location(6) rough: f32,
    @location(7) @interpolate(flat) layers: u32,
    // A lip slab's ground line (D193, `RockEdge`): four points of the wall's curve, how far
    // out past it the ground's line lies at each, and the metres across which its top fades
    // from the ground to its stone (0: no slab).
    @location(8) @interpolate(flat) line0: vec4f,
    @location(9) @interpolate(flat) line1: vec4f,
    @location(10) @interpolate(flat) reach: vec4f,
    @location(11) @interpolate(flat) fade: f32,
}

// What an instance's `layers` says beside its three tile layers: `ROCK_*` (terrain/rocks.rs,
// shader.rs).

// The kit's grade of its rock's own colour (`RockLook::face`): a gain and a saturation.
fn rock_grade(c: vec3f) -> vec3f {
    let gray = dot(c, vec3f(0.2126, 0.7152, 0.0722));
    return mix(vec3f(gray), c, rock.grade.y) * rock.grade.x;
}

// A piece instance's transform (rows of a 3×4) applied to a model point.
fn rock_place(p: vec3f, r0: vec4f, r1: vec4f, r2: vec4f) -> vec3f {
    let q = vec4f(p, 1.0);
    return vec3f(dot(r0, q), dot(r1, q), dot(r2, q));
}

// The wall's top surface under a lip slab at `x` (D193): its height there, and how it
// rises along x and z; from the four points of its curve (`line0`, `line1`) and the wall's
// top at each (`tops`), at the nearest point of the curve, so every slab of a wall lies on
// the one surface: level on a plateau, falling with a ramp's side.
fn slab_surface(x: vec2f, line0: vec4f, line1: vec4f, tops: vec4f) -> vec3f {
    let p = array<vec2f, 4>(line0.xy, line0.zw, line1.xy, line1.zw);
    let h = array<f32, 4>(tops.x, tops.y, tops.z, tops.w);
    var best = 1e9;
    var out = vec3f(h[0], 0.0, 0.0);
    for (var k = 0; k < 3; k++) {
        let ab = p[k + 1] - p[k];
        let len2 = max(dot(ab, ab), 1e-6);
        let raw = dot(x - p[k], ab) / len2;
        let t = clamp(raw, 0.0, 1.0);
        let d = length(x - (p[k] + ab * t));
        if (d < best) {
            best = d;
            let rise = ab * ((h[k + 1] - h[k]) / len2);
            // Past the first or last point the surface goes on as it falls there (a ramp's
            // foot keeps falling past its last point).
            let along = select(t, raw, (k == 0 && raw < 0.0) || (k == 2 && raw > 1.0));
            out = vec3f(mix(h[k], h[k + 1], along), rise.x, rise.y);
        }
    }
    return out;
}

// Where a rock kit's lip slab's vertex stands (D193; `params.w`, its fade, is set only for
// slabs), and whether it was planed: the upper half of the model lies flat on the wall's
// top `top` wherever it stood above it; the lower half keeps under that top, so the slab's
// underside never comes up into its top where the wall's top turns (a ramp's head or foot).
fn slab_planed(position: vec3f, height: f32, top: f32, params: vec4f) -> vec2f {
    if (params.w <= 0.0) {
        return vec2f(height, 0.0);
    }
    if (position.y * params.y > 0.5 * params.x) {
        return vec2f(min(height, top), select(0.0, 1.0, height > top));
    }
    return vec2f(min(height, top - SLAB_UNDER), 0.0);
}

// Metres a lip slab's underside keeps under the wall's top.
const SLAB_UNDER: f32 = 0.06;

@vertex
fn vs_rock(
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) tint: vec3f,
    @location(3) uv: vec2f,
    @location(4) r0: vec4f,
    @location(5) r1: vec4f,
    @location(6) r2: vec4f,
    @location(7) params: vec4f,
    @location(8) layers: u32,
    @location(9) line0: vec4f,
    @location(10) line1: vec4f,
    @location(11) reach: vec4f,
    @location(12) tops: vec4f,
) -> RockOut {
    var out: RockOut;
    var world = rock_place(position, r0, r1, r2);
    // A rock kit's lip slab (D193; `params.w`, its fade, set only for slabs) is planed just
    // under the wall's top: whatever of any model stands above lies flat there, facing up, so
    // the terrain is the ground up to its edge and the slab's top runs on past it.
    let surface = slab_surface(world.xz, line0, line1, tops);
    let laid = slab_planed(position, world.y, surface.x, params);
    world.y = laid.x;
    let planed = laid.y > 0.5;
    // Normals by the transform's cofactors (its inverse transpose, up to scale), turned
    // back where it turns the model inside out.
    let a = vec3f(r0.x, r1.x, r2.x);
    let b = vec3f(r0.y, r1.y, r2.y);
    let c = vec3f(r0.z, r1.z, r2.z);
    let side = select(1.0, -1.0, dot(a, cross(b, c)) < 0.0);
    out.world = world;
    out.normal = normalize(cross(b, c) * normal.x + cross(c, a) * normal.y + cross(a, b) * normal.z) * side;
    if (planed) {
        // The wall's top surface: level, or falling with a ramp's side.
        out.normal = normalize(vec3f(-surface.y, 1.0, -surface.z));
    }
    out.below = params.x - position.y * params.y;
    out.tint = tint;
    out.uv = uv;
    out.rough = params.z;
    out.layers = layers;
    out.line0 = line0;
    out.line1 = line1;
    out.reach = reach;
    out.fade = params.w;
    out.clip = frame.view_proj * vec4f(world, 1.0);
    return out;
}

struct RockShadowOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) @interpolate(flat) line0: vec4f,
    @location(2) @interpolate(flat) line1: vec4f,
    @location(3) @interpolate(flat) reach: vec4f,
    @location(4) @interpolate(flat) fade: f32,
}

@vertex
fn vs_rock_shadow(
    @location(0) position: vec3f,
    @location(4) r0: vec4f,
    @location(5) r1: vec4f,
    @location(6) r2: vec4f,
    @location(7) params: vec4f,
    @location(9) line0: vec4f,
    @location(10) line1: vec4f,
    @location(11) reach: vec4f,
    @location(12) tops: vec4f,
) -> RockShadowOut {
    var world = rock_place(position, r0, r1, r2);
    let top = slab_surface(world.xz, line0, line1, tops).x;
    world.y = slab_planed(position, world.y, top, params).x;
    var out: RockShadowOut;
    out.clip = frame.view_proj * vec4f(world, 1.0);
    out.world = world;
    out.line0 = line0;
    out.line1 = line1;
    out.reach = reach;
    out.fade = params.w;
    return out;
}

// A lip slab casts a shadow only where it reaches out past the wall's edge, over the drop:
// lying on the ground behind it, it would only shade itself and its neighbours.
@fragment
fn fs_rock_shadow(in: RockShadowOut) {
    if (in.fade > 0.0 && slab_cover(in.line0, in.line1, in.reach, in.fade, in.world).y < 0.0) {
        discard;
    }
    // Nor does a face rock from behind its wall's line.
    if (in.fade == 0.0 && face_hidden(in.line0, in.line1, in.world)) {
        discard;
    }
}

// A rock kit's rock. A rock with baked textures is shaded from them as scenery rock is
// (`lib/material.wgsl`): base colour, normal map in the frame its coordinates span, the
// occlusion and roughness image. A rock without is its own colour with the kit's rock
// texture as grain, mapped by world height and triplanar across. The rock's own surface
// (before the ground's paint over a lip slab), with what its shading goes on to need.
struct RockSurface {
    surface: Surface,
    detail: f32,
    inside: f32,
    dx: vec3f,
    dy: vec3f,
}

fn rock_surface(in: RockOut, facing: bool) -> RockSurface {
    let world = in.world;
    // A mirrored instance's triangles face the other way round.
    let front = facing != ((in.layers & ROCK_FLIPPED) != 0u);
    // An open shell's inside, seen through its open edge, shades as the side facing us.
    let geo = select(-1.0, 1.0, front) * normalize(in.normal);
    // Every derivative up here: which path a piece takes is not uniform over the screen.
    let dx = dpdx(world);
    let dy = dpdy(world);
    let uv_dx = dpdx(in.uv);
    let uv_dy = dpdy(in.uv);
    // An inside is a hollow: dark, as a crevice would be.
    let inside = select(0.35, 1.0, front);
    var surface: Surface;
    surface.position = world;
    surface.roughness = in.rough;
    surface.metalness = 0.0;
    surface.backside = 0.0;
    surface.specular = 1.0;
    surface.model = LIGHT_STANDARD;
    // The rock's own detail (its texture against its mean), which shows through the colours
    // laid over its top.
    var detail = 1.0;
    if ((in.layers & ROCK_TEXTURED) != 0u) {
        let texel = textureSampleGrad(albedo_tiles, tile_sampler, in.uv, in.layers & 0xffu, uv_dx, uv_dy).rgb;
        // Against its neighbourhood (a mip level of some 32 texels), not the whole image,
        // whose empty margins would darken the mean and light every top.
        let mean = textureSampleLevel(albedo_tiles, tile_sampler, in.uv, in.layers & 0xffu, 5.0).rgb;
        let luma = vec3f(0.2126, 0.7152, 0.0722);
        detail = clamp(dot(texel, luma) / max(dot(mean, luma), 0.01), 0.6, 1.4);
        var n = geo;
        if ((in.layers & ROCK_NORMAL) != 0u) {
            let normal_map = textureSampleGrad(normal_tiles, tile_sampler, in.uv, (in.layers >> 8u) & 0xffu, uv_dx, uv_dy).xyz * 2.0 - 1.0;
            // The cotangent frame of `shade_material`: red along −t, green along b.
            let dp2perp = cross(dy, geo);
            let dp1perp = cross(geo, dx);
            let t = dp2perp * uv_dx.x + dp1perp * uv_dy.x;
            let b = dp2perp * uv_dx.y + dp1perp * uv_dy.y;
            let inv = inverseSqrt(max(max(dot(t, t), dot(b, b)), 1e-12));
            n = normalize(mat3x3f(-t * inv, b * inv, geo) * normal_map);
        }
        var occlusion = 1.0;
        if ((in.layers & (ROCK_OCCLUSION | ROCK_ROUGHNESS)) != 0u) {
            let orm = textureSampleGrad(occlusion_tiles, tile_sampler, in.uv, (in.layers >> 16u) & 0xffu, uv_dx, uv_dy);
            if ((in.layers & ROCK_OCCLUSION) != 0u) {
                occlusion = orm.r;
            }
            if ((in.layers & ROCK_ROUGHNESS) != 0u) {
                surface.roughness = in.rough * orm.g;
            }
        }
        surface.normal = n;
        surface.albedo = rock_grade(in.tint * texel) * inside;
        surface.occlusion = occlusion * inside;
    } else {
        let side = select(vec2f(-1.0), vec2f(1.0), geo.xz >= vec2f(0.0));
        let blend_x = smoothstep(0.3, 0.7, abs(geo.x) / max(abs(geo.x) + abs(geo.z), 0.0001));
        let blend_y = smoothstep(0.55, 0.9, abs(geo.y));
        let across = rock.params.x;
        let band = rock.params.y;
        let uv_x = vec2f(-world.z * side.x * across, -world.y * band);
        let uv_z = vec2f(world.x * side.y * across, -world.y * band);
        let uv_y = world.xz * across;
        let dx_x = vec2f(-dx.z * side.x * across, -dx.y * band);
        let dy_x = vec2f(-dy.z * side.x * across, -dy.y * band);
        let dx_z = vec2f(dx.x * side.y * across, -dx.y * band);
        let dy_z = vec2f(dy.x * side.y * across, -dy.y * band);
        let ax = rock.tiles.x;
        let a_x = sample_tile(ax, 0u, uv_x, dx_x, dy_x);
        let a_z = sample_tile(ax, 0u, uv_z, dx_z, dy_z);
        let a_y = sample_tile(ax, 0u, uv_y, dx.xz * across, dy.xz * across);
        var n_x = vec3f(0.0, 0.0, 1.0);
        var n_z = vec3f(0.0, 0.0, 1.0);
        if (rock.tiles.y != NONE) {
            n_x = sample_tile(rock.tiles.y, 1u, uv_x, dx_x, dy_x).xyz * 2.0 - 1.0;
            n_z = sample_tile(rock.tiles.y, 1u, uv_z, dx_z, dy_z).xyz * 2.0 - 1.0;
        }
        // The rock is the pieces' own colour (albedo × baked occlusion, COLOR_0): shape
        // and shadow carry it. The rock texture adds only a fine, low-contrast grain
        // around its mean, and the height a faint, wide drift of colour; no bands. Pieces
        // without colour take the texture as it is.
        let texture = mix(mix(a_z, a_x, blend_x), a_y, blend_y).rgb;
        var albedo = texture;
        if (rock.tiles.w == 1u) {
            let mean = sample_tile(ax, 0u, uv_z, vec2f(64.0), vec2f(64.0)).rgb;
            let grain = dot(texture, vec3f(0.2126, 0.7152, 0.0722)) / max(dot(mean, vec3f(0.2126, 0.7152, 0.0722)), 0.01);
            let drift = 1.0 + 0.05 * sin(world.y * 0.35 + noise2(world.xz * 0.05) * 3.0);
            albedo = in.tint * mix(1.0, clamp(grain, 0.5, 1.6), 0.22) * drift;
        }
        // The images' across and up on each plane, added to the model's own normal.
        let on_x = vec3f(0.0, n_x.y, -n_x.x * side.x);
        let on_z = vec3f(n_z.x * side.y, n_z.y, 0.0);
        // Faint: the rock's grain, not its texture's bands.
        let n = normalize(geo + mix(on_z, on_x, blend_x) * (1.0 - blend_y) * select(0.5, 0.15, rock.tiles.w == 1u));
        // High and low read apart: the rock darkens down the drop, lit at the top.
        // Ledges facing up catch the light: warmer and brighter than the faces under them.
        let fall = mix(1.0, 0.72, smoothstep(0.6, 8.0, in.below)) * mix(1.0, 1.25, smoothstep(0.35, 0.8, geo.y));
        surface.normal = n;
        surface.albedo = rock_grade(albedo) * fall * inside;
        surface.occlusion = inside;
    }
    return RockSurface(surface, detail, inside, dx, dy);
}

// How much of a lip slab is the ground at `world` (D193): all of it on the ground's side of
// its line (the wall's curve, four points of it, moved out by `reach` there, back where it
// is negative), none past it, across `fade` metres centred on it.
// And how far past the wall's curve itself `world` lies (negative behind it, over the
// plateau's own ground).
fn slab_cover(line0: vec4f, line1: vec4f, reach: vec4f, fade: f32, world: vec3f) -> vec2f {
    let p = array<vec2f, 4>(line0.xy, line0.zw, line1.xy, line1.zw);
    let r = array<f32, 4>(reach.x, reach.y, reach.z, reach.w);
    let x = world.xz;
    var best = 1e9;
    var past = 0.0;
    var line = 0.0;
    for (var k = 0; k < 3; k++) {
        let ab = p[k + 1] - p[k];
        let t = clamp(dot(x - p[k], ab) / max(dot(ab, ab), 1e-6), 0.0, 1.0);
        let q = p[k] + ab * t;
        let d = length(x - q);
        if (d < best) {
            best = d;
            let n = normalize(vec2f(-ab.y, ab.x) + vec2f(1e-7, 0.0));
            line = select(-d, d, dot(x - q, n) >= 0.0);
            past = line - mix(r[k], r[k + 1], t);
        }
    }
    let half = max(fade, 0.01) * 0.5;
    return vec2f(1.0 - smoothstep(-half, half, past), line);
}

// Where a lip slab's top reads the ground's paint at `world`: the place itself on the
// plateau's side, and from past `SLAB_PAINT` metres behind its wall's line (the four points
// it carries) wherever it lies further out, straight back across the line.
fn slab_paint_at(line0: vec4f, line1: vec4f, world: vec3f) -> vec2f {
    let p = array<vec2f, 4>(line0.xy, line0.zw, line1.xy, line1.zw);
    let x = world.xz;
    var best = 1e9;
    var at = x;
    for (var k = 0; k < 3; k++) {
        let ab = p[k + 1] - p[k];
        let t = clamp(dot(x - p[k], ab) / max(dot(ab, ab), 1e-6), 0.0, 1.0);
        let q = p[k] + ab * t;
        let d = length(x - q);
        if (d < best) {
            best = d;
            let n = normalize(vec2f(-ab.y, ab.x) + vec2f(1e-7, 0.0));
            let line = select(-d, d, dot(x - q, n) >= 0.0);
            at = select(x, q - n * SLAB_PAINT, line > -SLAB_PAINT);
        }
    }
    return at;
}

// Metres behind its wall's line from which a lip slab's top reads the ground's paint.
const SLAB_PAINT: f32 = 0.6;

// Whether a rock kit's face rock is left out at `world` (D193): behind its wall's line (the
// four points it carries, when it carries any), on the ground's side, where it lies under
// the ground, so nothing of it ever shows through the plateau or a ramp.
fn face_hidden(line0: vec4f, line1: vec4f, world: vec3f) -> bool {
    if (distance(line0.xy, line1.zw) < 1e-3) {
        return false;
    }
    return slab_cover(line0, line1, vec4f(0.0), 1.0, world).y < -FACE_BEHIND;
}

// Metres behind its wall's line from which a face rock is left out.
const FACE_BEHIND: f32 = 0.05;

// Whether a lip slab is left out at `cover` (`slab_cover`): wholly the ground, over the
// plateau's own ground (past the wall's edge it is drawn, as the ground, over the drop).
fn slab_hidden(cover: vec2f) -> bool {
    return cover.x >= SLAB_HIDDEN && cover.y < -SLAB_EDGE;
}

// Where a lip slab is this much the ground it is not drawn: the ground under it shows.
const SLAB_HIDDEN: f32 = 0.995;
// Metres behind the wall's curve from which a lip slab may be left out (the wall's top
// reaches its edge there).
const SLAB_EDGE: f32 = 0.15;

@fragment
fn fs_rock(in: RockOut, @builtin(front_facing) facing: bool) -> SceneOut {
    let world = in.world;
    let own = rock_surface(in, facing);
    var surface = own.surface;
    let detail = own.detail;
    let inside = own.inside;
    let dx = own.dx;
    let dy = own.dy;
    var up = smoothstep(ROCK_UP.x, ROCK_UP.y, surface.normal.y);
    let view = normalize(frame.eye.xyz - world);
    if (rock.tiles.z == 2u && face_hidden(in.line0, in.line1, world)) {
        discard;
    }
    if (terrain.under.z != 0u) {
        // The debug mesh view: lip slabs red (where they are drawn), the rest blue.
        let slab_view = rock.tiles.z == 1u;
        if (slab_view && slab_hidden(slab_cover(in.line0, in.line1, in.reach, in.fade, world))) {
            discard;
        }
        surface.albedo = select(vec3f(0.2, 0.3, 0.9), vec3f(0.9, 0.2, 0.15), slab_view);
        return scene_out(vec4f(surface_light(surface, view, in.clip.xy), 1.0), world);
    }
    // Face rocks and rubble (D193, `RockTops::Bare`) keep their own stone.
    if (rock.tiles.z == 2u) {
        return scene_out(vec4f(surface_light(surface, view, in.clip.xy), 1.0), world);
    }
    // A lip slab (`RockTops::Ground`) is the ground up to its ground's line (the wall's
    // curve, out or back by the lip's jut), fading to its own stone across `fade` metres
    // centred on it, colour only, the rock's own shape, maps and light kept under it (D144).
    // On the ground's side all of a slab is the ground, its rounded rims too, so no outline
    // shows.
    let cover = slab_cover(in.line0, in.line1, in.reach, in.fade, world);
    if (slab_hidden(cover)) {
        discard;
    }
    let reach = cover.x;
    up = max(up, reach);
    if (up <= 0.0) {
        return scene_out(vec4f(surface_light(surface, view, in.clip.xy), 1.0), world);
    }
    // Its top reads the ground as the ground beside it does, past its wall's line from the
    // plateau (never the bank's sand or the waterbed below the drop), lit as the ground
    // under it (a ramp's side pitched as the ramp).
    let at = slab_paint_at(in.line0, in.line1, world);
    let base = terrain_normal(world.xz);
    let g = ground_at(world, at, base, dx.xz, dy.xz, dx.y, dy.y);
    let paint = up * reach;
    surface.albedo = mix(surface.albedo, g.ar.rgb * detail * inside, paint);
    surface.roughness = mix(surface.roughness, g.ar.a, paint);
    // Its top is lit as the ground itself, none of its own tilt, relief or baked hollows
    // kept where the ground covers it.
    var ground = surface;
    let tangent = 2.0 * (g.nh.rgb - 0.50196) * vec3f(1.0, 1.0, 0.55);
    let ground_normal = normalize(ground_basis(base) * tangent);
    ground.normal = normalize(mix(surface.normal, ground_normal, paint));
    ground.metalness = g.om.y * paint;
    ground.occlusion = mix(surface.occlusion, g.om.x, paint);
    ground.specular = mix(1.0, 1.0 - g.painted, paint);
    ground.model = LIGHT_STANDARD;
    var color = surface_light(ground, view, in.clip.xy);
    if (up < 1.0) {
        color = mix(surface_light(surface, view, in.clip.xy), color, up);
    }
    return scene_out(vec4f(color, 1.0), world);
}

// Into the occlusion prepass (occlusion.rs): the rock's own normal and the view depth.
// A lip slab on the ground's side is the ground there: not drawn, or flat, so no rim shows.
@fragment
fn fs_rock_occlusion(in: RockOut, @builtin(front_facing) facing: bool) -> OcclusionOut {
    var normal = rock_surface(in, facing).surface.normal;
    if (rock.tiles.z == 2u && face_hidden(in.line0, in.line1, in.world)) {
        discard;
    }
    if (rock.tiles.z == 1u) {
        let cover = slab_cover(in.line0, in.line1, in.reach, in.fade, in.world);
        if (slab_hidden(cover)) {
            discard;
        }
        normal = normalize(mix(normal, vec3f(0.0, 1.0, 0.0), cover.x));
    }
    return occlusion_out(normal, in.world);
}
