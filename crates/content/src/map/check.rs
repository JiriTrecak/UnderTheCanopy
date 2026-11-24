//! A map's format rules beyond what its types enforce: ranges, ids, uniqueness, and what
//! fits the map's size. Nothing here needs the content (that is [`super::validate`]).

use super::{
    Mission, PlayerStart, UtcMap,
    authoring::{AuthoredObject, SavedScene},
};
use crate::{
    error::Error,
    placement::{Camp, MAX_PLAYERS, Placement, Point},
};
use std::collections::BTreeSet;

struct Report<'a> {
    file: &'a str,
    errors: &'a mut Vec<Error>,
}

impl Report<'_> {
    fn fail(&mut self, location: impl Into<String>, message: impl Into<String>) {
        self.errors.push(Error::new(self.file, location, message));
    }

    /// Fails unless `ok`.
    fn expect(&mut self, ok: bool, location: impl Into<String>, message: impl Into<String>) {
        if !ok {
            self.fail(location, message);
        }
    }

    /// A string of `min..=max` characters.
    fn text(&mut self, location: &str, text: &str, min: usize, max: usize) {
        let length = text.chars().count();
        let message = if max == usize::MAX {
            format!("must have at least {min} character(s)")
        } else {
            format!("length must be {min} to {max}, got {length}")
        };
        self.expect((min..=max).contains(&length), location, message);
    }

    fn range(&mut self, location: &str, value: f64, min: f64, max: f64) {
        self.expect(
            (min..=max).contains(&value),
            location,
            format!("must be {min} to {max}, got {value}"),
        );
    }

    fn count(&mut self, location: &str, count: usize, min: usize, max: usize) {
        self.expect(
            (min..=max).contains(&count),
            location,
            if max == usize::MAX {
                format!("must have at least {min} entries")
            } else {
                format!("must have {min} to {max} entries, got {count}")
            },
        );
    }
}

/// A multiple of 0.5.
fn half_step(value: f64) -> bool {
    (value * 2.0).fract() == 0.0
}

/// `^[a-zA-Z][\w.-]*$`
fn script_id(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// The authoring id rule: 1 to 160 characters, `^[a-zA-Z0-9][a-zA-Z0-9._-]*$`.
fn authoring_id(text: &str) -> bool {
    let mut chars = text.chars();
    text.len() <= 160
        && chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

fn unique<T: Ord>(items: impl IntoIterator<Item = T>) -> bool {
    let mut seen = BTreeSet::new();
    items.into_iter().all(|item| seen.insert(item))
}

/// The bases' own rules (D167), checked before loading adds their starts and fruit:
/// unique ids, a main base's player (1 to 32, once each, none beside a start of their own),
/// none for an expansion, hall spots on the building lattice and inside the map, Nectar
/// above nothing. Which players a map must have is validation's to say.
pub(super) fn bases(map: &UtcMap, file: &str, errors: &mut Vec<Error>) {
    use super::bases::{BaseKind, MOST_MAIN_BASES, on_lattice};
    let mut report = Report { file, errors };
    let r = &mut report;
    r.count("bases", map.bases.len(), 0, 256);
    let mains = map
        .bases
        .iter()
        .filter(|b| b.kind == BaseKind::Main)
        .count();
    r.expect(
        mains <= MOST_MAIN_BASES,
        "bases",
        format!("at most {MOST_MAIN_BASES} main bases"),
    );
    r.expect(
        unique(map.bases.iter().map(|b| b.id.as_str())),
        "bases",
        "duplicate base id",
    );
    r.expect(
        unique(map.bases.iter().filter_map(|b| b.player)),
        "bases",
        "Two main bases for one player",
    );
    let size = f64::from(map.size);
    for (i, base) in map.bases.iter().enumerate() {
        let at = format!("bases[{i}]");
        r.text(&format!("{at}.id"), &base.id, 1, 160);
        r.text(&format!("{at}.fruit"), base.fruit.as_str(), 1, 160);
        match (base.kind, base.player) {
            (BaseKind::Main, Some(p)) => {
                r.range(
                    &format!("{at}.player"),
                    f64::from(p),
                    1.0,
                    f64::from(MAX_PLAYERS),
                );
                r.expect(
                    !map.player_starts.iter().any(|s| s.player == p),
                    format!("{at}.player"),
                    format!("Player {p} has a start beside its main base"),
                );
            }
            (BaseKind::Main, None) => r.fail(format!("{at}.player"), "A main base needs a player"),
            (BaseKind::Expansion, Some(_)) => {
                r.fail(format!("{at}.player"), "An expansion belongs to nobody")
            }
            (BaseKind::Expansion, None) => {}
        }
        r.expect(
            on_lattice(base.x, base.z),
            &at,
            "The hall spot must be on the building lattice",
        );
        let (fx, fz) = base.fruit_at();
        r.expect(
            [base.x, base.z, fx, fz]
                .iter()
                .all(|&v| v >= 0.0 && v < size),
            &at,
            format!(
                "{} at {},{} is outside the {size} map",
                base.id, base.x, base.z
            ),
        );
        r.expect(
            base.nectar != Some(0),
            format!("{at}.nectar"),
            "must be positive",
        );
        if let Some(decal) = &base.decal {
            r.text(&format!("{at}.decal.set"), &decal.set, 1, 160);
            r.text(&format!("{at}.decal.piece"), &decal.piece, 1, 160);
        }
    }
}

/// The rules of a whole map, its bases already expanded.
pub(super) fn document(map: &UtcMap, file: &str, errors: &mut Vec<Error>) {
    let mut report = Report { file, errors };
    let r = &mut report;
    r.expect(
        super::valid_size(map.size),
        "size",
        format!(
            "must be a multiple of 32 from 128 to {}, got {}",
            super::MAX_MAP_SIZE,
            map.size
        ),
    );
    if let Some(p) = &map.playable {
        r.expect(
            p.width >= 64
                && p.height >= 64
                && p.x + p.width <= map.size
                && p.z + p.height <= map.size,
            "playable",
            "must be at least 64 cells across and lie on the map",
        );
    }
    // Whether the biome exists is the content's to say (`validate`).
    if let Some(biome) = &map.biome {
        r.expect(
            !biome.is_empty()
                && biome
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
            "biome",
            format!("{biome:?} is not a biome id"),
        );
    }
    if let Some(mission) = &map.mission {
        self::mission(r, mission);
    }
    authoring(r, &map.authoring);
    r.expect(
        map.authoring.terrain.size == map.size,
        "authoring.terrain.size",
        "must match map size",
    );
    r.expect(
        !(map.sandbox && map.mission.is_some()),
        "sandbox",
        "A testbed (sandbox) cannot also be a mission",
    );
    // How few starts a map may have is validation's to say (`validate`, "Place Player 1
    // and Player 2"): a map being edited may lack them for a while.
    let most = if map.sandbox {
        1
    } else {
        usize::from(MAX_PLAYERS)
    };
    r.count("playerStarts", map.player_starts.len(), 0, most);
    for (i, start) in map.player_starts.iter().enumerate() {
        player_start(r, &format!("playerStarts[{i}]"), start, map.size);
    }
    if map.sandbox
        && let Some(first) = map.player_starts.first()
    {
        r.expect(
            first.player == 1,
            "playerStarts[0].player",
            "a testbed uses player 1",
        );
    }
    r.expect(
        unique(map.player_starts.iter().map(|s| s.player)),
        "playerStarts",
        "duplicate player number",
    );
    for (i, placement) in map.entities.iter().enumerate() {
        self::placement(r, &format!("entities[{i}]"), placement, map.size);
    }
    for (i, camp) in map.camps.iter().enumerate() {
        self::camp(r, &format!("camps[{i}]"), camp);
    }
    if let Some(description) = &map.description {
        r.expect(
            description.chars().count() <= 1200,
            "description",
            "must be a string of at most 1200 characters",
        );
    }
    if let Some(landscape) = &map.landscape {
        r.range(
            "landscape.environment.hour",
            landscape.environment.hour,
            0.0,
            24.0,
        );
        let e = &landscape.environment;
        for (at, message) in super::look::problems(e.fog.as_ref()) {
            r.fail(format!("landscape.environment.{at}"), message);
        }
        if let Some(minutes) = landscape.environment.day_minutes {
            r.range(
                "landscape.environment.dayMinutes",
                minutes,
                1.0,
                super::MAX_DAY_MINUTES,
            );
        }
    }
}

fn player_start(r: &mut Report, at: &str, start: &PlayerStart, size: u32) {
    r.range(
        &format!("{at}.player"),
        f64::from(start.player),
        1.0,
        f64::from(MAX_PLAYERS),
    );
    for (axis, value) in [("x", start.x), ("z", start.z)] {
        let location = format!("{at}.{axis}");
        r.expect(half_step(value), &location, "must be a multiple of 0.5");
        r.range(&location, value, 0.0, 2047.0);
    }
    if let Some(rotation) = start.rotation {
        r.expect(
            matches!(rotation, 0 | 90 | 180 | 270),
            format!("{at}.rotation"),
            "must be 0, 90, 180 or 270",
        );
    }
    let size = f64::from(size);
    r.expect(
        start.x < size && start.z < size,
        "playerStarts",
        format!(
            "player {} at {},{} is outside the {size} map",
            start.player, start.x, start.z
        ),
    );
}

fn point(r: &mut Report, at: &str, point: &Point, step: fn(f64) -> bool, what: &str) {
    for (axis, value) in [("x", point.x), ("y", point.y)] {
        let location = format!("{at}.{axis}");
        r.expect(step(value), &location, format!("must be {what}"));
        r.range(&location, value, 0.0, 2047.0);
    }
    if let Some(surface) = &point.surface {
        r.text(&format!("{at}.surface"), surface, 1, 160);
    }
}

fn placement(r: &mut Report, at: &str, p: &Placement, size: u32) {
    r.text(&format!("{at}.id"), &p.id, 1, usize::MAX);
    point(
        r,
        &format!("{at}.position"),
        &p.position,
        half_step,
        "a multiple of 0.5",
    );
    if let Some(state) = &p.initial_state {
        r.expect(
            state.health != Some(0),
            format!("{at}.initialState.health"),
            "must be positive",
        );
        r.expect(
            state.quantity != Some(0),
            format!("{at}.initialState.quantity"),
            "must be positive",
        );
    }
    if let Some(scale) = p.appearance.as_ref().and_then(|a| a.scale) {
        r.expect(
            scale > 0.0,
            format!("{at}.appearance.scale"),
            "must be positive",
        );
    }
    let size = f64::from(size);
    r.expect(
        p.position.x < size && p.position.y < size,
        "entities",
        format!(
            "{} at {},{} is outside the {size} map",
            p.id, p.position.x, p.position.y
        ),
    );
}

fn camp(r: &mut Report, at: &str, camp: &Camp) {
    r.text(&format!("{at}.id"), &camp.id, 1, usize::MAX);
    r.count(&format!("{at}.members"), camp.members.len(), 1, usize::MAX);
    point(
        r,
        &format!("{at}.home"),
        &camp.home,
        |v| v.fract() == 0.0,
        "an integer",
    );
    r.range(
        &format!("{at}.aggroRange"),
        f64::from(camp.aggro_range),
        1.0,
        64.0,
    );
    r.range(&format!("{at}.leash"), f64::from(camp.leash), 1.0, 96.0);
    if let Some(drops) = &camp.fixed_drops {
        r.count(&format!("{at}.fixedDrops"), drops.len(), 0, 12);
    }
    r.expect(
        !(camp.loot_pool.is_some() && camp.fixed_drops.is_some()),
        at,
        "Choose a loot pool or fixed drops, not both",
    );
}

fn mission(r: &mut Report, m: &Mission) {
    if let Some(objectives) = &m.objectives {
        r.count("mission.objectives", objectives.len(), 0, 64);
        for (i, objective) in objectives.iter().enumerate() {
            let at = format!("mission.objectives[{i}]");
            r.expect(script_id(&objective.id), format!("{at}.id"), "invalid id");
            r.text(&format!("{at}.title"), &objective.title, 1, 120);
            r.text(&format!("{at}.description"), &objective.description, 1, 500);
        }
        r.expect(
            unique(objectives.iter().map(|o| o.id.as_str())),
            "mission",
            "Objective IDs must be unique",
        );
    }
    r.text("mission.script", &m.script, 0, 64000);
    r.count("mission.regions", m.regions.len(), 0, 128);
    for (i, region) in m.regions.iter().enumerate() {
        let at = format!("mission.regions[{i}]");
        r.expect(script_id(&region.id), format!("{at}.id"), "invalid id");
        r.range(&format!("{at}.x"), f64::from(region.x), 0.0, 2047.0);
        r.range(&format!("{at}.y"), f64::from(region.y), 0.0, 2047.0);
        r.expect(
            region.radius > 0.0 && region.radius <= 64.0,
            format!("{at}.radius"),
            "must be above 0 and at most 64",
        );
    }
    r.expect(
        unique(m.regions.iter().map(|g| g.id.as_str())),
        "mission",
        "Region IDs must be unique",
    );
    for (at, message) in super::players::check(m) {
        r.fail(at, message);
    }
    use super::mission::{MAX_CHOICES, MAX_OPTIONS, option_id};
    r.count("mission.options", m.options.len(), 0, MAX_OPTIONS);
    for (i, option) in m.options.iter().enumerate() {
        let at = format!("mission.options[{i}]");
        r.expect(option_id(&option.id), format!("{at}.id"), "invalid id");
        r.text(&format!("{at}.name"), &option.name, 1, 120);
        r.count(
            &format!("{at}.choices"),
            option.choices.len(),
            1,
            MAX_CHOICES,
        );
        for (j, choice) in option.choices.iter().enumerate() {
            let at = format!("{at}.choices[{j}]");
            r.expect(option_id(&choice.id), format!("{at}.id"), "invalid id");
            r.text(&format!("{at}.name"), &choice.name, 1, 120);
        }
        r.expect(
            unique(option.choices.iter().map(|c| c.id.as_str())),
            &at,
            "Choice IDs must be unique",
        );
    }
    r.expect(
        unique(m.options.iter().map(|o| o.id.as_str())),
        "mission",
        "Option IDs must be unique",
    );
    r.count("mission.stats", m.stats.len(), 0, super::mission::MAX_STATS);
    for (i, stat) in m.stats.iter().enumerate() {
        let at = format!("mission.stats[{i}]");
        r.expect(option_id(&stat.id), format!("{at}.id"), "invalid id");
        r.text(&format!("{at}.name"), &stat.name, 1, 120);
    }
    r.expect(
        unique(m.stats.iter().map(|s| s.id.as_str())),
        "mission",
        "Stat IDs must be unique",
    );
}

fn authoring(r: &mut Report, scene: &SavedScene) {
    let terrain = &scene.terrain;
    let errors_before = r.errors.len();
    let size = terrain.size;
    r.expect(
        (16..=2048).contains(&size) && size.is_multiple_of(4),
        "authoring.terrain.size",
        "must be a multiple of 4 from 16 to 2048",
    );
    r.count("authoring.terrain.paint", terrain.paint.len(), 0, 256);
    for (i, layer) in terrain.paint.iter().enumerate() {
        r.text(
            &format!("authoring.terrain.paint[{i}].material"),
            &layer.material,
            1,
            usize::MAX,
        );
    }
    // The grid refinement runs only on a structurally valid terrain document.
    if r.errors.len() == errors_before {
        for error in terrain.grid_errors() {
            r.fail(format!("authoring.terrain.{}", error.grid), error.message);
        }
    }
    r.count("authoring.objects", scene.objects.len(), 0, 200_000);
    for (i, object) in scene.objects.iter().enumerate() {
        authored_object(r, &format!("authoring.objects[{i}]"), object);
    }
    r.expect(
        unique(scene.objects.iter().map(|o| o.id.as_str())),
        "authoring.objects",
        "Duplicate object ID",
    );
    r.count(
        "authoring.details",
        scene.details.len(),
        0,
        super::MAX_DETAILS,
    );
    for (i, detail) in scene.details.iter().enumerate() {
        let at = format!("authoring.details[{i}]");
        r.expect(authoring_id(&detail.set), format!("{at}.set"), "invalid id");
        r.expect(
            authoring_id(&detail.piece),
            format!("{at}.piece"),
            "invalid id",
        );
        r.range(&format!("{at}.x"), detail.x, -4096.0, 4096.0);
        r.range(&format!("{at}.z"), detail.z, -4096.0, 4096.0);
        r.range(&format!("{at}.yaw"), detail.yaw, -7.0, 7.0);
        r.range(&format!("{at}.size"), detail.size, 0.02, 64.0);
    }
    patches(r, scene);
}

/// The editor's patches (D169): ids, outlines and densities in range, and every piece
/// tagged with a patch naming one the map has.
fn patches(r: &mut Report, scene: &SavedScene) {
    use super::patch::{DENSITY, MAX_OUTLINE_POINTS, MAX_PATCHES};
    r.count("authoring.patches", scene.patches.len(), 0, MAX_PATCHES);
    for (i, patch) in scene.patches.iter().enumerate() {
        let at = format!("authoring.patches[{i}]");
        r.expect(authoring_id(&patch.id), format!("{at}.id"), "invalid id");
        r.expect(
            authoring_id(&patch.recipe),
            format!("{at}.recipe"),
            "invalid id",
        );
        r.range(
            &format!("{at}.density"),
            patch.density,
            *DENSITY.start(),
            *DENSITY.end(),
        );
        let points: usize = patch.outline.iter().map(Vec::len).sum();
        r.expect(
            !patch.outline.is_empty()
                && patch.outline.iter().all(|ring| ring.len() >= 3)
                && points <= MAX_OUTLINE_POINTS,
            format!("{at}.outline"),
            format!("rings of at least 3 points, at most {MAX_OUTLINE_POINTS} in all"),
        );
        r.expect(
            patch
                .outline
                .iter()
                .flatten()
                .all(|p| p.iter().all(|v| v.is_finite() && v.abs() <= 4096.0)),
            format!("{at}.outline"),
            "points within ±4096",
        );
    }
    r.expect(
        unique(scene.patches.iter().map(|p| p.id.as_str())),
        "authoring.patches",
        "Duplicate patch ID",
    );
    let known: BTreeSet<&str> = scene.patches.iter().map(|p| p.id.as_str()).collect();
    for (i, object) in scene.objects.iter().enumerate() {
        if let Some(patch) = &object.patch {
            r.expect(
                known.contains(patch.as_str()),
                format!("authoring.objects[{i}].patch"),
                format!("no patch {patch} on this map"),
            );
        }
    }
    for (i, detail) in scene.details.iter().enumerate() {
        if let Some(patch) = &detail.patch {
            r.expect(
                known.contains(patch.as_str()),
                format!("authoring.details[{i}].patch"),
                format!("no patch {patch} on this map"),
            );
        }
    }
}

fn authored_object(r: &mut Report, at: &str, o: &AuthoredObject) {
    r.expect(authoring_id(&o.id), format!("{at}.id"), "invalid id");
    r.expect(
        authoring_id(&o.asset),
        format!("{at}.asset"),
        "invalid asset id",
    );
    r.range(&format!("{at}.x"), o.x, -4096.0, 4096.0);
    r.range(&format!("{at}.z"), o.z, -4096.0, 4096.0);
    r.range(&format!("{at}.elevation"), o.elevation, -128.0, 128.0);
    r.expect(
        o.scale > 0.0 && o.scale <= 100.0,
        format!("{at}.scale"),
        "must be above 0 and at most 100",
    );
    // What it shows besides its model (D118); effect ids and the light's whole values
    // need the content (validate.rs).
    let quarter = std::f64::consts::FRAC_PI_2;
    r.range(&format!("{at}.pitch"), o.pitch, -quarter, quarter);
    r.range(&format!("{at}.roll"), o.roll, -quarter, quarter);
    if let Some(tint) = &o.tint {
        r.expect(
            crate::assets::scenery_look::parse_hex_color(tint).is_some(),
            format!("{at}.tint"),
            "must be #rrggbb",
        );
    }
    for problem in crate::assets::scenery_look::effect_problems(
        o.effects.as_deref().unwrap_or(&[]),
        "effects",
        None,
    ) {
        r.fail(at, problem);
    }
}
