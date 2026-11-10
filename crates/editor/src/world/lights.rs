//! The map editor's light layer (M7, docs/editor.md "The light layer"): every placed
//! light of the map's scenery drawn as a marker with its reach and how it fades, picked
//! one or many and edited together (each placement's `light` override in scenery.json,
//! a field equal to its scenery's light left out); the sun, where it comes from at the
//! map's hour, edited the same way (the map's `landscape.environment.light`); and the
//! budget: how many lights reach the view against what the renderer keeps
//! ([`BUDGET`]), with a heat tint where a game view would hold more.

use crate::document::Command;
use crate::map::Session;
use crate::map::view::{Docs, project, step};
use crate::tabs::Edit;
use crate::theme::*;
use canopy_content::Content;
use canopy_content::assets::{Light, LightChange, LightFalloff, LightFlicker, scenery_look};
use canopy_content::map::{HeightMode, UtcMap};
use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, Ui, vec2};
use glam::{Mat4, Quat, Vec2, Vec3, Vec4};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// The scenery lights the renderer keeps in a view, on every preset (D118).
pub const BUDGET: usize = canopy_render::quality::MAX_SCENERY_LIGHTS as usize;
const GOLD: Color32 = Color32::from_rgb(255, 214, 120);
/// How near the pointer must come to a light's marker to pick it, points.
const PICK_POINTS: f32 = 14.0;
/// A new flicker's rate, wavers a second.
const FLICKER_RATE: f64 = 6.0;
/// The sun's height a map may set (`light.sunHeight`), and its direction.
pub const SUN_HEIGHT: std::ops::RangeInclusive<f64> = 15.0..=85.0;
pub const SUN_DIRECTION: std::ops::RangeInclusive<f64> = -180.0..=180.0;

/// The layer's state in a map's session.
#[derive(Debug, Clone, Default)]
pub struct State {
    /// The layer shows with every tool, not only with Lights (the view bar, Shift L).
    pub shown: bool,
    /// The selected lights, by their scenery object's id.
    pub selection: Vec<String>,
    /// The sun is selected (its panel shows).
    pub sun: bool,
    /// The budget overlay: lights in view against the budget, and the heat tint.
    pub budget: bool,
    /// Lights reaching the view last frame.
    pub in_view: usize,
    /// The heat grid and the store generation and map size it was made for.
    heat: Option<(Option<u64>, u32, Heat)>,
}

impl State {
    /// Options by name (captures): `budget` turns the overlay on, `sun` selects the sun,
    /// `none` clears the selection and the overlay.
    pub fn set_options<'a>(&mut self, options: impl Iterator<Item = &'a str>) {
        for option in options {
            match option {
                "budget" => self.budget = true,
                "sun" => {
                    self.sun = true;
                    self.selection.clear();
                }
                "none" => {
                    self.sun = false;
                    self.budget = false;
                    self.selection.clear();
                }
                _ => {}
            }
        }
    }
}

/// Where a scenery model's socket stands in model space, by (scenery id, socket).
pub type Sockets = BTreeMap<(String, String), [f32; 3]>;

/// Scenery ids and their lights, from the content: what a placement's `asset` names.
pub struct Lookup {
    /// Landscape asset id → its scenery's id (the catalogue keys both).
    scenery: BTreeMap<String, String>,
    lights: BTreeMap<String, Light>,
}

impl Lookup {
    pub fn new(content: &Content) -> Self {
        Self {
            scenery: content
                .landscape
                .iter()
                .filter_map(|a| Some((a.id.to_string(), a.scenery.as_ref()?.to_string())))
                .collect(),
            lights: canopy_content::assets::scenery(&content.manifest)
                .filter_map(|e| Some((e.id.to_string(), e.light.clone()?)))
                .collect(),
        }
    }

    /// The scenery id a placement's `asset` names.
    pub fn scenery<'a>(&'a self, asset: &'a str) -> &'a str {
        self.scenery.get(asset).map_or(asset, String::as_str)
    }

    /// The light of the scenery a placement's `asset` names.
    pub fn light(&self, asset: &str) -> Option<&Light> {
        self.lights.get(self.scenery(asset))
    }
}

/// A placed light: its object, where it shines from, its light with the placement's
/// change, and how far it reaches (its range times the placement's scale).
#[derive(Debug, Clone)]
pub struct Spot {
    pub id: String,
    pub asset: String,
    pub scenery: String,
    pub at: Vec3,
    /// The ground under it.
    pub ground: f32,
    pub light: Light,
    pub reach: f32,
    pub definition: Option<Light>,
    pub change: Option<LightChange>,
}

impl Spot {
    pub fn out(&self) -> bool {
        self.light.intensity <= 0.0
            || scenery_look::parse_hex_color(&self.light.color).is_none_or(|c| c == [0; 3])
    }

    pub fn rgb(&self) -> [u8; 3] {
        scenery_look::parse_hex_color(&self.light.color).unwrap_or([255; 3])
    }

    /// The fields the placement sets over its scenery's light.
    pub fn own(&self) -> Vec<&'static str> {
        let Some(c) = &self.change else {
            return Vec::new();
        };
        [
            ("color", c.color.is_some()),
            ("intensity", c.intensity.is_some()),
            ("range", c.range.is_some()),
            ("falloff", c.falloff.is_some()),
            ("flicker", c.flicker.is_some()),
            ("offset", c.x.is_some() || c.y.is_some() || c.z.is_some()),
            ("socket", c.socket.is_some()),
        ]
        .into_iter()
        .filter_map(|(name, set)| set.then_some(name))
        .collect()
    }
}

/// Every placed light of `map`, in its scenery's order.
pub fn spots(map: &UtcMap, lookup: &Lookup, sockets: &Sockets) -> Vec<Spot> {
    map.authoring
        .objects
        .iter()
        .filter(|o| o.visible)
        .filter_map(|o| {
            let definition = lookup.light(&o.asset).cloned();
            let light = LightChange::apply(o.light.as_ref(), definition.as_ref())?;
            let scenery = lookup.scenery(&o.asset).to_string();
            let (x, z) = (o.x as f32, o.z as f32);
            let base = match o.height_mode {
                HeightMode::Absolute => o.elevation as f32,
                _ => crate::map::tools::ground_at(map, x, z) + o.elevation as f32,
            };
            let socket = light
                .socket
                .as_ref()
                .and_then(|s| sockets.get(&(scenery.clone(), s.clone())))
                .map_or(Vec3::ZERO, |v| Vec3::from_array(*v));
            let local = socket + Vec3::new(light.x as f32, light.y as f32, light.z as f32);
            let turn = Quat::from_euler(
                glam::EulerRot::ZXY,
                o.roll as f32,
                o.pitch as f32,
                o.yaw as f32,
            );
            let scale = o.scale as f32;
            let at = Vec3::new(x, base, z) + turn * (local * scale);
            Some(Spot {
                id: o.id.clone(),
                asset: o.asset.clone(),
                scenery,
                ground: crate::map::tools::ground_at(map, at.x, at.z),
                reach: light.range as f32 * scale,
                at,
                light,
                definition,
                change: o.light.clone(),
            })
        })
        .collect()
}

/// The sockets the placed lights of `map` start from, found in the scenery's models:
/// `model` gives a scenery id's model, `find` a model's socket.
pub fn sockets(
    map: &UtcMap,
    lookup: &Lookup,
    model: impl Fn(&str) -> Option<String>,
    mut find: impl FnMut(&str, &str) -> Option<Vec3>,
) -> Sockets {
    let mut out = Sockets::new();
    for o in &map.authoring.objects {
        let definition = lookup.light(&o.asset);
        let Some(socket) = o
            .light
            .as_ref()
            .and_then(|c| c.socket.clone())
            .or_else(|| definition.and_then(|d| d.socket.clone()))
        else {
            continue;
        };
        let scenery = lookup.scenery(&o.asset).to_string();
        let key = (scenery.clone(), socket.clone());
        if out.contains_key(&key) {
            continue;
        }
        if let Some(at) = model(&scenery).and_then(|m| find(&m, &socket)) {
            out.insert(key, at.to_array());
        }
    }
    out
}

// --- Editing ---------------------------------------------------------------------------

/// One change to the selected lights.
#[derive(Debug, Clone, PartialEq)]
pub enum Field {
    Color(String),
    Intensity(f64),
    Range(f64),
    Falloff(LightFalloff),
    FlickerAmount(f64),
    FlickerRate(f64),
    /// Puts it out (`intensity: 0`).
    Out,
    /// Lights it again: its scenery's intensity, or 1 for a light of its own.
    Relight,
    /// Back to the scenery's colour, intensity, range, falloff and flicker.
    Reset,
}

impl Field {
    fn label(&self) -> &'static str {
        match self {
            Field::Color(_) => "Light colour",
            Field::Intensity(_) => "Light intensity",
            Field::Range(_) => "Light range",
            Field::Falloff(_) => "Light falloff",
            Field::FlickerAmount(_) => "Light flicker",
            Field::FlickerRate(_) => "Light flicker rate",
            Field::Out => "Put out",
            Field::Relight => "Relight",
            Field::Reset => "Reset lights",
        }
    }

    /// Changes dragged or typed fold into one undo step.
    fn continuous(&self) -> bool {
        matches!(
            self,
            Field::Color(_)
                | Field::Intensity(_)
                | Field::Range(_)
                | Field::FlickerAmount(_)
                | Field::FlickerRate(_)
        )
    }
}

/// A placement's change after `field`, of a light that is `now` with its scenery's
/// `definition`: only what differs from the definition (none when nothing does).
pub fn changed(
    definition: Option<&Light>,
    change: Option<&LightChange>,
    now: &Light,
    field: &Field,
) -> Option<LightChange> {
    let mut c = change.cloned().unwrap_or_default();
    match field {
        Field::Color(v) => c.color = Some(v.to_lowercase()),
        Field::Intensity(v) => c.intensity = Some(*v),
        Field::Range(v) => c.range = Some(*v),
        Field::Falloff(f) => c.falloff = Some(*f),
        Field::FlickerAmount(a) => {
            c.flicker = Some(LightFlicker {
                amount: *a,
                rate: now.flicker.map_or(FLICKER_RATE, |f| f.rate),
            })
        }
        Field::FlickerRate(r) => {
            c.flicker = Some(LightFlicker {
                amount: now.flicker.map_or(0.0, |f| f.amount),
                rate: *r,
            })
        }
        Field::Out => c.intensity = Some(0.0),
        Field::Relight => {
            if now.intensity <= 0.0 {
                c.intensity = match definition {
                    Some(d) if d.intensity > 0.0 => None,
                    _ => Some(1.0),
                };
            }
        }
        Field::Reset => {
            if definition.is_some() {
                c.color = None;
                c.intensity = None;
                c.range = None;
                c.falloff = None;
                c.flicker = None;
            }
        }
    }
    minimal(definition, c)
}

/// `c` without the fields that say what the definition already does.
fn minimal(definition: Option<&Light>, mut c: LightChange) -> Option<LightChange> {
    let same = |a: f64, b: f64| (a - b).abs() < 1e-9;
    let still = |f: &LightFlicker| f.amount <= 0.0;
    match definition {
        Some(d) => {
            if c.color
                .as_deref()
                .is_some_and(|v| v.eq_ignore_ascii_case(&d.color))
            {
                c.color = None;
            }
            if c.intensity.is_some_and(|v| same(v, d.intensity)) {
                c.intensity = None;
            }
            if c.range.is_some_and(|v| same(v, d.range)) {
                c.range = None;
            }
            if c.falloff == Some(d.falloff.unwrap_or_default()) {
                c.falloff = None;
            }
            if c.flicker.is_some_and(|f| match d.flicker {
                Some(g) => same(f.amount, g.amount) && same(f.rate, g.rate),
                None => still(&f),
            }) {
                c.flicker = None;
            }
            if c.x.is_some_and(|v| same(v, d.x)) {
                c.x = None;
            }
            if c.y.is_some_and(|v| same(v, d.y)) {
                c.y = None;
            }
            if c.z.is_some_and(|v| same(v, d.z)) {
                c.z = None;
            }
            if c.socket.is_some() && c.socket == d.socket {
                c.socket = None;
            }
        }
        // A light of its own keeps its colour, intensity and range (it needs them).
        None => {
            if c.flicker.as_ref().is_some_and(still) {
                c.flicker = None;
            }
            if c.falloff == Some(LightFalloff::default()) {
                c.falloff = None;
            }
        }
    }
    (c != LightChange::default()).then_some(c)
}

/// The commands that change the lights of `ids` among scenery.json's `objects` by
/// `fields` in turn; `light_of` gives an `asset`'s scenery light. Objects without a light
/// are left alone.
pub fn commands(
    document: &str,
    objects: &Value,
    light_of: impl Fn(&str) -> Option<Light>,
    ids: &[String],
    fields: &[Field],
) -> Vec<Command> {
    let wanted: BTreeSet<&str> = ids.iter().map(String::as_str).collect();
    let mut out = Vec::new();
    for (i, o) in objects.as_array().into_iter().flatten().enumerate() {
        if !o["id"].as_str().is_some_and(|id| wanted.contains(id)) {
            continue;
        }
        let definition = o["asset"].as_str().and_then(&light_of);
        let before: Option<LightChange> = o
            .get("light")
            .and_then(|v| serde_json::from_value(v.clone()).ok());
        let mut change = before.clone();
        for field in fields {
            let Some(now) = LightChange::apply(change.as_ref(), definition.as_ref()) else {
                break;
            };
            change = changed(definition.as_ref(), change.as_ref(), &now, field);
        }
        if LightChange::apply(before.as_ref(), definition.as_ref()).is_none() || change == before {
            continue;
        }
        let pointer = format!("/objects/{i}/light");
        out.push(match change {
            Some(c) => Command::Set {
                document: document.to_string(),
                pointer,
                value: serde_json::to_value(&c).unwrap_or(Value::Null),
                at: None,
            },
            None => Command::Remove {
                document: document.to_string(),
                pointer,
            },
        });
    }
    out
}

/// One undo step changing the lights of `ids` by `fields`.
pub fn edit(
    session: &Session,
    docs: &Docs,
    lookup: &Lookup,
    ids: &[String],
    fields: &[Field],
) -> Option<Edit> {
    let commands = commands(
        &session.path("scenery.json"),
        &docs.scenery["objects"],
        |asset| lookup.light(asset).cloned(),
        ids,
        fields,
    );
    if commands.is_empty() {
        return None;
    }
    let first = fields.first()?;
    let mut edit = step(session, first.label(), commands);
    if fields.len() == 1 && first.continuous() {
        edit.merge = Some(format!(
            "{} lights {} {} {}",
            session.root,
            first.label(),
            ids.len(),
            ids.first().map_or("", String::as_str)
        ));
    }
    Some(edit)
}

/// The commands that set (or, for `None`, remove) fields of map.json's
/// `landscape.environment.light` (`sunDirection`, `sunHeight`), leaving the rest of the
/// environment as it is; the light override goes when nothing is left in it.
pub fn sun_commands(document: &str, map: &Value, fields: &[(&str, Option<f64>)]) -> Vec<Command> {
    let set = |pointer: &str, value: Value| Command::Set {
        document: document.to_string(),
        pointer: pointer.to_string(),
        value,
        at: None,
    };
    let given: serde_json::Map<String, Value> = fields
        .iter()
        .filter_map(|(name, v)| Some((name.to_string(), json!((*v)?))))
        .collect();
    let environment = map
        .pointer("/landscape/environment")
        .filter(|v| v.is_object());
    let light = environment
        .and_then(|e| e.get("light"))
        .and_then(Value::as_object);
    match (environment, light) {
        (Some(_), Some(light)) => {
            let mut keys: BTreeSet<&str> = light.keys().map(String::as_str).collect();
            let mut out = Vec::new();
            for (name, value) in fields {
                let pointer = format!("/landscape/environment/light/{name}");
                match value {
                    Some(v) => {
                        keys.insert(name);
                        if light.get(*name).and_then(Value::as_f64) != Some(*v) {
                            out.push(set(&pointer, json!(v)));
                        }
                    }
                    None => {
                        if keys.remove(name) {
                            out.push(Command::Remove {
                                document: document.to_string(),
                                pointer,
                            });
                        }
                    }
                }
            }
            if keys.is_empty() {
                return vec![Command::Remove {
                    document: document.to_string(),
                    pointer: "/landscape/environment/light".into(),
                }];
            }
            out
        }
        _ if given.is_empty() => Vec::new(),
        (Some(_), None) => vec![set("/landscape/environment/light", Value::Object(given))],
        (None, _) => {
            // A map without its own environment: the defaults the map panel writes.
            let environment = json!({"hour": 12.0, "playing": true, "light": given});
            if map.get("landscape").is_some_and(Value::is_object) {
                vec![set("/landscape/environment", environment)]
            } else {
                vec![set("/landscape", json!({ "environment": environment }))]
            }
        }
    }
}

/// One undo step setting the sun's fields (`None` clears one: the atmosphere's again).
pub fn sun_edit(session: &Session, docs: &Docs, fields: &[(&str, Option<f64>)]) -> Option<Edit> {
    let commands = sun_commands(&session.path("map.json"), &docs.map, fields);
    if commands.is_empty() {
        return None;
    }
    let mut edit = step(session, "Sun", commands);
    if fields.iter().all(|(_, v)| v.is_some()) {
        edit.merge = Some(format!("{} sun", session.root));
    }
    Some(edit)
}

/// The sun at the map's hour.
#[derive(Debug, Clone, Copy)]
pub struct Sun {
    /// Degrees its orbit turns (`sunDirection`) and its height (`sunHeight`).
    pub direction: f32,
    pub height: f32,
    pub hour: f32,
    /// Towards the sun.
    pub towards: Vec3,
    /// Whether the map sets each of direction and height itself.
    pub own: (bool, bool),
}

impl Sun {
    /// The compass bearing it comes from (0 north, 90 east), degrees.
    pub fn bearing(&self) -> f32 {
        // +x is east, +z south.
        self.towards
            .x
            .atan2(-self.towards.z)
            .to_degrees()
            .rem_euclid(360.0)
    }

    /// Its elevation above the horizon, degrees.
    pub fn elevation(&self) -> f32 {
        self.towards.y.clamp(-1.0, 1.0).asin().to_degrees()
    }
}

/// The sun of `map` under `light` (its atmosphere's light with the map's overrides): the
/// map's own fields first, so an edit shows before its look is composed again.
pub fn sun_of(map: &UtcMap, light: Option<&canopy_render::environment::BiomeLight>) -> Option<Sun> {
    let environment = map.landscape.as_ref().map(|l| &l.environment);
    let own = environment.and_then(|e| e.light.as_ref());
    let direction = own
        .and_then(|l| l.sun_direction)
        .map(|v| v as f32)
        .or(light.map(|l| l.sun_direction))?;
    let height = own
        .and_then(|l| l.sun_height)
        .map(|v| v as f32)
        .or(light.map(|l| l.sun_height))?;
    let hour = environment.map_or(12.0, |e| e.hour as f32);
    Some(Sun {
        direction,
        height,
        hour,
        towards: canopy_render::environment::sun_direction(hour, direction, height),
        own: (
            own.is_some_and(|l| l.sun_direction.is_some()),
            own.is_some_and(|l| l.sun_height.is_some()),
        ),
    })
}

fn session_sun(session: &Session) -> Option<Sun> {
    let light = session.scene.as_ref().map(|s| s.light.biome.light);
    sun_of(session.map.as_ref()?, light.as_ref())
}

// --- The budget ------------------------------------------------------------------------

/// Whether a sphere touches the view of `planes` (normalised, inside positive).
fn in_view(planes: &[Vec4], center: Vec3, radius: f32) -> bool {
    planes
        .iter()
        .all(|p| p.truncate().dot(center) + p.w >= -radius)
}

/// The side and near planes of a view-projection whose depth runs −1 to 1 (the editor's).
fn view_planes(m: Mat4) -> [Vec4; 5] {
    let (r0, r1, r2, r3) = (m.row(0), m.row(1), m.row(2), m.row(3));
    [r3 + r0, r3 - r0, r3 + r1, r3 - r1, r3 + r2].map(|p| p / p.truncate().length().max(1e-6))
}

/// The game's view at its farthest zoom over flat ground at focus (0, 0): its planes and
/// where its corners meet the ground.
#[derive(Debug, Clone, Copy)]
pub struct GameView {
    planes: [Vec4; 6],
    pub corners: [Vec2; 4],
    /// The ground it sees round its focus: min x, max x, min z, max z.
    extent: [f32; 4],
}

impl GameView {
    pub fn farthest() -> Self {
        use canopy_render::camera::{FlatGround, GAME_ASPECT, RtsCamera, game_zoom};
        let mut camera = RtsCamera::new([0.0, 0.0], None);
        camera.set_zoom(game_zoom().1);
        let view = camera.view(GAME_ASPECT, &FlatGround);
        let inverse = view.view_projection.inverse();
        let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| {
            // Reverse-Z: depth 0 is the far plane.
            let far = inverse.project_point3(Vec3::new(x, y, 0.0));
            let dir = far - view.eye;
            // Where the corner's ray meets the ground (a ray above the horizon: far out).
            let p = if dir.y < -1e-6 {
                view.eye + dir * (-view.eye.y / dir.y)
            } else {
                view.eye + dir.normalize_or_zero() * view.far
            };
            Vec2::new(p.x - view.target.x, p.z - view.target.z)
        });
        let extent = corners.iter().fold(
            [f32::MAX, f32::MIN, f32::MAX, f32::MIN],
            |[x0, x1, z0, z1], c| [x0.min(c.x), x1.max(c.x), z0.min(c.y), z1.max(c.y)],
        );
        Self {
            planes: view.frustum(),
            corners,
            extent,
        }
    }
}

/// How many lights a game view at its farthest zoom holds with its focus over each
/// sample of the map, `step` cells apart.
#[derive(Debug, Clone, Default)]
pub struct Heat {
    pub step: f32,
    pub side: usize,
    pub counts: Vec<u16>,
}

impl Heat {
    /// The count at world (`x`, `z`).
    pub fn at(&self, x: f32, z: f32) -> u16 {
        if self.side == 0 {
            return 0;
        }
        let i = ((x / self.step) as isize).clamp(0, self.side as isize - 1) as usize;
        let j = ((z / self.step) as isize).clamp(0, self.side as isize - 1) as usize;
        self.counts[j * self.side + i]
    }

    /// The densest view: its count and its focus.
    pub fn densest(&self) -> Option<(u16, f32, f32)> {
        let (k, &n) = self
            .counts
            .iter()
            .enumerate()
            .max_by_key(|(k, n)| (**n, std::cmp::Reverse(*k)))?;
        let centre = |i: usize| (i as f32 + 0.5) * self.step;
        (n > 0).then(|| (n, centre(k % self.side), centre(k / self.side)))
    }
}

/// The heat of `spots` over a map of `size` cells: every sample's count of lit lights
/// whose reach a game view focused there touches (the ground taken as level round each
/// light, as the camera follows it).
pub fn heat(spots: &[Spot], size: u32, view: &GameView) -> Heat {
    let _span = tracing::info_span!("light_heat").entered();
    let step = (size as f32 / 128.0).max(4.0);
    let side = (size as f32 / step).ceil() as usize;
    let mut counts = vec![0u16; side * side];
    let [ex0, ex1, ez0, ez1] = view.extent;
    for s in spots.iter().filter(|s| !s.out() && s.reach > 0.0) {
        let lift = s.at.y - s.ground;
        // Some room for the light's height, which shifts where the view sees it.
        let margin = s.reach + lift.abs() * 2.0 + 4.0;
        let cell =
            |v: f32| ((v / step - 0.5).floor() as isize).clamp(0, side as isize - 1) as usize;
        let (i0, i1) = (cell(s.at.x - ex1 - margin), cell(s.at.x - ex0 + margin));
        let (j0, j1) = (cell(s.at.z - ez1 - margin), cell(s.at.z - ez0 + margin));
        for j in j0..=j1 {
            for i in i0..=i1 {
                let focus = Vec2::new((i as f32 + 0.5) * step, (j as f32 + 0.5) * step);
                let rel = Vec3::new(s.at.x - focus.x, lift, s.at.z - focus.y);
                if in_view(&view.planes, rel, s.reach) {
                    let n = &mut counts[j * side + i];
                    *n = n.saturating_add(1);
                }
            }
        }
    }
    Heat { step, side, counts }
}

// --- The view --------------------------------------------------------------------------

/// How bright a light's pool is at `t` of its reach, in display terms (0–1): Warcraft's
/// falloff fades evenly in display values, linear in light, physical as the inverse
/// square over the ground at the light's `height`.
fn shine(falloff: LightFalloff, t: f32, height: f32, reach: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match falloff {
        LightFalloff::Warcraft => 1.0 - t,
        LightFalloff::Linear => (1.0 - t).powf(1.0 / 2.2),
        LightFalloff::Physical => {
            let h = height.max(0.5);
            let d = t * reach;
            let window = (1.0 - t.powi(4)).clamp(0.0, 1.0).powi(2);
            (window * h * h / (d * d + h * h)).powf(1.0 / 2.2)
        }
    }
}

/// The spots of the open map, its lights' scenery and sockets as the scene found them.
fn session_spots(session: &Session, content: &Content) -> Vec<Spot> {
    let Some(map) = session.map.as_ref() else {
        return Vec::new();
    };
    let empty = Sockets::new();
    let sockets = session
        .scene
        .as_ref()
        .map_or(&empty, |s| &s.built.light_sockets);
    spots(map, &Lookup::new(content), sockets)
}

/// The view's part of the layer, over the map: the heat tint, every light's pool, reach
/// and marker, the selection, the box being dragged, the sun, and the budget's numbers.
/// The sun's marker is a widget: a click selects it, a drag turns and raises it.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    ui: &mut Ui,
    session: &mut Session,
    content: Option<&Content>,
    docs: Option<&Docs>,
    painter: &egui::Painter,
    view_projection: Mat4,
    rect: Rect,
    hit: Option<Vec3>,
    dragging: Option<Rect>,
    edits: &mut Vec<Edit>,
) {
    let tool = session.blocks.tool == super::BlockTool::Lights;
    let map_shown = session.blocks.category == super::toolbar::Category::Map;
    if !tool && !session.blocks.lights.shown {
        if map_shown {
            draw_sun(ui, session, docs, painter, view_projection, rect, edits);
        }
        return;
    }
    let Some(content) = content else {
        return;
    };
    let spots = session_spots(session, content);
    let Some(map) = session.map.as_ref() else {
        return;
    };
    let _span = tracing::info_span!("map_lights").entered();
    // The selection keeps only lights that are still there.
    let state = &mut session.blocks.lights;
    state
        .selection
        .retain(|id| spots.iter().any(|s| &s.id == id));
    let to = |p: Vec3| project(view_projection, rect, p);
    let ground = |x: f32, z: f32| crate::map::tools::ground_at(map, x, z);
    let on_ground = |x: f32, z: f32, lift: f32| Vec3::new(x, ground(x, z) + lift, z);
    // The heat tint, under everything.
    if state.budget {
        let fresh = state
            .heat
            .as_ref()
            .is_some_and(|(at, size, _)| *at == session.loaded_at && *size == map.size);
        if !fresh {
            state.heat = Some((
                session.loaded_at,
                map.size,
                heat(&spots, map.size, &GameView::farthest()),
            ));
        }
        if let Some((_, _, heat)) = &state.heat {
            let from = BUDGET as f32 / 4.0;
            for j in 0..heat.side {
                for i in 0..heat.side {
                    let n = heat.counts[j * heat.side + i] as f32;
                    if n < from {
                        continue;
                    }
                    let (x0, z0) = (i as f32 * heat.step, j as f32 * heat.step);
                    let (x1, z1) = (x0 + heat.step, z0 + heat.step);
                    let quad: Vec<Pos2> = [(x0, z0), (x1, z0), (x1, z1), (x0, z1)]
                        .into_iter()
                        .filter_map(|(x, z)| to(on_ground(x, z, 0.12)))
                        .collect();
                    if quad.len() != 4 || !quad.iter().any(|p| rect.contains(*p)) {
                        continue;
                    }
                    let ratio = n / BUDGET as f32;
                    let color = if ratio >= 1.0 {
                        Color32::from_rgba_unmultiplied(255, 40, 70, 165)
                    } else {
                        // Yellow at a quarter of the budget to orange at all of it.
                        let k = ((ratio - 0.25) / 0.75).clamp(0.0, 1.0);
                        Color32::from_rgba_unmultiplied(
                            255,
                            (235.0 - 95.0 * k) as u8,
                            (70.0 - 40.0 * k) as u8,
                            (55.0 + 80.0 * k) as u8,
                        )
                    };
                    // A mesh: the quad's winding on screen may run either way.
                    let mut mesh = egui::Mesh::default();
                    for q in quad {
                        mesh.colored_vertex(q, color);
                    }
                    mesh.add_triangle(0, 1, 2);
                    mesh.add_triangle(0, 2, 3);
                    painter.add(egui::Shape::mesh(mesh));
                }
            }
        }
    }
    // Which lights draw: those whose reach comes near the view.
    let shown: Vec<(usize, Pos2, f32)> = spots
        .iter()
        .enumerate()
        .filter_map(|(k, s)| {
            let centre = to(Vec3::new(s.at.x, s.ground, s.at.z))?;
            let edge = to(on_ground(s.at.x + s.reach.max(0.5), s.at.z, 0.0))?;
            let radius = centre.distance(edge);
            rect.expand(radius + 12.0)
                .contains(centre)
                .then_some((k, centre, radius))
        })
        .collect();
    let selected = |s: &Spot| state.selection.contains(&s.id);
    let ring = |s: &Spot, r: f32, stroke: Stroke, dashed: bool| {
        let n = 40;
        let points: Vec<Option<Pos2>> = (0..=n)
            .map(|k| {
                let a = k as f32 / n as f32 * std::f32::consts::TAU;
                let p = Vec2::new(s.at.x, s.at.z) + Vec2::from_angle(a) * r;
                to(on_ground(p.x, p.y, 0.1))
            })
            .collect();
        for (k, pair) in points.windows(2).enumerate() {
            if dashed && k % 2 == 1 {
                continue;
            }
            if let (Some(a), Some(b)) = (pair[0], pair[1]) {
                painter.line_segment([a, b], stroke);
            }
        }
    };
    // Pools: how each lit light fades over its reach, in its colour (not over the heat
    // tint, which they would hide).
    for &(k, _, radius) in &shown {
        let s = &spots[k];
        if s.out() || radius < 6.0 || state.budget {
            continue;
        }
        let [r, g, b] = s.rgb();
        let strength = (s.light.intensity / (s.light.intensity + 0.3)) as f32;
        let falloff = s.light.falloff.unwrap_or_default();
        let lift = s.at.y - s.ground;
        let (bands, n) = (4, 28);
        let mut mesh = egui::Mesh::default();
        let color = |t: f32| {
            let a = 78.0 * strength * shine(falloff, t, lift, s.reach);
            Color32::from_rgba_unmultiplied(r, g, b, a as u8)
        };
        let Some(c) = to(on_ground(s.at.x, s.at.z, 0.08)) else {
            continue;
        };
        mesh.colored_vertex(c, color(0.0));
        let mut whole = true;
        for band in 1..=bands {
            let t = band as f32 / bands as f32;
            for k in 0..n {
                let a = k as f32 / n as f32 * std::f32::consts::TAU;
                let p = Vec2::new(s.at.x, s.at.z) + Vec2::from_angle(a) * s.reach * t;
                match to(on_ground(p.x, p.y, 0.08)) {
                    Some(q) => mesh.colored_vertex(q, color(t)),
                    None => whole = false,
                }
            }
        }
        if !whole {
            continue;
        }
        let n = n as u32;
        for k in 0..n {
            mesh.add_triangle(0, 1 + k, 1 + (k + 1) % n);
        }
        for band in 1..bands as u32 {
            let (inner, outer) = (1 + (band - 1) * n, 1 + band * n);
            for k in 0..n {
                let k1 = (k + 1) % n;
                mesh.add_triangle(inner + k, outer + k, outer + k1);
                mesh.add_triangle(inner + k, outer + k1, inner + k1);
            }
        }
        painter.add(egui::Shape::mesh(mesh));
    }
    // Reach rings: in the light's colour, dashed grey when it is out, gold when selected.
    for &(k, _, radius) in &shown {
        let s = &spots[k];
        if radius < 3.0 && !selected(s) {
            continue;
        }
        let [r, g, b] = s.rgb();
        // Faint over the heat tint.
        let alpha = if state.budget { 90 } else { 210 };
        if selected(s) {
            ring(s, s.reach, Stroke::new(2.5, GOLD), false);
        } else if s.out() {
            ring(s, s.reach, Stroke::new(1.2, FAINT), true);
        } else {
            ring(
                s,
                s.reach,
                Stroke::new(1.4, Color32::from_rgba_unmultiplied(r, g, b, alpha)),
                false,
            );
        }
    }
    // The light under the pointer (Lights only).
    let hovered = hit
        .filter(|_| tool && dragging.is_none())
        .and_then(|_| ui.input(|i| i.pointer.hover_pos()))
        .and_then(|p| {
            shown
                .iter()
                .filter_map(|&(k, centre, _)| {
                    let marker = to(spots[k].at)?;
                    let d = marker.distance(p).min(centre.distance(p));
                    (d <= PICK_POINTS).then_some((d, k))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, k)| k)
        });
    // Markers: a stem from the ground to the light, a dot in its colour.
    for &(k, centre, _) in &shown {
        let s = &spots[k];
        let Some(marker) = to(s.at) else {
            continue;
        };
        let [r, g, b] = s.rgb();
        let lit = Color32::from_rgb(r, g, b);
        painter.line_segment(
            [centre, marker],
            Stroke::new(1.0, Color32::from_white_alpha(70)),
        );
        let on = selected(s);
        if s.out() {
            painter.circle(
                marker,
                4.5,
                Color32::from_black_alpha(160),
                Stroke::new(1.5, FAINT),
            );
        } else {
            painter.circle(
                marker,
                if on { 5.5 } else { 4.5 },
                lit,
                Stroke::new(1.5, Color32::from_black_alpha(170)),
            );
        }
        if on {
            painter.circle_stroke(marker, 9.0, Stroke::new(2.0, GOLD));
        } else if hovered == Some(k) {
            painter.circle_stroke(
                marker,
                9.0,
                Stroke::new(1.5, Color32::from_white_alpha(200)),
            );
        }
    }
    if let [id] = state.selection.as_slice()
        && let Some(s) = spots.iter().find(|s| &s.id == id)
        && let Some(p) = to(s.at)
    {
        painter.text(
            p + vec2(0.0, -14.0),
            egui::Align2::CENTER_BOTTOM,
            id,
            egui::FontId::proportional(11.0),
            GOLD,
        );
    }
    // The box being dragged.
    if let Some(area) = dragging.filter(|_| tool) {
        painter.rect(
            area,
            2,
            Color32::from_rgba_unmultiplied(255, 214, 120, 18),
            Stroke::new(1.0, GOLD),
            egui::StrokeKind::Inside,
        );
    }
    // Lights reaching the view (what the renderer would choose from).
    let planes = view_planes(view_projection);
    state.in_view = spots
        .iter()
        .filter(|s| !s.out() && in_view(&planes, s.at, s.reach))
        .count();
    if state.budget {
        let mut text = format!("{} lights in view  ·  budget {BUDGET}", state.in_view);
        if let Some((n, _, _)) = state.heat.as_ref().and_then(|h| h.2.densest()) {
            text += &format!("  ·  densest game view {n}");
        }
        let color = if state.in_view > BUDGET { ERROR } else { TEXT };
        let galley = painter.layout_no_wrap(text, egui::FontId::proportional(12.0), color);
        let at = rect.right_top() + vec2(-18.0 - galley.size().x, 16.0);
        painter.rect_filled(
            Rect::from_min_size(at - vec2(6.0, 4.0), galley.size() + vec2(12.0, 8.0)),
            6,
            Color32::from_black_alpha(170),
        );
        painter.galley(at, galley, color);
        // A game view at its farthest zoom round the pointer, with what it holds.
        if let (Some(p), Some((_, _, heat))) = (hit, state.heat.as_ref())
            && dragging.is_none()
        {
            let view = GameView::farthest();
            let corners: Vec<Vec2> = view
                .corners
                .iter()
                .map(|c| Vec2::new(p.x, p.z) + *c)
                .collect();
            let mut line = Vec::new();
            for k in 0..4 {
                let (a, b) = (corners[k], corners[(k + 1) % 4]);
                for m in 0..=12 {
                    let q = a.lerp(b, m as f32 / 12.0);
                    line.extend(to(on_ground(q.x, q.y, 0.2)));
                }
            }
            painter.add(egui::Shape::closed_line(
                line,
                Stroke::new(1.2, Color32::from_white_alpha(150)),
            ));
            let n = heat.at(p.x, p.z);
            if let Some(at) = to(on_ground(p.x, p.z, 0.2)) {
                let color = if n as usize > BUDGET { ERROR } else { TEXT };
                let galley = painter.layout_no_wrap(
                    format!("{n} in a game view"),
                    egui::FontId::proportional(11.5),
                    color,
                );
                let at = at + vec2(12.0, 12.0);
                painter.rect_filled(
                    Rect::from_min_size(at - vec2(5.0, 3.0), galley.size() + vec2(10.0, 6.0)),
                    5,
                    Color32::from_black_alpha(170),
                );
                painter.galley(at, galley, color);
            }
        }
    }
    if map_shown {
        draw_sun(ui, session, docs, painter, view_projection, rect, edits);
    }
}

/// The sun over the view while Map's panel shows (D142): from the focus towards where it
/// stands at the map's hour; dragged sideways it turns, up and down it rises.
fn draw_sun(
    ui: &mut Ui,
    session: &mut Session,
    docs: Option<&Docs>,
    painter: &egui::Painter,
    view_projection: Mat4,
    rect: Rect,
    edits: &mut Vec<Edit>,
) {
    let Some(map) = session.map.as_ref() else {
        return;
    };
    let to = |p: Vec3| project(view_projection, rect, p);
    let ground = |x: f32, z: f32| crate::map::tools::ground_at(map, x, z);
    let on_ground = |x: f32, z: f32, lift: f32| Vec3::new(x, ground(x, z) + lift, z);
    let Some(sun) = session_sun(session) else {
        return;
    };
    let camera = session.camera;
    let target = on_ground(camera.focus[0], camera.focus[1], 0.0);
    let (Some(base), Some(mut disc)) = (
        to(target),
        to(target + sun.towards * camera.distance * 0.32),
    ) else {
        return;
    };
    let inner = rect.shrink(28.0);
    if !inner.contains(disc) {
        // Kept inside the view, along its way from the focus.
        let d = disc - base;
        let mut t = 1.0f32;
        for (v, lo, hi, b) in [
            (d.x, inner.left(), inner.right(), base.x),
            (d.y, inner.top(), inner.bottom(), base.y),
        ] {
            if v.abs() > 1e-3 {
                let edge = if v > 0.0 { hi } else { lo };
                t = t.min(((edge - b) / v).max(0.0));
            }
        }
        disc = base + d * t;
    }
    let on = true;
    let gold = Color32::from_rgb(255, 196, 92);
    let color = if on { GOLD } else { gold };
    // Where shadows fall: away from the sun, along the ground.
    let flat = Vec2::new(sun.towards.x, sun.towards.z).normalize_or_zero();
    if let Some(shadow) = to(on_ground(
        target.x - flat.x * camera.distance * 0.12,
        target.z - flat.y * camera.distance * 0.12,
        0.1,
    )) {
        painter.arrow(
            base,
            shadow - base,
            Stroke::new(1.5, Color32::from_rgba_unmultiplied(255, 196, 92, 140)),
        );
    }
    painter.line_segment(
        [base, disc],
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 196, 92, 120)),
    );
    painter.circle(
        disc,
        if on { 12.0 } else { 10.0 },
        color,
        Stroke::new(1.5, Color32::from_black_alpha(170)),
    );
    for k in 0..8 {
        let a = Vec2::from_angle(k as f32 / 8.0 * std::f32::consts::TAU);
        let (a, b) = (disc + vec2(a.x, a.y) * 15.0, disc + vec2(a.x, a.y) * 20.0);
        painter.line_segment([a, b], Stroke::new(2.0, color));
    }
    if on {
        painter.circle_stroke(disc, 24.0, Stroke::new(2.0, GOLD));
    }
    let hours = sun.hour.rem_euclid(24.0);
    painter.text(
        disc + vec2(0.0, 26.0),
        egui::Align2::CENTER_TOP,
        format!(
            "Sun  {:02}:{:02}",
            hours.floor() as u32,
            (hours.fract() * 60.0).round() as u32 % 60
        ),
        egui::FontId::proportional(11.0),
        color,
    );
    let response = ui.interact(
        Rect::from_center_size(disc, vec2(44.0, 44.0)),
        egui::Id::new(("light-sun", &session.root)),
        Sense::click_and_drag(),
    );
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, "Sun"));
    let response = response.on_hover_text(
        "The sun at the map's hour: drag sideways to turn it, up and down to raise it",
    );
    if response.dragged()
        && let Some(docs) = docs
    {
        let d = response.drag_delta();
        if d != egui::Vec2::ZERO {
            let direction = wrap_degrees(f64::from(sun.direction + d.x * 0.5));
            let height = (f64::from(sun.height - d.y * 0.25)).clamp(15.0, 85.0);
            edits.extend(sun_edit(
                session,
                docs,
                &[
                    ("sunDirection", Some(round(direction, 1))),
                    ("sunHeight", Some(round(height, 1))),
                ],
            ));
        }
    }
}

fn wrap_degrees(v: f64) -> f64 {
    (v + 180.0).rem_euclid(360.0) - 180.0
}

fn round(v: f64, decimals: i32) -> f64 {
    let k = 10f64.powi(decimals);
    (v * k).round() / k
}

/// A click (`from` = `to`) or a box dragged from `from` to `to` with Lights: picks the
/// light nearest the click, or every light in the box; Shift adds (a click on a selected
/// light takes it away).
#[allow(clippy::too_many_arguments)]
pub fn pick(
    session: &mut Session,
    content: Option<&Content>,
    view_projection: Mat4,
    rect: Rect,
    from: Pos2,
    to: Pos2,
    dragged: bool,
    adding: bool,
) {
    let Some(content) = content else {
        return;
    };
    let spots = session_spots(session, content);
    let project = |p: Vec3| project(view_projection, rect, p);
    let points: Vec<(String, Option<Pos2>, Option<Pos2>)> = spots
        .iter()
        .map(|s| {
            (
                s.id.clone(),
                project(s.at),
                project(Vec3::new(s.at.x, s.ground, s.at.z)),
            )
        })
        .collect();
    let state = &mut session.blocks.lights;
    state.sun = false;
    if dragged {
        let area = Rect::from_two_pos(from, to);
        let inside = points
            .iter()
            .filter(|(_, a, b)| {
                a.is_some_and(|p| area.contains(p)) || b.is_some_and(|p| area.contains(p))
            })
            .map(|(id, _, _)| id.clone());
        if !adding {
            state.selection.clear();
        }
        for id in inside.collect::<Vec<_>>() {
            if !state.selection.contains(&id) {
                state.selection.push(id);
            }
        }
        return;
    }
    let nearest = points
        .iter()
        .filter_map(|(id, a, b)| {
            let d = [a, b]
                .into_iter()
                .flatten()
                .map(|p| p.distance(from))
                .fold(f32::MAX, f32::min);
            (d <= PICK_POINTS).then_some((d, id))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, id)| id.clone());
    match nearest {
        Some(id) if adding => match state.selection.iter().position(|s| *s == id) {
            Some(i) => {
                state.selection.remove(i);
            }
            None => state.selection.push(id),
        },
        Some(id) => state.selection = vec![id],
        None if !adding => state.selection.clear(),
        None => {}
    }
}

// --- The panel -------------------------------------------------------------------------

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(14.0);
    ui.label(crate::widgets::eyebrow(title));
    ui.add_space(4.0);
}

/// A row's label, marked when the placements set it themselves.
fn label(ui: &mut Ui, name: &str, own: bool) {
    ui.label(RichText::new(name).size(11.5).color(SOFT));
    if own {
        let (rect, response) = ui.allocate_exact_size(vec2(8.0, 12.0), Sense::hover());
        ui.painter().circle_filled(rect.center(), 2.5, GOLD);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Label, true, "Set by the placement")
        });
        response.on_hover_text("Set by the placement (its scenery's light otherwise)");
    }
}

/// A number for every selected light: their value, or "mixed" until it is changed.
#[allow(clippy::too_many_arguments)]
fn number(
    ui: &mut Ui,
    name: &str,
    values: &[f64],
    own: bool,
    range: std::ops::RangeInclusive<f64>,
    speed: f64,
    decimals: i32,
    suffix: &str,
) -> Option<f64> {
    let first = *values.first()?;
    let mixed = values.iter().any(|v| (v - first).abs() > 1e-9);
    let mut v = first;
    ui.horizontal(|ui| {
        label(ui, name, own);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let suffix = suffix.to_string();
            ui.add(
                egui::DragValue::new(&mut v)
                    .range(range)
                    .speed(speed)
                    .max_decimals(decimals as usize)
                    .custom_formatter(move |n, _| {
                        if mixed && n == first {
                            "mixed".into()
                        } else {
                            format!("{}{suffix}", round(n, decimals))
                        }
                    }),
            );
        });
    });
    (v != first).then(|| round(v, decimals))
}

/// The map's panel while Lights is the tool: the sun, the selected lights, or the layer's
/// numbers and how to pick.
pub fn panel(
    ui: &mut Ui,
    session: &mut Session,
    content: &Content,
    docs: Option<&Docs>,
    edits: &mut Vec<Edit>,
) {
    let spots = session_spots(session, content);
    let selection = session.blocks.lights.selection.clone();
    let chosen: Vec<&Spot> = spots.iter().filter(|s| selection.contains(&s.id)).collect();
    if chosen.is_empty() {
        overview(ui, session, &spots);
        return;
    }
    let lookup = Lookup::new(content);
    let mut fields = Vec::new();
    match chosen.as_slice() {
        [one] => {
            let name = session
                .blocks
                .catalog
                .find(&super::Placing::Scenery(one.asset.clone()))
                .map_or(one.scenery.clone(), |e| e.name.clone());
            ui.label(RichText::new(name).size(15.0).color(TEXT).strong());
            ui.label(RichText::new(&one.id).size(11.5).color(MUTED));
        }
        many => {
            ui.label(
                RichText::new(format!("{} lights", many.len()))
                    .size(15.0)
                    .color(TEXT)
                    .strong(),
            );
            let kinds: BTreeSet<&str> = many.iter().map(|s| s.scenery.as_str()).collect();
            ui.label(
                RichText::new(match kinds.len() {
                    1 => "one kind of scenery".to_string(),
                    n => format!("{n} kinds of scenery"),
                })
                .size(11.5)
                .color(MUTED),
            );
        }
    }
    let own = |field: &str| chosen.iter().any(|s| s.own().contains(&field));
    section(ui, "Light");
    // Colour.
    let colors: BTreeSet<[u8; 3]> = chosen.iter().map(|s| s.rgb()).collect();
    let mut rgb = chosen[0].rgb();
    ui.horizontal(|ui| {
        label(ui, "Colour", own("color"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let response = egui::widgets::color_picker::color_edit_button_srgb(ui, &mut rgb);
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::ColorButton, true, "Light colour")
            });
            ui.label(
                RichText::new(if colors.len() > 1 {
                    "mixed".to_string()
                } else {
                    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
                })
                .size(11.5)
                .color(MUTED),
            );
        });
    });
    if rgb != chosen[0].rgb() {
        fields.push(Field::Color(format!(
            "#{:02x}{:02x}{:02x}",
            rgb[0], rgb[1], rgb[2]
        )));
    }
    let values = |f: fn(&Spot) -> f64| chosen.iter().map(|s| f(s)).collect::<Vec<f64>>();
    if let Some(v) = number(
        ui,
        "Intensity",
        &values(|s| s.light.intensity),
        own("intensity"),
        0.0..=scenery_look::LIGHT_INTENSITY_MAX,
        0.01,
        2,
        "",
    ) {
        fields.push(Field::Intensity(v));
    }
    if let Some(v) = number(
        ui,
        "Range",
        &values(|s| s.light.range),
        own("range"),
        0.1..=scenery_look::LIGHT_RANGE_MAX,
        0.05,
        2,
        " m",
    ) {
        fields.push(Field::Range(v));
    }
    // Falloff.
    let falloffs: BTreeSet<u8> = chosen
        .iter()
        .map(|s| s.light.falloff.unwrap_or_default() as u8)
        .collect();
    ui.horizontal(|ui| {
        label(ui, "Falloff", own("falloff"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            for (falloff, name, hint) in [
                (
                    LightFalloff::Physical,
                    "Physical",
                    "The spells' inverse square: a hot heart, a quick fade",
                ),
                (
                    LightFalloff::Linear,
                    "Linear",
                    "Fades evenly in light: broad, soft pools",
                ),
                (
                    LightFalloff::Warcraft,
                    "Warcraft",
                    "Warcraft III's: tight pools with bright hearts (the default)",
                ),
            ] {
                let on = falloffs.len() == 1 && falloffs.contains(&(falloff as u8));
                if ui
                    .selectable_label(on, RichText::new(name).size(11.5))
                    .on_hover_text(hint)
                    .clicked()
                    && !on
                {
                    fields.push(Field::Falloff(falloff));
                }
            }
        });
    });
    section(ui, "Flicker");
    if let Some(v) = number(
        ui,
        "Amount",
        &values(|s| s.light.flicker.map_or(0.0, |f| f.amount)),
        own("flicker"),
        0.0..=1.0,
        0.01,
        2,
        "",
    ) {
        fields.push(Field::FlickerAmount(v));
    }
    if let Some(v) = number(
        ui,
        "Rate",
        &values(|s| s.light.flicker.map_or(FLICKER_RATE, |f| f.rate)),
        own("flicker"),
        0.1..=30.0,
        0.05,
        2,
        " /s",
    ) {
        fields.push(Field::FlickerRate(v));
    }
    ui.add_space(12.0);
    let out = chosen.iter().filter(|s| s.out()).count();
    ui.horizontal(|ui| {
        if out < chosen.len()
            && ui
                .button("Put out")
                .on_hover_text("Intensity 0: the light stays, dark")
                .clicked()
        {
            fields.push(Field::Out);
        }
        if out > 0 && ui.button("Relight").clicked() {
            fields.push(Field::Relight);
        }
        let resettable = chosen.iter().any(|s| {
            s.definition.is_some()
                && s.own()
                    .iter()
                    .any(|f| ["color", "intensity", "range", "falloff", "flicker"].contains(f))
        });
        if resettable
            && ui
                .button("Reset")
                .on_hover_text("Back to the scenery's own light")
                .clicked()
        {
            fields.push(Field::Reset);
        }
    });
    if let [one] = chosen.as_slice() {
        section(ui, "Placement");
        let row = |ui: &mut Ui, name: &str, value: String| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).size(11.5).color(MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(value).size(12.0).color(TEXT));
                });
            });
        };
        row(ui, "Cell", format!("{:.1} , {:.1}", one.at.x, one.at.z));
        row(ui, "Height", format!("{:.1} m", one.at.y - one.ground));
        row(ui, "Reach", format!("{:.1} m", one.reach));
        if let Some(d) = &one.definition {
            row(
                ui,
                "Scenery's light",
                format!("{}  ·  {}  ·  {} m", d.color, d.intensity, d.range),
            );
        } else {
            row(ui, "Scenery's light", "none: its own".into());
        }
    }
    if !fields.is_empty()
        && let Some(docs) = docs
    {
        edits.extend(edit(session, docs, &lookup, &selection, &fields));
    }
}

/// With nothing picked: the map's lights, the budget, the sun, how to pick.
fn overview(ui: &mut Ui, session: &mut Session, spots: &[Spot]) {
    ui.label(RichText::new("Lights").size(15.0).color(TEXT).strong());
    ui.label(
        RichText::new("Click a light or the sun; drag a box round several; Shift adds")
            .size(11.5)
            .color(MUTED),
    );
    let row = |ui: &mut Ui, name: &str, value: String| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(name).size(11.5).color(MUTED));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(value).size(12.0).color(TEXT));
            });
        });
    };
    section(ui, "Map");
    let out = spots.iter().filter(|s| s.out()).count();
    row(ui, "Placed lights", spots.len().to_string());
    row(ui, "Out", out.to_string());
    let kinds: BTreeSet<&str> = spots.iter().map(|s| s.scenery.as_str()).collect();
    row(ui, "Kinds of scenery", kinds.len().to_string());
    section(ui, "Budget");
    let state = &mut session.blocks.lights;
    row(ui, "In view", state.in_view.to_string());
    row(ui, "Kept in a view", BUDGET.to_string());
    if let Some((n, x, z)) = state.heat.as_ref().and_then(|h| h.2.densest()) {
        row(ui, "Densest game view", format!("{n} at {x:.0} , {z:.0}"));
    }
}

/// The budget overlay's switch, over the Lights panel.
pub fn budget_switch(ui: &mut Ui, session: &mut Session) {
    let state = &mut session.blocks.lights;
    if ui
        .selectable_label(state.budget, "Budget overlay")
        .on_hover_text(
            "Lights in view against the budget; tinted where a game view would hold many",
        )
        .clicked()
    {
        state.budget = !state.budget;
    }
}

/// The sun in Map's panel (D142): where it comes from at the map's hour, its direction
/// and height as the map's own light fields, and back to the atmosphere's.
pub fn sun_fields(ui: &mut Ui, session: &mut Session, docs: Option<&Docs>, edits: &mut Vec<Edit>) {
    let Some(sun) = session_sun(session) else {
        ui.label(RichText::new("The map's look is still loading").color(MUTED));
        return;
    };
    let hours = sun.hour.rem_euclid(24.0);
    const COMPASS: [&str; 8] = [
        "north",
        "north-east",
        "east",
        "south-east",
        "south",
        "south-west",
        "west",
        "north-west",
    ];
    let bearing = sun.bearing();
    ui.label(
        RichText::new(format!(
            "At {:02}:{:02} from the {}, {:.0}° up",
            hours.floor() as u32,
            (hours.fract() * 60.0).round() as u32 % 60,
            COMPASS[((bearing / 45.0).round() as usize) % 8],
            sun.elevation()
        ))
        .size(11.5)
        .color(MUTED),
    );
    let mut fields: Vec<(&str, Option<f64>)> = Vec::new();
    if let Some(v) = number(
        ui,
        "Direction",
        &[round(f64::from(sun.direction), 1)],
        sun.own.0,
        SUN_DIRECTION,
        0.5,
        1,
        "°",
    ) {
        fields.push(("sunDirection", Some(v)));
    }
    if let Some(v) = number(
        ui,
        "Height",
        &[round(f64::from(sun.height), 1)],
        sun.own.1,
        SUN_HEIGHT,
        0.25,
        1,
        "",
    ) {
        fields.push(("sunHeight", Some(v)));
    }
    ui.label(
        RichText::new("Direction turns the sun's daily path; height 60 keeps it as it is")
            .size(11.0)
            .color(FAINT),
    );
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        if (sun.own.0 || sun.own.1)
            && ui
                .button("Atmosphere's")
                .on_hover_text("Back to the atmosphere's sun")
                .clicked()
        {
            fields = vec![("sunDirection", None), ("sunHeight", None)];
        }
    });
    if !fields.is_empty()
        && let Some(docs) = docs
    {
        edits.extend(sun_edit(session, docs, &fields));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lantern() -> Light {
        Light {
            x: 0.0,
            y: 2.0,
            z: 0.0,
            color: "#ff8800".into(),
            intensity: 0.8,
            range: 8.0,
            falloff: None,
            socket: None,
            flicker: None,
        }
    }

    fn objects() -> Value {
        json!([
            {"id": "a", "asset": "lamp", "x": 10.0, "z": 10.0},
            {"id": "b", "asset": "lamp", "x": 20.0, "z": 10.0,
             "light": {"color": "#3366ff", "intensity": 1.5}},
            {"id": "rock", "asset": "stone", "x": 30.0, "z": 10.0},
            {"id": "own", "asset": "stone", "x": 40.0, "z": 10.0,
             "light": {"color": "#ffffff", "intensity": 2.0, "range": 6.0}},
        ])
    }

    fn light_of(asset: &str) -> Option<Light> {
        (asset == "lamp").then(lantern)
    }

    fn set_value<'a>(commands: &'a [Command], pointer: &str) -> Option<&'a Value> {
        commands.iter().find_map(|c| match c {
            Command::Set {
                pointer: p, value, ..
            } if p == pointer => Some(value),
            _ => None,
        })
    }

    #[test]
    fn a_change_to_many_lights_keeps_only_what_differs_from_their_scenery() {
        let ids: Vec<String> = ["a", "b", "rock", "own"].map(String::from).to_vec();
        // The scenery's own colour: a needs nothing, b drops its colour, the rock has no
        // light, the light of its own keeps a whole light.
        let c = commands(
            "s.json",
            &objects(),
            light_of,
            &ids,
            &[Field::Color("#FF8800".into())],
        );
        assert_eq!(c.len(), 2, "{c:?}");
        assert_eq!(
            set_value(&c, "/objects/1/light"),
            Some(&json!({"intensity": 1.5}))
        );
        assert_eq!(
            set_value(&c, "/objects/3/light"),
            Some(&json!({"color": "#ff8800", "intensity": 2.0, "range": 6.0}))
        );
        // A range for all: an override on both lamps, none on the rock.
        let c = commands("s.json", &objects(), light_of, &ids, &[Field::Range(12.0)]);
        assert_eq!(c.len(), 3);
        assert_eq!(
            set_value(&c, "/objects/0/light"),
            Some(&json!({"range": 12.0}))
        );
        // b back to its scenery's light: its override goes.
        let c = commands(
            "s.json",
            &objects(),
            light_of,
            &["b".to_string()],
            &[Field::Reset],
        );
        assert!(
            matches!(&c[..], [Command::Remove { pointer, .. }] if pointer == "/objects/1/light")
        );
    }

    #[test]
    fn putting_out_and_relighting() {
        let def = lantern();
        let out = changed(Some(&def), None, &def, &Field::Out).unwrap();
        assert_eq!(out.intensity, Some(0.0));
        let dark = LightChange::apply(Some(&out), Some(&def)).unwrap();
        // Relit, a scenery light needs no override again.
        assert_eq!(
            changed(Some(&def), Some(&out), &dark, &Field::Relight),
            None
        );
        // A light of its own comes back at 1.
        let own = LightChange {
            color: Some("#ffffff".into()),
            intensity: Some(0.0),
            range: Some(5.0),
            ..Default::default()
        };
        let now = LightChange::apply(Some(&own), None).unwrap();
        let lit = changed(None, Some(&own), &now, &Field::Relight).unwrap();
        assert_eq!(lit.intensity, Some(1.0));
        // A flicker that stills to nothing is no override.
        let flick = changed(Some(&def), None, &def, &Field::FlickerAmount(0.3)).unwrap();
        assert_eq!(flick.flicker.map(|f| f.rate), Some(FLICKER_RATE));
        let now = LightChange::apply(Some(&flick), Some(&def)).unwrap();
        assert_eq!(
            changed(Some(&def), Some(&flick), &now, &Field::FlickerAmount(0.0)),
            None
        );
    }

    #[test]
    fn the_sun_writes_only_its_own_fields() {
        let map = json!({"landscape": {"environment": {
            "hour": 18.0, "playing": true, "atmosphere": "atmosphere.dusk",
            "weather": {"kind": "rain"}, "light": {"sunTint": "#ffeedd"},
        }}});
        let c = sun_commands("m.json", &map, &[("sunDirection", Some(40.0))]);
        assert_eq!(c.len(), 1);
        assert_eq!(
            set_value(&c, "/landscape/environment/light/sunDirection"),
            Some(&json!(40.0))
        );
        // Clearing the sun keeps the map's other light fields.
        let mut with_sun = map.clone();
        with_sun["landscape"]["environment"]["light"]["sunHeight"] = json!(30.0);
        let c = sun_commands(
            "m.json",
            &with_sun,
            &[("sunDirection", None), ("sunHeight", None)],
        );
        assert!(
            matches!(&c[..], [Command::Remove { pointer, .. }] if pointer == "/landscape/environment/light/sunHeight")
        );
        // The last field gone takes the empty override with it.
        let bare = json!({"landscape": {"environment": {"hour": 6.0, "playing": false, "light": {"sunHeight": 30.0}}}});
        let c = sun_commands("m.json", &bare, &[("sunHeight", None)]);
        assert!(
            matches!(&c[..], [Command::Remove { pointer, .. }] if pointer == "/landscape/environment/light")
        );
        // A map without an environment gets one with the light alone.
        let c = sun_commands("m.json", &json!({}), &[("sunHeight", Some(45.0))]);
        assert_eq!(
            set_value(&c, "/landscape"),
            Some(
                &json!({"environment": {"hour": 12.0, "playing": true, "light": {"sunHeight": 45.0}}})
            )
        );
    }

    fn spot(x: f32, z: f32, reach: f32, intensity: f64) -> Spot {
        Spot {
            id: format!("{x},{z}"),
            asset: "lamp".into(),
            scenery: "lamp".into(),
            at: Vec3::new(x, 2.0, z),
            ground: 0.0,
            light: Light {
                intensity,
                range: f64::from(reach),
                ..lantern()
            },
            reach,
            definition: None,
            change: None,
        }
    }

    #[test]
    fn heat_counts_the_lights_a_game_view_holds() {
        // A tight cluster of 300 lit lights and one far off, 20 more put out in the cluster.
        let mut spots: Vec<Spot> = (0..300)
            .map(|k| spot(100.0 + (k % 20) as f32, 100.0 + (k / 20) as f32, 6.0, 1.0))
            .collect();
        spots.extend((0..20).map(|k| spot(105.0 + k as f32 * 0.5, 105.0, 6.0, 0.0)));
        spots.push(spot(450.0, 450.0, 6.0, 1.0));
        let heat = heat(&spots, 512, &GameView::farthest());
        let (n, _, _) = heat.densest().unwrap();
        assert_eq!(n, 300, "only the lit cluster counts");
        assert!(n as usize > BUDGET);
        // A view focused on the cluster holds it all; one beside it only part of it.
        assert_eq!(heat.at(110.0, 110.0), 300);
        let beside = heat.at(110.0 + 100.0, 110.0);
        assert!(beside < 300, "{beside}");
        assert_eq!(heat.at(450.0, 450.0), 1);
        assert_eq!(heat.at(300.0, 20.0), 0);
    }
}
