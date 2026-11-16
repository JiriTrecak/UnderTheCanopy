// A map's dressing (dressing.rs): the walls (D125), one texture from each wall's top to its
// foot, tiled along it, lit like scenery and frosted with the biome.

struct CliffInfo {
    // 1 / tile, roughness, has normal map, frost share
    params: vec4f,
}

// --- Cliffs ---------------------------------------------------------------------------

@group(1) @binding(0) var<uniform> cliff: CliffInfo;
@group(1) @binding(1) var cliff_albedo: texture_2d<f32>;
@group(1) @binding(2) var cliff_normal: texture_2d<f32>;
@group(1) @binding(3) var cliff_sampler: sampler;

struct CliffOut {
    // invariant: the occlusion prepass and the forward pass place it exactly alike
    @builtin(position) @invariant clip: vec4f,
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

// Into the occlusion prepass (occlusion.rs): `fs_cliff`'s normal and the view depth.
@fragment
fn fs_cliff_occlusion(in: CliffOut) -> OcclusionOut {
    var n = normalize(in.normal);
    if (cliff.params.z > 0.5) {
        let scale = cliff.params.x * 3.0 / max(in.wall.y, 0.5);
        let side = select(vec2f(-1.0), vec2f(1.0), n.xz >= vec2f(0.0));
        let blend_x = smoothstep(0.3, 0.7, abs(n.x) / max(abs(n.x) + abs(n.z), 0.0001));
        let v = clamp(in.wall.x, 0.004, 0.996);
        let uv_x = vec2f(-in.world.z * side.x * scale, v);
        let uv_z = vec2f(in.world.x * side.y * scale, v);
        let nx = textureSample(cliff_normal, cliff_sampler, uv_x).xyz * 2.0 - 1.0;
        let nz = textureSample(cliff_normal, cliff_sampler, uv_z).xyz * 2.0 - 1.0;
        let on_x = vec3f(nx.z * side.x, nx.y, -nx.x * side.x);
        let on_z = vec3f(nz.x * side.y, nz.y, nz.z * side.y);
        n = normalize(mix(on_z, on_x, blend_x));
    }
    return occlusion_out(n, in.world);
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
