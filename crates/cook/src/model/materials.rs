//! A model's materials: the glTF material, the asset's overrides (`capabilities.materials`)
//! and the material extras of the old game's conventions turned into a [`Material`], and
//! the textures each samples requested from the texture cache.

use super::{
    ModelSource, TextureRequest,
    scene::{Level, Prim, extras},
};
use crate::{
    diag::Diagnostics,
    texture::{AlphaPolicy, ColorSpace, Encoding, Select, TextureParams},
};
use canopy_assets::{
    ActiveGlow, AlphaMode, Material, MaterialModel, MaterialTextures, Pulse, TeamColor, VertexColor,
};
use canopy_content::assets::models::{self, TextureSlots};
use serde::Deserialize;
use serde_json::Value;

/// The material name the old game recolours when no capability lists slots.
const LEGACY_TEAM_SLOT: &str = "TC_TeamColor";

/// Extras of shading paths the native renderer drops; ignored without a warning.
const RETIRED_EXTRAS: &[&str] = &[
    "referenceEnvironment",
    "sourceShader",
    "sourceShaderAttributes",
    "resinShimmer",
    "underlay",
    "shadingTexture",
];

/// The material extras the cooker reads (the old game's material conventions).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct MaterialExtras {
    /// `baseColorAlpha`: the base colour's alpha holds the player-colour mask.
    team_color_mask: Option<String>,
    team_color_source_max: Option<f64>,
    team_color_default: Option<[f32; 3]>,
    no_shadow: bool,
    foliage: bool,
    backside_lighting: Option<f64>,
    subsurface: Option<Vec<f64>>,
    subsurface_tint: Option<f64>,
    dithered_opacity: bool,
    /// Layered rock: eight rows of four numbers.
    rock: Option<Vec<f64>>,
    painted: bool,
    /// `tint` (the default) or anything else for occlusion.
    vertex_color_usage: Option<String>,
    crown_normal: Option<f64>,
    snow_surface: bool,
    active_glow: Option<GlowExtras>,
    /// `additive` or `modulate`: what glTF's `alphaMode` cannot say.
    blend: Option<String>,
    /// Keys the cooker does not read.
    #[serde(flatten)]
    other: serde_json::Map<String, Value>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct GlowExtras {
    pulse: f64,
    flow: f64,
}

impl MaterialExtras {
    /// The extras of material `m`; unknown keys are reported, malformed ones fail the cook.
    fn of(m: &gltf::Material, what: &str, diags: &mut Diagnostics) -> Self {
        let raw = extras(m.extras());
        if !raw.is_object() {
            return Self::default();
        }
        let read: Self = match serde_json::from_value(raw) {
            Ok(read) => read,
            Err(e) => {
                diags.error(format!("{what}: extras: {e}"));
                return Self::default();
            }
        };
        for key in read.other.keys() {
            if !RETIRED_EXTRAS.contains(&key.as_str()) {
                diags.warn(format!("{what}: unknown extras key {key:?} ignored"));
            }
        }
        read
    }
}

/// The drawn materials (those a primitive of the model or its levels uses), in glTF
/// order, each with its glTF index (`None` for primitives without one), and the textures
/// they sample.
pub(super) fn cook_used(
    source: &ModelSource,
    document: &gltf::Document,
    blob: &[u8],
    prims: &[Prim],
    levels: &[Level],
    skinned: bool,
    diags: &mut Diagnostics,
) -> (Vec<(Option<usize>, Material)>, Vec<TextureRequest>) {
    let team = team_slots(source, document, skinned, diags);
    let all = || prims.iter().chain(levels.iter().flat_map(|l| &l.prims));
    let mut used: Vec<Option<usize>> = all().map(|p| p.material).collect();
    used.sort();
    used.dedup();
    if let Some(published) = source.published
        && published.geometry.first().is_some_and(|g| g == source.name)
    {
        for binding in &published.textures {
            if let Some(name) = &binding.material
                && !document.materials().any(|m| m.name() == Some(name))
            {
                diags.error(format!(
                    "textures bind material {name:?}, which the geometry does not have"
                ));
            }
        }
    }
    let mut textures = Vec::new();
    let mut materials = Vec::new();
    for &index in &used {
        let has_colors = all().any(|p| p.material == index && p.colors.is_some());
        let material = match index {
            Some(i) => {
                let gltf = document.materials().nth(i).expect("material index");
                let context = MaterialContext {
                    source,
                    blob,
                    index: i,
                    has_colors,
                    skinned,
                    team: &team,
                };
                cook_material(&context, &gltf, &mut textures, diags)
            }
            None => default_material(skinned, has_colors),
        };
        materials.push((index, material));
    }
    for o in source
        .capabilities()
        .and_then(|c| c.materials.as_ref())
        .into_iter()
        .flatten()
    {
        if !materials.iter().any(|(_, m)| m.name == o.material) {
            diags.error(format!(
                "capabilities.materials names {:?}, which no drawn material is",
                o.material
            ));
        }
    }
    (materials, textures)
}

/// Material names that take the player colour.
fn team_slots(
    source: &ModelSource,
    document: &gltf::Document,
    skinned: bool,
    diags: &mut Diagnostics,
) -> Vec<String> {
    let names: Vec<&str> = document.materials().filter_map(|m| m.name()).collect();
    let capability = source.capabilities().and_then(|c| c.team_color.as_ref());
    match capability {
        Some(team) => {
            let found: Vec<String> = team
                .slots
                .iter()
                .filter(|slot| {
                    let present = names.contains(&slot.as_str());
                    if !present {
                        diags.warn(format!(
                            "team colour slot {slot} is not a material of the model"
                        ));
                    }
                    present
                })
                .cloned()
                .collect();
            if found.is_empty() {
                diags.error("declares team colour but no material can take it");
            }
            found
        }
        None => {
            if names.contains(&LEGACY_TEAM_SLOT) {
                diags.warn(format!(
                    "material {LEGACY_TEAM_SLOT} without a teamColor capability: recoloured by convention"
                ));
                vec![LEGACY_TEAM_SLOT.to_owned()]
            } else {
                let owned = skinned || source.profile == "building";
                if source.faction && owned && source.capabilities().is_some() {
                    diags.warn(
                        "faction unit or building without team colour: owners cannot be told apart",
                    );
                }
                Vec::new()
            }
        }
    }
}

fn default_material(skinned: bool, has_colors: bool) -> Material {
    Material {
        name: "default".into(),
        model: if skinned {
            MaterialModel::Unit
        } else {
            MaterialModel::Prop
        },
        base_color: [1.0; 4],
        emissive: [0.0; 3],
        roughness: 1.0,
        metalness: 1.0,
        specular: 1.0,
        specular_color: [1.0; 3],
        alpha: AlphaMode::Opaque,
        alpha_cutoff: 0.5,
        double_sided: false,
        casts_shadow: true,
        vertex_color: if has_colors {
            VertexColor::Tint
        } else {
            VertexColor::None
        },
        painted: false,
        foliage: false,
        backside_lighting: 0.0,
        subsurface: [0.0; 3],
        subsurface_tint: 0.0,
        dithered: false,
        rock: None,
        crown_normal: 1.0,
        snow_surface: false,
        team_color: None,
        normal_scale: 1.0,
        occlusion_strength: 1.0,
        active: None,
        pulse: None,
        uv_scroll: [0.0; 2],
        textures: MaterialTextures::default(),
    }
}

/// What a material is cooked with besides its glTF material.
struct MaterialContext<'a> {
    source: &'a ModelSource<'a>,
    /// The glb's binary chunk, holding embedded images.
    blob: &'a [u8],
    /// The material's glTF index.
    index: usize,
    /// Whether its primitives carry vertex colours.
    has_colors: bool,
    skinned: bool,
    /// The materials that take the player colour.
    team: &'a [String],
}

/// An image a material samples: the one the glb embeds (texture, `TEXCOORD` set, whether
/// a texture transform is set) and the one the asset binds instead (a kit's).
struct Slot<'a> {
    name: &'static str,
    embedded: Option<(gltf::Texture<'a>, u32, bool)>,
    bound: Option<&'a String>,
    select: Select,
    params: TextureParams,
    /// Whether the material samples it.
    wanted: bool,
    target: fn(&mut MaterialTextures) -> &mut Option<String>,
}

fn cook_material(
    context: &MaterialContext,
    m: &gltf::Material,
    textures: &mut Vec<TextureRequest>,
    diags: &mut Diagnostics,
) -> Material {
    let source = context.source;
    let name = m.name().unwrap_or_default().to_owned();
    let what = format!("material {name:?}");
    let x = MaterialExtras::of(m, &what, diags);
    let pbr = m.pbr_metallic_roughness();
    // The asset's override (capabilities.materials), then the glTF's own: `alphaMode`, and
    // the extras `blend` for what glTF cannot say (additive, modulate).
    let overridden = source
        .capabilities()
        .and_then(|c| c.materials.as_ref())
        .and_then(|list| list.iter().find(|o| o.material == name));
    let mut alpha = match m.alpha_mode() {
        gltf::material::AlphaMode::Opaque => AlphaMode::Opaque,
        gltf::material::AlphaMode::Mask => AlphaMode::Mask,
        gltf::material::AlphaMode::Blend => AlphaMode::Blend,
    };
    match x.blend.as_deref() {
        None => {}
        Some("additive") => alpha = AlphaMode::Additive,
        Some("modulate") => alpha = AlphaMode::Modulate,
        Some("drop") => alpha = AlphaMode::Drop,
        Some(other) => diags.warn(format!(
            "{what}: extras blend {other:?} is not additive, modulate or drop; ignored"
        )),
    }
    if let Some(blend) = overridden.and_then(|o| o.blend) {
        alpha = match blend {
            models::MaterialBlend::Opaque => AlphaMode::Opaque,
            models::MaterialBlend::Cutout => AlphaMode::Mask,
            models::MaterialBlend::Alpha => AlphaMode::Blend,
            models::MaterialBlend::Additive => AlphaMode::Additive,
            models::MaterialBlend::Modulate => AlphaMode::Modulate,
            models::MaterialBlend::Drop => AlphaMode::Drop,
        };
    }
    let alpha_cutoff = overridden
        .and_then(|o| o.alpha_cutoff)
        .map_or(m.alpha_cutoff().unwrap_or(0.5), |c| c as f32);
    let is_team = context.team.contains(&name);
    let mask_in_alpha = x.team_color_mask.as_deref() == Some("baseColorAlpha");
    if mask_in_alpha && !is_team {
        diags.warn(format!(
            "{what}: has a team colour mask but is not a team colour slot"
        ));
    }
    let wants_mask = source
        .capabilities()
        .and_then(|c| c.team_color.as_ref())
        .is_some_and(|t| t.mode == models::TeamColorMode::Mask);
    if is_team && wants_mask && !mask_in_alpha {
        diags.warn(format!(
            "{what}: teamColor mode is mask but the material has no teamColorMask; the whole material takes the colour"
        ));
    }
    let base_factor = pbr.base_color_factor();
    let team_color = is_team.then(|| TeamColor {
        source_max: x.team_color_source_max.unwrap_or(1.0).max(0.001) as f32,
        default: x
            .team_color_default
            .unwrap_or([base_factor[0], base_factor[1], base_factor[2]]),
    });
    let model = if m.unlit() {
        MaterialModel::Effect
    } else if x.foliage {
        MaterialModel::Foliage
    } else if context.skinned {
        MaterialModel::Unit
    } else if source.profile == "building" {
        MaterialModel::Building
    } else {
        MaterialModel::Prop
    };
    let team_mask = is_team && mask_in_alpha;
    let base_alpha = match alpha {
        _ if team_mask => AlphaPolicy::Opaque,
        AlphaMode::Opaque => AlphaPolicy::Opaque,
        AlphaMode::Mask => AlphaPolicy::Cutout(alpha_cutoff),
        AlphaMode::Blend | AlphaMode::Additive | AlphaMode::Modulate | AlphaMode::Drop => {
            AlphaPolicy::Auto
        }
    };
    let slots = slots(m, source.textures_of(&name), base_alpha, team_mask);
    let has_base = slots[0].wanted;
    if has_base && team_mask && alpha != AlphaMode::Opaque {
        diags.warn(format!(
            "{what}: alpha holds the team mask, so the material is drawn opaque"
        ));
    }
    if !has_base && team_mask {
        diags.warn(format!(
            "{what}: teamColorMask without a base colour texture"
        ));
    }
    let mut sampled = MaterialTextures::default();
    for slot in slots.iter().filter(|s| s.wanted) {
        *(slot.target)(&mut sampled) = request(context, slot, &what, textures, diags);
    }
    // Layered rock; its vertex colour is paint, read by the rock shading alone.
    let rock = x.rock.as_ref().and_then(|numbers| {
        if numbers.len() != 32 {
            diags.warn(format!("{what}: extras rock is not 32 numbers; ignored"));
            return None;
        }
        Some(std::array::from_fn(|r| {
            std::array::from_fn(|c| numbers[r * 4 + c] as f32)
        }))
    });
    let vertex_color = match (
        context.has_colors && rock.is_none(),
        x.vertex_color_usage.as_deref(),
    ) {
        (false, _) => VertexColor::None,
        (true, None | Some("tint")) => VertexColor::Tint,
        (true, Some(_)) => VertexColor::Occlusion,
    };
    let emissive_strength = m.emissive_strength().unwrap_or(1.0);
    let specular = m.specular();
    Material {
        name,
        model,
        base_color: team_color.as_ref().map_or(base_factor, |t| {
            [t.default[0], t.default[1], t.default[2], base_factor[3]]
        }),
        emissive: m.emissive_factor().map(|c| c * emissive_strength),
        roughness: pbr.roughness_factor(),
        metalness: pbr.metallic_factor(),
        specular: specular.as_ref().map_or(1.0, |s| s.specular_factor()),
        specular_color: specular
            .as_ref()
            .map_or([1.0; 3], |s| s.specular_color_factor()),
        alpha: if team_mask { AlphaMode::Opaque } else { alpha },
        alpha_cutoff,
        double_sided: overridden
            .and_then(|o| o.double_sided)
            .unwrap_or(m.double_sided())
            || x.foliage,
        casts_shadow: overridden
            .and_then(|o| o.casts_shadow)
            .unwrap_or(!x.no_shadow),
        vertex_color,
        painted: x.painted,
        foliage: x.foliage,
        backside_lighting: x.backside_lighting.unwrap_or(0.0) as f32,
        subsurface: x.subsurface.as_ref().map_or([0.0; 3], |a| {
            std::array::from_fn(|i| a.get(i).copied().unwrap_or(0.0).max(0.0) as f32)
        }),
        subsurface_tint: x.subsurface_tint.unwrap_or(0.0).clamp(0.0, 1.0) as f32,
        dithered: x.dithered_opacity,
        rock,
        crown_normal: x.crown_normal.unwrap_or(1.0).clamp(0.0, 1.0) as f32,
        snow_surface: x.snow_surface,
        team_color,
        normal_scale: m.normal_texture().as_ref().map_or(1.0, |i| i.scale()),
        occlusion_strength: m.occlusion_texture().as_ref().map_or(1.0, |i| i.strength()),
        active: x.active_glow.as_ref().map(|g| ActiveGlow {
            pulse: g.pulse as f32,
            flow: g.flow as f32,
        }),
        pulse: overridden
            .and_then(|o| o.emissive_pulse.as_ref())
            .map(|p| Pulse {
                period: p.period as f32,
                min: p.min as f32,
                max: p.max as f32,
                curve: p
                    .curve
                    .iter()
                    .flatten()
                    .take(models::PULSE_CURVE_MAX)
                    .map(|&v| v as f32)
                    .collect(),
                sync: p.sync.unwrap_or(false),
            }),
        uv_scroll: overridden
            .and_then(|o| o.uv_scroll)
            .map_or([0.0; 2], |s| s.map(|v| v as f32)),
        textures: sampled,
    }
}

/// The images material `m` may sample, in request order: the glb's embedded images, or
/// the images the asset binds in their place (`kit`). The first is the base colour.
fn slots<'a>(
    m: &gltf::Material<'a>,
    kit: Option<&'a TextureSlots>,
    base_alpha: AlphaPolicy,
    team_mask: bool,
) -> [Slot<'a>; 7] {
    let slot = |name,
                embedded: Option<(gltf::Texture<'a>, u32, bool)>,
                bound: Option<&'a String>,
                params,
                target| Slot {
        name,
        wanted: embedded.is_some() || bound.is_some(),
        embedded,
        bound,
        select: Select::Image,
        params,
        target,
    };
    let info =
        |i: gltf::texture::Info<'a>| (i.texture(), i.tex_coord(), i.texture_transform().is_some());
    let linear = TextureParams {
        color: ColorSpace::Linear,
        alpha: AlphaPolicy::Opaque,
        normal_map: false,
        encoding: Encoding::Bc7,
    };
    let pbr = m.pbr_metallic_roughness();
    let base = slot(
        "base",
        pbr.base_color_texture().map(info),
        kit.and_then(|k| k.base_color.as_ref()),
        TextureParams {
            color: ColorSpace::Srgb,
            alpha: base_alpha,
            ..linear
        },
        |t| &mut t.base_color,
    );
    // The base colour's alpha holds the player-colour mask.
    let team = Slot {
        name: "team",
        embedded: base.embedded.clone(),
        bound: base.bound,
        select: Select::Alpha,
        params: TextureParams {
            encoding: Encoding::R8,
            ..linear
        },
        wanted: base.wanted && team_mask,
        target: |t| &mut t.team_mask,
    };
    // The `gltf` crate reads texture transforms of base-colour-style infos only.
    let transform = |extension: Option<&Value>| extension.is_some();
    [
        base,
        team,
        slot(
            "normal",
            m.normal_texture().map(|i| {
                let moved = transform(i.extension_value("KHR_texture_transform"));
                (i.texture(), i.tex_coord(), moved)
            }),
            kit.and_then(|k| k.normal.as_ref()),
            TextureParams {
                normal_map: true,
                ..linear
            },
            |t| &mut t.normal,
        ),
        slot(
            "metallic_roughness",
            pbr.metallic_roughness_texture().map(info),
            kit.and_then(|k| k.metallic_roughness.as_ref()),
            linear,
            |t| &mut t.metallic_roughness,
        ),
        slot(
            "occlusion",
            m.occlusion_texture().map(|i| {
                let moved = transform(i.extension_value("KHR_texture_transform"));
                (i.texture(), i.tex_coord(), moved)
            }),
            kit.and_then(|k| k.occlusion.as_ref()),
            linear,
            |t| &mut t.occlusion,
        ),
        slot(
            "emissive",
            m.emissive_texture().map(info),
            kit.and_then(|k| k.emissive.as_ref()),
            TextureParams {
                color: ColorSpace::Srgb,
                ..linear
            },
            |t| &mut t.emissive,
        ),
        // A layered rock's overlay mask takes the team mask's place; only a binding has one.
        slot(
            "overlay_mask",
            None,
            kit.and_then(|k| k.overlay_mask.as_ref()),
            TextureParams {
                alpha: AlphaPolicy::Data,
                ..linear
            },
            |t| &mut t.team_mask,
        ),
    ]
}

/// Requests `slot`'s image from the texture cache: the bound image when the asset binds
/// one, else the embedded one; its pack entry name.
fn request(
    context: &MaterialContext,
    slot: &Slot,
    what: &str,
    textures: &mut Vec<TextureRequest>,
    diags: &mut Diagnostics,
) -> Option<String> {
    let name = slot.name;
    let bytes = if let Some(image) = slot.bound {
        match context.source.images.get(image) {
            Some(bytes) => bytes.clone(),
            None => {
                diags.error(format!("{what}: {name} image {image} was not read"));
                return None;
            }
        }
    } else {
        let (texture, tex_coord, transform) = slot.embedded.as_ref()?;
        if *tex_coord != 0 {
            diags.warn(format!(
                "{what}: {name} uses TEXCOORD_{tex_coord}; only TEXCOORD_0 is cooked"
            ));
        }
        if *transform {
            diags.warn(format!("{what}: {name} texture transform ignored"));
        }
        match texture.source().source() {
            gltf::image::Source::View { view, .. } => {
                let start = view.offset();
                context.blob.get(start..start + view.length())?.to_vec()
            }
            gltf::image::Source::Uri { uri, .. } => {
                diags.error(format!(
                    "{what}: external image {uri:?}; publication embeds images (or binds a texture asset's)"
                ));
                return None;
            }
        }
    };
    let entry = format!("{}#material{}.{name}", context.source.name, context.index);
    textures.push(TextureRequest {
        name: entry.clone(),
        bytes,
        select: slot.select,
        params: slot.params,
    });
    Some(entry)
}
