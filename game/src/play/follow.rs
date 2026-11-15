//! Unit cameras in a match: the RTS view, or a third- or first-person camera locked to
//! the focused unit, cycled by the content's camera command (J) and left with Escape.
//! The poses, the boom and the blend are `canopy_scene::follow`'s, which the editor's
//! walk view shares; here the subject is the unit as the live scene draws it.

pub use canopy_scene::follow::*;

/// The name of a camera mode on the unit card.
pub trait ModeName {
    fn name(self) -> String;
}

impl ModeName for CameraMode {
    fn name(self) -> String {
        match self {
            Self::Rts => tr!("card.camera-rts"),
            Self::ThirdPerson => tr!("card.camera-third-person"),
            Self::FirstPerson => tr!("card.camera-first-person"),
        }
    }
}

/// The subject of a close camera: the focused unit as the live scene draws it, with its
/// render asset's anchor.
pub fn subject(
    live: &crate::live::LiveScene,
    know: &super::know::Knowledge,
    id: u32,
) -> Option<Subject> {
    subject_of(live, &know.content, know.def_of(id)?, id)
}

/// The subject of a close camera: entity `id` of definition `d` as the live scene draws
/// it (old `cameraSubject`).
pub fn subject_of(
    live: &crate::live::LiveScene,
    content: &canopy_content::Content,
    d: &canopy_content::game::Definition,
    id: u32,
) -> Option<Subject> {
    let transform = live.entity_transform(id)?;
    let asset = content.look(d.id.as_str());
    Some(Subject::of(
        transform,
        asset.and_then(|a| a.camera_anchor.as_ref()),
        asset.and_then(|a| a.health_height),
        d.model_scale.unwrap_or(1.0) as f32,
    ))
}
