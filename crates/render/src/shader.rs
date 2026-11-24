//! The shared WGSL library and shader assembly (renderer §4.3).
//!
//! WGSL has no includes, so a shader is its library modules followed by its own source.
//! Every material uses the same modules: one lighting model, one team-colour formula,
//! one wind, one dither. Nothing patches a shader at runtime.
//!
//! Constants both sides read (audit switches, material and rock flags, overlay shapes,
//! foundation shapes) are defined once in Rust and prepended to every shader by name
//! ([`SHARED`]); structs both sides lay out are checked against naga's layout in a test.

/// A library module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Module {
    /// Group 0: the frame uniform, shadow cascades, samplers, point lights.
    Frame,
    Color,
    Packing,
    Dither,
    Team,
    Wind,
    /// `surface_light` and its parts; needs `Frame` and `Dither`.
    Lighting,
    /// Which of the two model programs a shader is: the standard one or the rock one
    /// (`ROCK_PROGRAM`; `rock_shaded` in the material module says why there are two).
    Program,
    RockProgram,
    /// Cooked model materials (group 1) and `shade_material`; needs everything above.
    Material,
    /// Group 1 of post passes: the view uniform, the resolved linear depth, surface
    /// reconstruction and the full-screen vertex shader.
    View,
    /// Effect graph part records: their quads and their shading (the game's effects and
    /// the editor's node previews).
    Parts,
}

impl Module {
    pub fn source(self) -> &'static str {
        match self {
            Self::Frame => include_str!("../shaders/lib/frame.wgsl"),
            Self::Color => include_str!("../shaders/lib/color.wgsl"),
            Self::Packing => include_str!("../shaders/lib/packing.wgsl"),
            Self::Dither => include_str!("../shaders/lib/dither.wgsl"),
            Self::Team => include_str!("../shaders/lib/team.wgsl"),
            Self::Wind => include_str!("../shaders/lib/wind.wgsl"),
            Self::Lighting => include_str!("../shaders/lib/lighting.wgsl"),
            Self::Program => include_str!("../shaders/lib/program.wgsl"),
            Self::RockProgram => include_str!("../shaders/lib/program_rock.wgsl"),
            Self::Material => include_str!("../shaders/lib/material.wgsl"),
            Self::View => include_str!("../shaders/lib/view.wgsl"),
            Self::Parts => include_str!("../shaders/lib/parts.wgsl"),
        }
    }
}

/// The modules every lit material uses.
pub const LIT: &[Module] = &[
    Module::Frame,
    Module::Color,
    Module::Packing,
    Module::Dither,
    Module::Team,
    Module::Wind,
    Module::Lighting,
];

/// The modules every model pass (statics, actors) uses.
pub const MODEL: &[Module] = &[
    Module::Frame,
    Module::Color,
    Module::Packing,
    Module::Dither,
    Module::Team,
    Module::Wind,
    Module::Lighting,
    Module::Program,
    Module::Material,
];

/// The modules of the model passes' rock program (layered rock sections).
pub const MODEL_ROCK: &[Module] = &[
    Module::Frame,
    Module::Color,
    Module::Packing,
    Module::Dither,
    Module::Team,
    Module::Wind,
    Module::Lighting,
    Module::RockProgram,
    Module::Material,
];

/// The modules of the final pass (the frame for the fog of war, colour helpers, the view).
pub const POST: &[Module] = &[Module::Frame, Module::Color, Module::View];

/// A constant the shaders read by its name.
#[derive(Debug, Clone, Copy)]
enum Shared {
    U32(&'static str, u32),
    F32(&'static str, f32),
}

/// Every constant both Rust and WGSL read, defined in Rust: a renumbered flag or a moved
/// limit cannot leave the GPU reading the old one.
const SHARED: &[Shared] = {
    use crate::{
        audit, material as m,
        terrain::{foundations as f, rocks as r},
        world_ui::{ground as g, overlay as o},
    };
    use Shared::{F32, U32};
    &[
        U32("AUDIT_NO_REFLECTIONS", audit::NO_REFLECTIONS),
        U32("AUDIT_NO_ENVIRONMENT", audit::NO_ENVIRONMENT),
        U32("AUDIT_NO_POINT_LIGHTS", audit::NO_POINT_LIGHTS),
        U32("AUDIT_NO_SPECULAR", audit::NO_SPECULAR),
        U32("AUDIT_NO_OCCLUSION", audit::NO_OCCLUSION),
        U32("AUDIT_SHOW_OCCLUSION", audit::SHOW_OCCLUSION),
        U32("AUDIT_NO_BAKED_LIGHT", audit::NO_BAKED_LIGHT),
        U32("AUDIT_NO_SKY_OCCLUSION", audit::NO_SKY_OCCLUSION),
        U32("AUDIT_SHOW_ALBEDO", audit::SHOW_ALBEDO),
        U32("VERTEX_TINT", m::VERTEX_TINT),
        U32("VERTEX_OCCLUSION", m::VERTEX_OCCLUSION),
        U32("HAS_TEAM", m::FLAG_TEAM),
        U32("HAS_TEAM_MASK", m::FLAG_TEAM_MASK),
        U32("FOLIAGE", m::FLAG_FOLIAGE),
        U32("DOUBLE_SIDED", m::FLAG_DOUBLE_SIDED),
        U32("HAS_NORMAL_MAP", m::FLAG_NORMAL_MAP),
        U32("HAS_OCCLUSION_MAP", m::FLAG_OCCLUSION_MAP),
        U32("PAINTED", m::FLAG_PAINTED),
        U32("ALPHA_MASK", m::FLAG_ALPHA_MASK),
        U32("ALPHA_BLEND", m::FLAG_ALPHA_BLEND),
        U32("ACTIVE", m::FLAG_ACTIVE),
        U32("ADDITIVE", m::FLAG_ADDITIVE),
        U32("MODULATE", m::FLAG_MODULATE),
        U32("ROCK", m::FLAG_ROCK),
        U32("ROCK_TEXTURED", r::TEXTURED),
        U32("ROCK_NORMAL", r::HAS_NORMAL),
        U32("ROCK_OCCLUSION", r::HAS_OCCLUSION),
        U32("ROCK_ROUGHNESS", r::HAS_ROUGHNESS),
        U32("ROCK_FLIPPED", r::FLIPPED),
        U32("O_SOLID", o::SOLID),
        U32("O_BOX", o::BOX),
        U32("O_GLYPH", o::GLYPH),
        U32("O_ICON", o::ICON),
        U32("O_VITAL", o::VITAL),
        U32("GROUND_PLAIN", g::PLAIN),
        U32("GROUND_RING", g::RING),
        U32("GROUND_NETWORK", g::NETWORK),
        U32("GROUND_GLOW", g::GLOW),
        U32("GROUND_SHADOW", g::SHADOW),
        U32("FOUNDATION_SIDE_SEGMENTS", f::SIDE_SEGMENTS),
        U32("FOUNDATION_CORNER_STEPS", f::CORNER_STEPS),
        U32("FOUNDATION_SIDE_SPOKES", f::SIDE_SPOKES),
        U32("FOUNDATION_SPOKES", f::SPOKES),
        U32("FOUNDATION_BANDS", f::BANDS),
        U32("FOUNDATION_BANK_VERTICES", f::BANK_VERTICES),
        F32("FOUNDATION_LIFT", f::LIFT),
        F32("FOUNDATION_TOE_SINK", f::TOE_SINK),
        F32("FOUNDATION_MIN_BANK", f::MIN_BANK),
        F32("FOUNDATION_BATTER", f::BATTER),
        F32("FOUNDATION_MAX_BANK", f::MAX_BANK),
        F32("FOUNDATION_CORNER_SHARE", f::CORNER_SHARE),
        F32("FOUNDATION_MAX_CORNER", f::MAX_CORNER),
    ]
};

/// [`SHARED`] as WGSL declarations (an f32 printed so it parses back to the same bits).
fn shared_wgsl() -> String {
    SHARED
        .iter()
        .map(|c| match *c {
            Shared::U32(name, v) => format!("const {name}: u32 = {v}u;\n"),
            Shared::F32(name, v) => format!("const {name}: f32 = {v:?};\n"),
        })
        .collect()
}

/// The shared constants, then library modules, then a shader's own source.
pub fn assemble(modules: &[Module], body: &str) -> String {
    let mut source = shared_wgsl();
    for module in modules {
        source.push_str(module.source());
        source.push('\n');
    }
    source.push_str(body);
    source
}

pub fn module(
    device: &wgpu::Device,
    label: &str,
    modules: &[Module],
    body: &str,
) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(assemble(modules, body).into()),
    })
}

/// The size and the members' names and offsets of the struct `name` in a shader, as naga
/// lays it out: what a Rust mirror of it must match ([`assert_mirrors`]).
#[cfg(test)]
pub(crate) fn wgsl_layout(
    modules: &[Module],
    body: &str,
    name: &str,
) -> (usize, Vec<(String, usize)>) {
    let module = naga::front::wgsl::parse_str(&assemble(modules, body)).expect("the shader parses");
    let (_, ty) = module
        .types
        .iter()
        .find(|(_, t)| t.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no struct {name}"));
    let naga::TypeInner::Struct { members, span } = &ty.inner else {
        panic!("{name} is no struct");
    };
    let members = members
        .iter()
        .map(|m| (m.name.clone().unwrap_or_default(), m.offset as usize))
        .collect();
    (*span as usize, members)
}

/// Asserts that the Rust type `$rust` lays out as the WGSL struct `$wgsl` of a shader: the
/// same size, and each listed member (`wgsl_name: rust_field`, the field's offset plus an
/// optional byte offset into it) at the same offset.
#[cfg(test)]
macro_rules! assert_mirrors {
    ($modules:expr, $body:expr, $wgsl:literal, $rust:ty, { $($member:ident : $field:ident $(+ $plus:literal)?),* $(,)? }) => {{
        let (size, members) = $crate::shader::wgsl_layout($modules, $body, $wgsl);
        assert_eq!(size, std::mem::size_of::<$rust>(), "the size of {}", $wgsl);
        let rust: Vec<(String, usize)> = vec![$((
            stringify!($member).to_owned(),
            std::mem::offset_of!($rust, $field) $(+ $plus)?,
        )),*];
        assert_eq!(members, rust, "the members of {}", $wgsl);
    }};
}
#[cfg(test)]
pub(crate) use assert_mirrors;

/// Every shader of the renderer with the modules it is assembled from.
pub fn all() -> Vec<(&'static str, &'static [Module], &'static str)> {
    vec![
        ("terrain", LIT, include_str!("../shaders/terrain.wgsl")),
        ("statics", MODEL, include_str!("../shaders/statics.wgsl")),
        (
            "statics rock",
            MODEL_ROCK,
            include_str!("../shaders/statics.wgsl"),
        ),
        ("water", LIT, include_str!("../shaders/water.wgsl")),
        ("actors", MODEL, include_str!("../shaders/actors.wgsl")),
        (
            "graph_parts",
            &[Module::Frame, Module::Parts],
            include_str!("../shaders/graph_parts.wgsl"),
        ),
        (
            "graph_thumbs",
            &[Module::Parts],
            include_str!("../shaders/graph_thumbs.wgsl"),
        ),
        ("minimap", &[], include_str!("../shaders/minimap.wgsl")),
        (
            "portrait",
            &[Module::Color],
            include_str!("../shaders/portrait.wgsl"),
        ),
        (
            "world_ui",
            &[Module::Frame, Module::Color],
            include_str!("../shaders/world_ui.wgsl"),
        ),
        ("skin", &[], include_str!("../shaders/skin.wgsl")),
        ("cull", &[], include_str!("../shaders/cull.wgsl")),
        ("grass", LIT, include_str!("../shaders/grass.wgsl")),
        (
            "grass_cull",
            &[],
            include_str!("../shaders/grass_cull.wgsl"),
        ),
        ("post", POST, include_str!("../shaders/post.wgsl")),
        (
            "finish",
            &[Module::Color, Module::View],
            include_str!("../shaders/finish.wgsl"),
        ),
        (
            "bloom",
            &[Module::View],
            include_str!("../shaders/bloom.wgsl"),
        ),
        ("motes", LIT, include_str!("../shaders/motes.wgsl")),
        ("blockout", LIT, include_str!("../shaders/blockout.wgsl")),
        ("dressing", LIT, include_str!("../shaders/dressing.wgsl")),
        ("details", LIT, include_str!("../shaders/details.wgsl")),
        ("occlusion", &[], include_str!("../shaders/occlusion.wgsl")),
        ("bake", &[], include_str!("../shaders/bake.wgsl")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every shader parses and validates with naga, without a GPU.
    #[test]
    fn every_shader_validates() {
        for (name, modules, body) in all() {
            let source = assemble(modules, body);
            let module = naga::front::wgsl::parse_str(&source)
                .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(&source)));
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                // `unpack2x16float` (core WGSL; the volume's baked light) is a capability
                // of its own in naga
                naga::valid::Capabilities::SHADER_FLOAT16_IN_FLOAT32,
            )
            .validate(&module)
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        }
    }
}
