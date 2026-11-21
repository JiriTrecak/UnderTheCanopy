//! Mission cinematics' camera (old `session.tick` and `Camera.cinematic`): while a
//! scripted scene or a cinematic line plays, the view narrows its lens by 8 % (blending in
//! and out with a 220 ms time constant) and looks at the scene, or at the unit a scene's
//! shot (`mission.camera`) names. The simulation thread resolves the shot's placement to
//! its entity ([`crate::sim::SceneTargets`]) and reveals the scene's set
//! ([`crate::sim::stage`]).

use crate::sim::SceneTargets;
use canopy_render::CameraView;
use canopy_sim::mission::state::Camera;

/// How much a cinematic narrows the RTS lens (old `1 − .08 · cinematicBlend`).
pub const LENS_NARROWING: f32 = 0.08;
/// Time constant of the lens blend, ms (old 220).
pub const LENS_TIME_MS: f32 = 220.0;

/// The cinematic lens between frames.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Lens {
    /// 0 outside cinematics, 1 inside.
    pub blend: f32,
}

impl Lens {
    /// Moves toward the cinematic lens (`on`) or back for a frame of `dt_ms`.
    pub fn update(&mut self, on: bool, dt_ms: f32) {
        let target = if on { 1.0 } else { 0.0 };
        self.blend += (target - self.blend) * (1.0 - (-dt_ms.max(0.0) / LENS_TIME_MS).exp());
        if (self.blend - target).abs() < 1e-4 {
            self.blend = target;
        }
    }

    /// The RTS view through the lens.
    pub fn apply(&self, view: CameraView) -> CameraView {
        if self.blend <= 0.0 {
            return view;
        }
        CameraView::look_at(
            view.eye,
            view.target,
            view.fov_y * (1.0 - LENS_NARROWING * self.blend),
            view.aspect,
            view.near,
            view.far,
        )
    }
}

/// Where the view looks during a scene: the shot's unit, else the scene.
pub fn focus(scene: [f32; 2], camera: Option<&Camera>, targets: Option<&SceneTargets>) -> [f32; 2] {
    camera
        .and(targets)
        .and_then(|t| t.subject)
        .map_or(scene, |s| s.position)
}

/// A small mission on `base` (a skirmish map) that stages one scene at the first start:
/// the content's default starting hero (the first race's when the content has no default
/// hero) facing a rival of the same kind twelve cells north, a shot on the hero, and a
/// cinematic line. Every id comes from the
/// content and the map, so the same builder serves test-owned content and captures of
/// the shipped game.
#[cfg(test)]
pub fn scene_map(
    content: &canopy_content::Content,
    base: &canopy_content::map::UtcMap,
) -> anyhow::Result<canopy_content::map::UtcMap> {
    use anyhow::Context;
    use serde_json::json;
    let rules = &content.rules;
    let setup = rules
        .race(&rules.default_race)
        .map_or(&rules.starting_setup, |r| r.starting_setup);
    let hero = setup
        .hero
        .as_ref()
        .map(|h| h.default.clone())
        .context("a starting hero")?;
    let companion = setup
        .units
        .first()
        .map(|u| u.definition.clone())
        .context("a starting unit")?;
    let start = base.player_starts.first().context("a player start")?;
    let (x, y) = (start.x.round(), start.z.round());
    let mut document = serde_json::to_value(base)?;
    let mut entities = document["entities"].as_array().cloned().unwrap_or_default();
    let place = |id: &str, definition: &str, owner: &str, px: f64, py: f64, rotation: f64| {
        json!({"id": id, "definition": definition, "position": {"x": px, "y": py},
               "rotation": rotation, "owner": owner})
    };
    entities.push(place("scene.hero", hero.as_str(), "player.1", x, y, 180.0));
    entities.push(place(
        "scene.companion",
        companion.as_str(),
        "player.1",
        x + 2.0,
        y + 1.0,
        180.0,
    ));
    entities.push(place(
        "scene.rival",
        hero.as_str(),
        "player.2",
        x,
        y - 12.0,
        0.0,
    ));
    let script = format!(
        r#"local HERO = Unit.Get("scene.hero")
Event.On(Enum.Event.MatchStart, function()
  Objective.SetText("Meet the rival at the ford")
  Scene.Begin({x}, {sy})
  HERO:IssueFace({x}, {ry})
  Scene.Follow(HERO)
  Talk.Say("Marshal", "{hero}", "There they are. Hold the line.", {{seconds = 8, cinematic = true, actor = HERO}})
end)
"#,
        sy = y - 6.0,
        ry = y - 12.0,
    );
    document["entities"] = json!(entities);
    document["mission"] = json!({
        "regions": [],
        "script": script,
    });
    canopy_content::map::UtcMap::from_value(document, "scene.utcmap")
        .map_err(|e| anyhow::anyhow!("{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::{self, Seat, ai_fixture};
    use canopy_render::camera::FlatGround;
    use canopy_sim::{MatchSetup, Slot, SlotKind, World};

    fn humans() -> MatchSetup {
        MatchSetup {
            seed: 5,
            slots: (0..2)
                .map(|player| Slot {
                    difficulty: Default::default(),
                    player,
                    kind: SlotKind::Human,
                    name: None,
                    team: None,
                    hero: None,
                    race: None,
                })
                .collect(),
            ..Default::default()
        }
    }

    /// A test-owned mission stages a scene with `Scene.Begin`, `IssueFace`, `Scene.Follow`
    /// and `Talk.Say`:
    /// the simulation resolves the shot to its unit, the picture reveals the scene's set
    /// without telling the player's view, and the view looks at the hero through the
    /// narrower lens.
    #[test]
    fn a_scripted_scene_frames_its_units() {
        let content = ai_fixture::content();
        let map = scene_map(&content, &ai_fixture::skirmish(vec![], vec![])).unwrap();
        let mut world = World::new(content, &map, humans()).unwrap();
        for _ in 0..3 {
            world.step();
        }
        let view = Seat::Player(0).view(&world);
        let m = view.mission.as_ref().expect("a mission");
        assert_eq!(m.error, None);
        let scene = m.scene.as_ref().expect("a scene");
        let camera = scene.camera.as_ref().expect("a shot");
        assert!(
            m.dialogue
                .as_ref()
                .is_some_and(|d| d.cinematic && d.remaining > 0)
        );

        let targets = sim::scene_targets(&world, &view).expect("targets");
        let hero = targets.subject.expect("the shot's unit");

        // The set is revealed for the picture only.
        let staged = sim::stage(&world, &view).expect("staged");
        let fog = view.fog.as_ref().expect("the player's fog");
        let staged_fog = staged.fog.as_ref().unwrap();
        let [sx, sy] = [
            scene.position.x as f32 / 1000.0,
            scene.position.y as f32 / 1000.0,
        ];
        let cell = |x: f32, y: f32| (y as u32 * fog.size + x as u32) as usize;
        let far = cell(sx + 30.0, sy);
        assert_ne!(fog.cells[far], canopy_sim::vision::VISIBLE, "out of sight");
        assert_eq!(staged_fog.cells[far], canopy_sim::vision::VISIBLE);
        let outside = cell(sx + 40.0, sy);
        assert_eq!(staged_fog.cells[outside], fog.cells[outside]);
        assert_ne!(staged_fog.revision, fog.revision);
        assert!(staged.entities.len() >= view.entities.len());
        assert!(staged.entities.windows(2).all(|w| w[0].id() < w[1].id()));

        // The view during the scene looks at the shot's unit through a narrower lens.
        assert!((hero.position[0] - sx).abs() < 1.0 && (hero.position[1] - sy).abs() < 1.0);
        assert_eq!(focus([sx, sy], Some(camera), Some(&targets)), hero.position);
        assert_eq!(focus([sx, sy], None, Some(&targets)), [sx, sy]);
        let mut lens = Lens::default();
        let rts = canopy_render::RtsCamera::new([sx, sy], None).view(16.0 / 9.0, &FlatGround);
        lens.update(true, LENS_TIME_MS);
        assert!((lens.blend - (1.0 - (-1.0f32).exp())).abs() < 1e-5);
        for _ in 0..60 {
            lens.update(true, 50.0);
        }
        assert_eq!(lens.blend, 1.0);
        assert!((lens.apply(rts).fov_y - rts.fov_y * 0.92).abs() < 1e-6);
        for _ in 0..60 {
            lens.update(false, 50.0);
        }
        assert_eq!(lens.apply(rts), rts);
    }

    /// Writes the scene mission on a shipped map for `canopy shot --map <file>`:
    /// `cargo test -p canopy -- --ignored write_the_scene_capture_map`.
    #[test]
    #[ignore = "reads the shipped data; writes target/scene-capture.utcm"]
    fn write_the_scene_capture_map() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let content = canopy_content::Content::load(&root).unwrap();
        let base = canopy_content::map::library(&root)
            .unwrap()
            .into_iter()
            .find(|m| m.id == "test-match")
            .unwrap()
            .load()
            .unwrap();
        let map = scene_map(&content, &base).unwrap();
        let out = root.join("target/scene-capture.utcm");
        canopy_content::map::package::write(&map, "scene-capture", "1.0.0", &out).unwrap();
        canopy_content::map::package::load(&out).unwrap();
    }
}
