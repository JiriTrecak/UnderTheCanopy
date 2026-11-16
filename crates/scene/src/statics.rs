//! The static scene of a match: what never moves (old `PropField.place` and
//! `presentation/scenery`). Everything else is the live scene ([`crate::live`]).
//!
//! - **Stamps** (the map's stamps and scenery objects that are not resources) stand at
//!   the cell's centre `(x + 0.5, y + 0.5)` on the bilinear ground plus their elevation, or
//!   at an absolute height; rotation is `Rz(roll)·Rx(pitch)·Ry(yaw)` (or the authored
//!   quaternion), scale per local axis.
//! - **Standing trees** (resources with a scenery model) stand at their cell, turned by
//!   their rotation and scaled by their appearance. Every tree of the map gets an instance;
//!   the live scene hides it once it is struck or gone ([`StaticScene::tree_slots`]).
//!
//! Buildings, deposits, units and items are live: they are built, deplete, change owner
//! and move.
//!
//! What scenery shows besides its model (D118) is placed here too: the light its
//! definition gives, changed or added by a scenery object's own `light` (offsets from the
//! model's origin or a socket, turned and scaled with the placement, flickering on the
//! render thread), the looping effects of its definition and the object
//! ([`SceneryEffectSpot`], played on the render thread while on screen), and an object's
//! `pitch`, `roll` and `tint`. Pitch and roll only lean the model: the simulation's
//! blockers keep to the yaw.

use canopy_content::{
    Content,
    assets::{self, Deck, LightChange, SceneryEntry, scenery_look},
    game::Kind,
    map::{AuthoredObject, Stamp, UtcMap},
    placement::Placement,
};
use canopy_render::{frame::PointLight, scenery_lights::MapLight, statics::StaticInstance};
use canopy_sim::{
    entity::{EntityId, Milli},
    terrain::HeightField,
    world::World,
};
use glam::{EulerRot, Mat4, Quat, Vec3};
use std::collections::BTreeMap;

/// Where a stamp's model goes.
pub fn stamp_transform(
    stamp: &Stamp,
    ground: impl Fn(f64, f64) -> f64,
    deck: Option<&Deck>,
) -> Mat4 {
    let s = stamp.scale.unwrap_or(1.0);
    let (ws, hs, ds) = (
        stamp.width_scale.unwrap_or(1.0),
        stamp.height_scale.unwrap_or(1.0),
        stamp.depth_scale.unwrap_or(1.0),
    );
    let (x, z) = (stamp.x + 0.5, stamp.y + 0.5);
    let y = if let Some(source) = &stamp.source_transform {
        source.height
    } else if let (Some(height), Some(deck)) = (stamp.walk.as_ref().and_then(|w| w.height), deck) {
        height - (deck.height + deck.arch + deck.rise.unwrap_or(0.0) / 2.0) * s * hs
    } else {
        ground(x, z) + stamp.elevation.unwrap_or(0.0)
    };
    let rotation = match &stamp.source_transform {
        Some(source) => {
            let [qx, qy, qz, qw] = source.quaternion.map(|v| v as f32);
            Quat::from_xyzw(qx, qy, qz, qw).normalize()
        }
        None => Quat::from_euler(
            EulerRot::ZXY,
            stamp.roll.unwrap_or(0.0) as f32,
            stamp.pitch.unwrap_or(0.0) as f32,
            stamp.yaw.unwrap_or(0.0) as f32,
        ),
    };
    Mat4::from_scale_rotation_translation(
        Vec3::new((s * ws) as f32, (s * hs) as f32, (s * ds) as f32),
        rotation,
        Vec3::new(x as f32, y as f32, z as f32),
    )
}

/// A model standing at `position` (cells) turned by `degrees` about y.
pub fn standing_transform(
    position: Milli,
    degrees: f64,
    scale: f64,
    ground: impl Fn(f64, f64) -> f64,
) -> Mat4 {
    let x = f64::from(position.x) / f64::from(Milli::CELL);
    let z = f64::from(position.y) / f64::from(Milli::CELL);
    Mat4::from_scale_rotation_translation(
        Vec3::splat(scale as f32),
        Quat::from_rotation_y(degrees.to_radians() as f32),
        Vec3::new(x as f32, ground(x, z) as f32, z as f32),
    )
}

/// Scenery prototypes by id: model entry and light.
pub type SceneryModels = BTreeMap<String, canopy_assets::SceneryPrototype>;

/// A prototype's light placed with its instance (old `sceneryLights`: the light offset
/// turns and scales with the stamp).
pub fn placed_light(light: &canopy_assets::PointLight, transform: &Mat4) -> PointLight {
    let scale = transform.x_axis.truncate().length();
    PointLight {
        position: transform
            .transform_point3(Vec3::from_array(light.position))
            .to_array(),
        range: light.range * scale,
        color: (Vec3::from_array(light.color) * light.intensity).to_array(),
        pad: 0.0,
    }
}

/// A looping effect a placed piece of scenery plays (D118): the render thread plays it
/// while it is on screen ([`crate::effects::frame::EffectEvaluator`]).
#[derive(Debug, Clone, PartialEq)]
pub struct SceneryEffectSpot {
    /// The effect id.
    pub effect: String,
    /// Where it plays (world).
    pub position: Vec3,
    /// Its phase and randomness.
    pub seed: u32,
}

/// Where a socket (or node) of a model entry stands in model space, when it has one.
pub type SocketFinder<'a> = dyn FnMut(&str, &str) -> Option<Vec3> + 'a;

/// A stable seed of a placement's id and a part of it.
pub fn seed_of(id: &str, part: u32) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in id.bytes().chain(part.to_le_bytes()) {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

/// The light of a placement (D118) at `transform`: the cooked prototype's when nothing
/// changes it (`prototype`, as before D118), otherwise from the definition's light with
/// the object's change; `None` when it gives none or is out. The editor lights its view
/// of a map with it too.
pub fn scenery_light(
    prototype: Option<&canopy_assets::PointLight>,
    entry: Option<&SceneryEntry>,
    object: Option<&AuthoredObject>,
    model: &str,
    transform: &Mat4,
    seed: u32,
    sockets: &mut SocketFinder<'_>,
) -> Option<MapLight> {
    let definition = entry.and_then(|e| e.light.as_ref());
    let change = object.and_then(|o| o.light.as_ref());
    let socket = |light: &assets::Light, sockets: &mut SocketFinder<'_>| {
        light
            .socket
            .as_deref()
            .and_then(|name| sockets(model, name))
            .unwrap_or(Vec3::ZERO)
    };
    let (point, light) = match (change, prototype) {
        // As the cook placed it: offset and colour exactly as before.
        (None, Some(cooked)) => {
            let base = definition.map_or(Vec3::ZERO, |d| socket(d, sockets));
            let local = canopy_assets::PointLight {
                position: (base + Vec3::from_array(cooked.position)).to_array(),
                ..cooked.clone()
            };
            (placed_light(&local, transform), definition.cloned())
        }
        _ => {
            let light = LightChange::apply(change, definition)?;
            let color = scenery_look::linear_color(&light.color)?;
            let local =
                socket(&light, sockets) + Vec3::new(light.x as f32, light.y as f32, light.z as f32);
            let cooked = canopy_assets::PointLight {
                position: local.to_array(),
                color,
                intensity: light.intensity as f32,
                range: light.range as f32,
            };
            (placed_light(&cooked, transform), Some(light))
        }
    };
    if point.range <= 0.0 || point.color == [0.0; 3] {
        return None;
    }
    let flicker = light.as_ref().and_then(|l| l.flicker);
    let falloff = light.as_ref().and_then(|l| l.falloff).unwrap_or_default();
    let mut point = point;
    if falloff == assets::LightFalloff::Warcraft
        && let Some(intensity) = light.as_ref().map(|l| l.intensity as f32)
        && intensity > 0.0
    {
        // Linear colour × intensity^2.2: the colour alone, then the intensity in display.
        let colour = point.color.map(|c| c / intensity);
        point.color = canopy_render::frame::warcraft_color(colour, intensity);
    }
    Some(MapLight {
        light: PointLight {
            pad: match falloff {
                assets::LightFalloff::Linear => canopy_render::frame::LINEAR_FALLOFF,
                assets::LightFalloff::Physical => 0.0,
                assets::LightFalloff::Warcraft => canopy_render::frame::WARCRAFT_FALLOFF,
            },
            ..point
        },
        flicker: flicker.map_or(0.0, |f| f.amount as f32),
        rate: flicker.map_or(0.0, |f| f.rate as f32),
        seed,
    })
}

/// The rotation of a leaning object (`pitch`, `roll`) about its `yaw`, as stamps turn.
fn lean(yaw: f64, pitch: f64, roll: f64) -> Quat {
    Quat::from_euler(EulerRot::ZXY, roll as f32, pitch as f32, yaw as f32)
}

/// An object's tint as linear RGB (white or none: `None`, the model as authored).
fn tint(object: &AuthoredObject) -> Option<[f32; 3]> {
    let color = scenery_look::linear_color(object.tint.as_deref()?)?;
    (color != [1.0; 3]).then_some(color)
}

/// An object's baked light, as the renderer takes it.
fn baked(object: &AuthoredObject) -> Option<canopy_render::statics::BakedLight> {
    object.baked.map(|b| canopy_render::statics::BakedLight {
        entry: b.entry,
        lightmap: b.lightmap,
        shadow: b.shadow,
    })
}

/// The static scene of a match.
#[derive(Debug, Clone, Default)]
pub struct StaticScene {
    pub instances: Vec<StaticInstance>,
    /// The scenery's lights (D118), every one of them: the renderer shows those in view.
    pub lights: Vec<MapLight>,
    /// The scenery's looping effects (D118).
    pub effects: Vec<SceneryEffectSpot>,
    /// What could not be shown (missing models), for warnings.
    pub missing: Vec<String>,
    /// The instance index of each tree entity, for hiding felled ones.
    pub tree_slots: BTreeMap<EntityId, usize>,
    /// The water pieces (D164): lily pads and leaves lying on the water's surface, drawn
    /// with the water instead of as models.
    pub water_decals: Vec<canopy_render::water::WaterDecal>,
}

/// The image a water piece (D164) lies on the water as: the base colour its card (its
/// model, a metre across) embeds, as the cook stores it.
pub fn water_image(model: &str) -> String {
    format!("{model}#material0.base")
}

/// Whether a piece of scenery lies on the water (D164) rather than standing as a model.
pub fn on_water(entry: Option<&SceneryEntry>) -> bool {
    entry.is_some_and(|e| e.kind == assets::SceneryType::Water)
}

/// A water piece placed at (`x`, `z`) turned by `yaw` at `scale`: its card is a metre
/// across at scale 1.
pub fn water_decal(
    entry: &SceneryEntry,
    x: f64,
    z: f64,
    yaw: f64,
    scale: f64,
) -> canopy_render::water::WaterDecal {
    canopy_render::water::WaterDecal {
        image: water_image(&entry.file),
        x: x as f32,
        z: z as f32,
        yaw: yaw as f32,
        size: scale as f32,
    }
}

/// Every static instance of a freshly started match. `sockets` finds a model's sockets
/// for scenery lights and effects that start from one.
pub fn build(
    world: &World,
    content: &Content,
    map: &UtcMap,
    scenery: &SceneryModels,
    surface: &crate::surface::GroundSurface,
    sockets: &mut SocketFinder<'_>,
) -> StaticScene {
    let _span = tracing::info_span!("scene_statics").entered();
    let mut scene = StaticScene::default();
    let terrain = world.terrain();
    let field: &HeightField = terrain.field();
    let ground = |x: f64, z: f64| field.sample(x, z) + surface.lift(x, z);
    let entries: BTreeMap<&str, &SceneryEntry> = assets::scenery(&content.manifest)
        .map(|e| (e.id.as_str(), e))
        .collect();
    // Stamps after the map's own are its scenery objects, by id.
    let objects: BTreeMap<&str, &AuthoredObject> = map
        .authoring
        .objects
        .iter()
        .map(|o| (o.id.as_str(), o))
        .collect();
    for (i, stamp) in terrain.scene().stamps.iter().enumerate() {
        let object = (i >= map.stamps.len())
            .then(|| objects.get(stamp.id.as_str()).copied())
            .flatten();
        let entry = entries.get(stamp.asset.as_str()).copied();
        if let Some(entry) = entry.filter(|e| on_water(Some(e))) {
            // A water piece lies on the surface, drawn with the water (D164).
            scene.water_decals.push(water_decal(
                entry,
                stamp.x + 0.5,
                stamp.y + 0.5,
                stamp.yaw.unwrap_or(0.0),
                stamp.scale.unwrap_or(1.0),
            ));
            continue;
        }
        match scenery.get(&stamp.asset) {
            Some(prototype) => {
                let deck: Option<&Deck> = entry.and_then(|e| e.deck.as_ref());
                let transform = match object.filter(|o| o.pitch != 0.0 || o.roll != 0.0) {
                    Some(o) => {
                        let mut leaning = stamp.clone();
                        leaning.pitch = Some(o.pitch);
                        leaning.roll = Some(o.roll);
                        if let Some(source) = &mut leaning.source_transform {
                            let q = lean(o.yaw, o.pitch, o.roll);
                            source.quaternion = [q.x, q.y, q.z, q.w].map(f64::from);
                        }
                        stamp_transform(&leaning, ground, deck)
                    }
                    None => stamp_transform(stamp, ground, deck),
                };
                let seed = seed_of(&stamp.id, i as u32);
                if let Some(light) = scenery_light(
                    prototype.light.as_ref(),
                    entry,
                    object,
                    &prototype.model,
                    &transform,
                    seed,
                    sockets,
                ) {
                    scene.lights.push(light);
                }
                let effects = entry
                    .and_then(|e| e.effects.as_deref())
                    .unwrap_or(&[])
                    .iter()
                    .chain(object.and_then(|o| o.effects.as_deref()).unwrap_or(&[]))
                    .take(scenery_look::MAX_SCENERY_EFFECTS);
                for (k, effect) in effects.enumerate() {
                    let base = effect
                        .socket
                        .as_deref()
                        .and_then(|name| sockets(&prototype.model, name))
                        .unwrap_or(Vec3::ZERO);
                    let [x, y, z] = effect.offset().map(|v| v as f32);
                    scene.effects.push(SceneryEffectSpot {
                        effect: effect.effect.to_string(),
                        position: transform.transform_point3(base + Vec3::new(x, y, z)),
                        seed: seed_of(&stamp.id, 1000 + k as u32),
                    });
                }
                scene.instances.push(StaticInstance {
                    model: prototype.model.clone(),
                    transform,
                    owner_color: None,
                    tint: object.and_then(tint),
                    baked: object.and_then(baked),
                });
            }
            None => scene.missing.push(format!("scenery {}", stamp.asset)),
        }
    }

    let placements: BTreeMap<&str, &Placement> = map
        .entities
        .iter()
        .chain(&terrain.scene().resources)
        .map(|p| (p.id.as_str(), p))
        .collect();
    let catalog = world.catalog();
    for entity in world.state().entities.iter() {
        let definition = catalog.get(entity.definition);
        if definition.kind != Kind::Resource || entity.resource.is_none() {
            continue;
        }
        let appearance = entity
            .placement
            .as_deref()
            .and_then(|id| placements.get(id))
            .and_then(|p| p.appearance.as_ref());
        let appearance_scale = appearance.and_then(|a| a.scale).unwrap_or(1.0);
        let asset_id = appearance
            .and_then(|a| a.asset.as_ref())
            .unwrap_or(&definition.model);
        let Some(asset) = content.render_of(definition, asset_id.as_str()) else {
            scene.missing.push(format!("render asset {asset_id}"));
            continue;
        };
        let Some(scenery_id) = &asset.scenery_asset else {
            continue;
        };
        let degrees = f64::from(entity.rotation) / 1000.0;
        match scenery.get(scenery_id) {
            Some(prototype) => {
                let standing = entity.resource.as_ref().is_some_and(|r| {
                    r.amount > 0 && r.felling.as_ref().is_none_or(|f| f.last_hit_tick.is_none())
                });
                scene.tree_slots.insert(entity.id, scene.instances.len());
                if !standing {
                    scene
                        .missing
                        .push(format!("tree {} starts felled", entity.id.0));
                }
                // A harvestable object leans and takes its tint like any other.
                let object = entity
                    .placement
                    .as_deref()
                    .and_then(|id| objects.get(id).copied());
                let mut transform =
                    standing_transform(entity.position, degrees, appearance_scale, ground);
                if let Some(o) = object.filter(|o| o.pitch != 0.0 || o.roll != 0.0) {
                    let (scale, _, translation) = transform.to_scale_rotation_translation();
                    let rotation = lean(degrees.to_radians(), o.pitch, o.roll);
                    transform = Mat4::from_scale_rotation_translation(scale, rotation, translation);
                }
                scene.instances.push(StaticInstance {
                    model: prototype.model.clone(),
                    transform,
                    owner_color: None,
                    tint: object.and_then(tint),
                    baked: object.and_then(baked),
                });
            }
            None => scene.missing.push(format!("scenery {scenery_id}")),
        }
    }
    scene
}

#[cfg(test)]
mod tests {
    use super::*;
    use canopy_content::map::SourceTransform;

    fn stamp() -> Stamp {
        Stamp {
            id: "s".into(),
            locked: None,
            asset: "a".into(),
            walk: None,
            source_transform: None,
            x: 10.0,
            y: 20.0,
            yaw: None,
            pitch: None,
            roll: None,
            scale: None,
            height_scale: None,
            width_scale: None,
            depth_scale: None,
            elevation: None,
            variant: None,
        }
    }

    /// A definition's light stays the cooked one, starts from its socket, turns with the
    /// placement; a placement's change recomputes it, and `intensity: 0` puts it out.
    #[test]
    fn scenery_lights_follow_their_definition_socket_and_placement() {
        let entry: SceneryEntry = serde_json::from_value(serde_json::json!({
            "id": "scenery.torch", "name": "Torch", "category": "landmark", "type": "prop",
            "file": "library/torch.glb",
            "light": {"x": 0, "y": 1, "z": 0, "color": "#ffffff", "intensity": 2, "range": 5,
                      "socket": "socket_flame", "flicker": {"amount": 0.5, "rate": 4}},
        }))
        .unwrap();
        let cooked = canopy_assets::PointLight {
            position: [0.0, 1.0, 0.0],
            color: [1.0; 3],
            intensity: 2.0,
            range: 5.0,
        };
        let transform = Mat4::from_scale_rotation_translation(
            Vec3::splat(2.0),
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            Vec3::new(10.0, 0.0, 20.0),
        );
        let mut sockets = |_: &str, name: &str| (name == "socket_flame").then_some(Vec3::Z);
        let light = scenery_light(
            Some(&cooked),
            Some(&entry),
            None,
            "m",
            &transform,
            9,
            &mut sockets,
        )
        .unwrap();
        // Socket (0, 0, 1) plus offset (0, 1, 0), turned a quarter and doubled.
        let p = Vec3::from_array(light.light.position);
        assert!((p - Vec3::new(12.0, 2.0, 20.0)).length() < 1e-5, "{p}");
        assert!((light.light.range - 10.0).abs() < 1e-4);
        // Warcraft's falloff by default (D121): the colour × intensity^2.2.
        assert_eq!(light.light.pad, canopy_render::frame::WARCRAFT_FALLOFF);
        assert_eq!(
            light.light.color,
            canopy_render::frame::warcraft_color([1.0; 3], 2.0)
        );
        assert_eq!((light.flicker, light.rate, light.seed), (0.5, 4.0, 9));
        let mut object = AuthoredObject::new("o", "scenery.torch", 0.0, 0.0);
        object.light = Some(LightChange {
            color: Some("#000000".into()),
            ..Default::default()
        });
        let dark = scenery_light(
            Some(&cooked),
            Some(&entry),
            Some(&object),
            "m",
            &transform,
            9,
            &mut sockets,
        );
        assert_eq!(dark, None);
        object.light = Some(LightChange {
            range: Some(3.0),
            ..Default::default()
        });
        let changed = scenery_light(
            Some(&cooked),
            Some(&entry),
            Some(&object),
            "m",
            &transform,
            9,
            &mut sockets,
        )
        .unwrap();
        assert!((changed.light.range - 6.0).abs() < 1e-4);
        assert_eq!(
            changed.light.color,
            canopy_render::frame::warcraft_color([1.0; 3], 2.0)
        );
        object.light = Some(LightChange {
            intensity: Some(0.0),
            ..Default::default()
        });
        let out = scenery_light(
            Some(&cooked),
            Some(&entry),
            Some(&object),
            "m",
            &transform,
            9,
            &mut sockets,
        );
        assert_eq!(out, None);
    }

    #[test]
    fn stamps_stand_at_cell_centres_on_the_ground() {
        let mut s = stamp();
        s.elevation = Some(1.5);
        let m = stamp_transform(&s, |x, z| x + z, None);
        assert_eq!(m.transform_point3(Vec3::ZERO), Vec3::new(10.5, 32.5, 20.5));
        // Yaw turns local +z towards +x, scales apply on local axes.
        s.yaw = Some(std::f64::consts::FRAC_PI_2);
        s.width_scale = Some(2.0);
        s.scale = Some(3.0);
        let m = stamp_transform(&s, |_, _| 0.0, None);
        let forward = m.transform_vector3(Vec3::Z);
        assert!((forward - Vec3::new(3.0, 0.0, 0.0)).length() < 1e-5);
        let side = m.transform_vector3(Vec3::X);
        assert!((side - Vec3::new(0.0, 0.0, -6.0)).length() < 1e-5);
    }

    #[test]
    fn absolute_heights_and_quaternions_override_the_ground() {
        let mut s = stamp();
        let half = 0.3f64;
        s.source_transform = Some(SourceTransform {
            packed_user_data: None,
            height: 7.0,
            quaternion: [0.0, half.sin(), 0.0, half.cos()],
        });
        s.elevation = Some(100.0);
        let m = stamp_transform(&s, |_, _| 50.0, None);
        assert_eq!(m.transform_point3(Vec3::ZERO).y, 7.0);
        let forward = m.transform_vector3(Vec3::Z);
        assert!((forward.x - (0.6f32).sin()).abs() < 1e-5);
    }

    #[test]
    fn pitch_follows_yaw_and_roll_comes_last() {
        let mut s = stamp();
        s.yaw = Some(std::f64::consts::FRAC_PI_2);
        s.pitch = Some(std::f64::consts::FRAC_PI_2);
        let m = stamp_transform(&s, |_, _| 0.0, None);
        // Ry first: +z → +x; then Rx leaves +x alone.
        assert!((m.transform_vector3(Vec3::Z) - Vec3::X).length() < 1e-5);
        // Up: Ry keeps +y; Rx(90°) turns it to +z.
        assert!((m.transform_vector3(Vec3::Y) - Vec3::Z).length() < 1e-5);
    }

    #[test]
    fn bridges_sit_their_deck_on_the_walk_height() {
        let mut s = stamp();
        s.walk = Some(canopy_content::map::Walk {
            mesh: None,
            level: 1,
            height: Some(10.0),
            connections: None,
        });
        s.scale = Some(2.0);
        let deck = Deck {
            width: 4.0,
            depth: 10.0,
            height: 1.0,
            arch: 0.5,
            thickness: None,
            rise: Some(1.0),
            level: 1,
            connections: None,
        };
        let m = stamp_transform(&s, |_, _| 0.0, Some(&deck));
        assert_eq!(m.transform_point3(Vec3::ZERO).y, 10.0 - 2.0 * 2.0);
    }

    #[test]
    fn standing_models_use_cell_positions_and_degrees() {
        let m = standing_transform(
            Milli {
                x: 12_500,
                y: 3_000,
            },
            90.0,
            2.0,
            |_, _| 1.0,
        );
        assert_eq!(m.transform_point3(Vec3::ZERO), Vec3::new(12.5, 1.0, 3.0));
        assert!((m.transform_vector3(Vec3::Z) - Vec3::new(2.0, 0.0, 0.0)).length() < 1e-5);
    }
}
