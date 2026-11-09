// A map's dressing (dressing.rs): the walls (D125), one texture from each wall's top to its
// foot, tiled along it, lit like scenery and frosted with the biome; and decals, flat cut-outs on the
// ground (tilted on sculpted slopes), lit with the ground's normal, faded under ice. Decal sheets carry their own frost.

struct CliffInfo {
    // 1 / tile, roughness, has normal map, frost share
    params: vec4f,
}

struct DecalInfo {
    // cells, 1 / cells, 0, 0
    params: vec4f,
}

struct Decal {
    position: vec3f,
    yaw: f32,
    size: f32,
    cell: f32,
    under: f32,
    // How much rime lies on it (0–1).
    frost: f32,
    tint: vec4f,
    // The ground's rise along x and z under it (sculpted slopes), and padding.
    slope: vec2f,
    pad: vec2f,
}

// --- Cliffs ---------------------------------------------------------------------------

@group(1) @binding(0) var<uniform> cliff: CliffInfo;
@group(1) @binding(1) var cliff_albedo: texture_2d<f32>;
@group(1) @binding(2) var cliff_normal: texture_2d<f32>;
@group(1) @binding(3) var cliff_sampler: sampler;

struct CliffOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) occlusion: f32,
    @location(3) wall: vec2f,
}

@vertex
fn vs_cliff(
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) occlusion: f32,
    @location(3) wall: vec2f,
) -> CliffOut {
    var out: CliffOut;
    out.world = position;
    out.normal = normal;
    out.occlusion = occlusion;
    out.wall = wall;
    out.clip = frame.view_proj * vec4f(position, 1.0);
    return out;
}

@vertex
fn vs_cliff_shadow(
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) occlusion: f32,
    @location(3) wall: vec2f,
) -> @builtin(position) vec4f {
    return frame.view_proj * vec4f(position, 1.0);
}

@fragment
fn fs_cliff(in: CliffOut) -> SceneOut {
    var n = normalize(in.normal);
    // Across: the wall's face projected on the two vertical planes it faces most (so
    // walls meeting at any angle join), the texture as wide as `tile` metres per 3 m of
    // drop; down: once from the wall's top (v 0) to its foot (v 1), held below it.
    let scale = cliff.params.x * 3.0 / max(in.wall.y, 0.5);
    let side = select(vec2f(-1.0), vec2f(1.0), n.xz >= vec2f(0.0));
    let blend_x = smoothstep(0.3, 0.7, abs(n.x) / max(abs(n.x) + abs(n.z), 0.0001));
    let v = clamp(in.wall.x, 0.004, 0.996);
    let uv_x = vec2f(-in.world.z * side.x * scale, v);
    let uv_z = vec2f(in.world.x * side.y * scale, v);
    let albedo = mix(
        textureSample(cliff_albedo, cliff_sampler, uv_z),
        textureSample(cliff_albedo, cliff_sampler, uv_x),
        blend_x,
    );
    if (cliff.params.z > 0.5) {
        // Tangent space on each plane: across it, up the wall (the image's up), out of it.
        let nx = textureSample(cliff_normal, cliff_sampler, uv_x).xyz * 2.0 - 1.0;
        let nz = textureSample(cliff_normal, cliff_sampler, uv_z).xyz * 2.0 - 1.0;
        let on_x = vec3f(nx.z * side.x, nx.y, -nx.x * side.x);
        let on_z = vec3f(nz.x * side.y, nz.y, nz.z * side.y);
        n = normalize(mix(on_z, on_x, blend_x));
    }
    var surface: Surface;
    surface.position = in.world;
    surface.normal = n;
    // Grooves between stones are dark in both the albedo and the bounce they get.
    surface.albedo = frosted(albedo.rgb, n, in.world, frost_amount() * cliff.params.w) * mix(0.35, 1.0, in.occlusion);
    surface.roughness = cliff.params.y;
    surface.metalness = 0.0;
    surface.occlusion = in.occlusion;
    surface.backside = 0.0;
    surface.specular = 1.0;
    surface.model = LIGHT_STANDARD;
    let color = surface_light(surface, normalize(frame.eye.xyz - in.world), in.clip.xy);
    return scene_out(vec4f(color, 1.0), in.world);
}

// --- Decals ---------------------------------------------------------------------------

@group(1) @binding(0) var<uniform> decal_info: DecalInfo;
@group(1) @binding(1) var<storage, read> decals: array<Decal>;
@group(1) @binding(2) var decal_atlas: texture_2d<f32>;
@group(1) @binding(3) var decal_sampler: sampler;

struct DecalOut {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) uv: vec2f,
    @location(2) @interpolate(flat) index: u32,
}

@vertex
fn vs_decal(@builtin(vertex_index) vertex: u32, @builtin(instance_index) index: u32) -> DecalOut {
    let corners = array<vec2f, 6>(
        vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0),
        vec2f(-1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0),
    );
    let d = decals[index];
    let c = corners[vertex];
    let s = sin(d.yaw);
    let k = cos(d.yaw);
    let local = vec2f(c.x * k - c.y * s, c.x * s + c.y * k) * d.size * 0.5;
    var out: DecalOut;
    out.world = d.position + vec3f(local.x, 0.03 + dot(d.slope, local), local.y);
    out.clip = frame.view_proj * vec4f(out.world, 1.0);
    let cells = decal_info.params.x;
    let cell = vec2f(d.cell % cells, floor(d.cell / cells));
    out.uv = (cell + c * vec2f(0.5, -0.5) + 0.5) * decal_info.params.y;
    out.index = index;
    return out;
}

@fragment
fn fs_decal(in: DecalOut) -> SceneOut {
    let d = decals[in.index];
    let up = normalize(vec3f(-d.slope.x, 1.0, -d.slope.y));
    let texel = textureSample(decal_atlas, decal_sampler, in.uv);
    if (texel.a < 0.02) {
        discard;
    }
    // The atlas is premultiplied; under ice the cut-out sinks towards the ice's colour.
    var albedo = texel.rgb / max(texel.a, 0.001) * d.tint.rgb;
    let grey = dot(albedo, vec3f(0.2126, 0.7152, 0.0722));
    albedo = mix(albedo, vec3f(grey) * vec3f(0.75, 0.9, 1.0), d.under * 0.4);
    var surface: Surface;
    surface.position = in.world;
    surface.normal = up;
    surface.albedo = frosted(albedo, up, in.world, d.frost);
    surface.roughness = mix(0.8, 0.2, d.under);
    surface.metalness = 0.0;
    surface.occlusion = 1.0;
    surface.backside = 0.0;
    surface.specular = 1.0;
    surface.model = LIGHT_STANDARD;
    let color = surface_light(surface, normalize(frame.eye.xyz - in.world), in.clip.xy);
    let alpha = texel.a * (1.0 - d.under * 0.45);
    return scene_out_premultiplied(vec4f(color * alpha, alpha), in.world);
}
