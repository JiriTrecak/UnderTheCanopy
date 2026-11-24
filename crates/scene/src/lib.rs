//! `canopy-scene`: the only bridge between the simulation (and maps) and the renderer
//! (docs/structure.md). It turns a map and a match's state into the renderer's plain
//! world description (terrain and the static scene), presents every simulation tick as
//! posed live models ([`live`], [`animation`]) and interpolates between ticks
//! ([`interpolate`]).

pub mod animation;
pub mod damage;
pub mod details;
pub mod effects;
pub mod fog;
pub mod generate;
pub mod interpolate;
pub mod live;
pub mod models;
pub mod obstruction;
pub mod ragdoll;
pub mod sounds;
pub mod state_effects;
pub mod statics;
pub mod surface;
pub mod terrain;
pub mod world_ui;

use anyhow::{Context, Result, bail};
use canopy_content::{Content, map::UtcMap};
use canopy_render::{
    World,
    environment::{BiomeConfig, CONFIG_FOLDER, Hex},
    statics::Glow,
    terrain::TerrainDesc,
};
use canopy_sim::{MatchSetup, Slot, SlotKind};
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path, sync::Arc};

/// `config/players.json`: player colours by slot.
pub const PLAYERS_FILE: &str = "players.json";

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Players {
    pub colors: Vec<Hex>,
    /// What the lobby calls each colour.
    #[serde(default)]
    pub names: Vec<String>,
}

/// The team colours (linear) by slot for a match on `map`: the player colours, with a
/// mission player's own `color` over its slot's.
pub fn player_colors(players: &Players, map: &UtcMap) -> Vec<[f32; 3]> {
    let palette: Vec<[f32; 3]> = players
        .colors
        .iter()
        .map(|c| c.linear().to_array())
        .collect();
    let mut colors = palette.clone();
    for p in map.mission.iter().flat_map(|m| &m.players) {
        let own = match p.color() {
            Some(canopy_content::map::PlayerColor::Palette(i)) => palette.get(i).copied(),
            Some(canopy_content::map::PlayerColor::Rgb(rgb)) => Some(Hex(rgb).linear().to_array()),
            None => None,
        };
        if let (Some(own), Some(slot)) =
            (own, colors.get_mut(usize::from(p.player.saturating_sub(1))))
        {
            *slot = own;
        }
    }
    colors
}

impl Players {
    pub fn load(data: &Path) -> Result<Self> {
        let path = data.join(CONFIG_FOLDER).join(PLAYERS_FILE);
        let players: Self = serde_json::from_slice(
            &std::fs::read(&path).with_context(|| path.display().to_string())?,
        )
        .with_context(|| path.display().to_string())?;
        let most = usize::from(canopy_content::placement::MAX_PLAYERS);
        if players.colors.len() < most {
            bail!(
                "{}: needs a colour for each of the {most} players",
                path.display()
            );
        }
        // Mission players name their colour (`mission.players[].color`) by these names.
        let named =
            players
                .names
                .iter()
                .map(|n| n.to_lowercase())
                .eq(canopy_content::map::COLOR_NAMES
                    .iter()
                    .map(|n| n.to_string()));
        if !named {
            bail!(
                "{}: names must be {} (mission players name colours by them)",
                path.display(),
                canopy_content::map::COLOR_NAMES.join(", ")
            );
        }
        Ok(players)
    }
}

/// `config/glow.json`: models that glow by their colour (old deposit glow).
pub const GLOW_FILE: &str = "glow.json";

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GlowEntry {
    /// Render assets whose models glow.
    pub assets: Vec<String>,
    pub color: [f32; 3],
    pub strength: f32,
    pub terms: [canopy_render::statics::GlowTerm; 3],
}

impl GlowEntry {
    pub fn glow(&self) -> Glow {
        Glow {
            color: self.color,
            strength: self.strength,
            terms: self.terms,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Glows {
    pub glows: Vec<GlowEntry>,
}

impl Glows {
    pub fn load(data: &Path) -> Result<Self> {
        let path = data.join(CONFIG_FOLDER).join(GLOW_FILE);
        let glows: Self = serde_json::from_slice(
            &std::fs::read(&path).with_context(|| path.display().to_string())?,
        )
        .with_context(|| path.display().to_string())?;
        for entry in &glows.glows {
            let g = entry.glow();
            if !(0.0..=8.0).contains(&g.strength) || g.terms.iter().any(|t| t.to <= t.from) {
                bail!(
                    "{}: glow strengths are 0–8 and every term ends after it starts",
                    path.display()
                );
            }
        }
        Ok(glows)
    }

    /// Glows by model entry, through the content's render assets.
    pub fn by_model(&self, content: &Content) -> Result<BTreeMap<String, Glow>> {
        let mut out = BTreeMap::new();
        for entry in &self.glows {
            for id in &entry.assets {
                let asset = content
                    .asset(id)
                    .with_context(|| format!("glow: unknown render asset {id}"))?;
                let file = asset
                    .file
                    .as_ref()
                    .with_context(|| format!("glow: {id} has no model"))?;
                out.insert(file.clone(), entry.glow());
            }
        }
        Ok(out)
    }
}

/// The resolved look documents a look is composed from.
struct LookView<'a> {
    biomes: &'a BTreeMap<String, serde_json::Value>,
    atmospheres: &'a BTreeMap<String, serde_json::Value>,
    files: &'a BTreeMap<String, String>,
}

fn looks_of(content: &Content) -> LookView<'_> {
    LookView {
        biomes: &content.biomes,
        atmospheres: &content.atmospheres,
        files: &content.files,
    }
}

/// What a look shows: a biome, an atmosphere other than the biome's, the map's fog.
struct LookChoice<'a> {
    biome: &'a str,
    atmosphere: Option<&'a str>,
    fog: Option<&'a canopy_content::map::look::MapFog>,
}

/// The configuration a map's look needs.
#[derive(Clone)]
pub struct Look {
    pub biome: BiomeConfig,
    pub players: Players,
    pub glows: Glows,
}

impl Look {
    /// The look of a match on `map` (D118, `canopy_render::look`): its biome (or
    /// `biome`, a preview) from `content`'s packages under the map's atmosphere (or
    /// `atmosphere`, a preview; else the biome's default), with the map's fog over it.
    pub fn for_map(
        data: &Path,
        content: &Content,
        map: &UtcMap,
        biome: Option<&str>,
        atmosphere: Option<&str>,
    ) -> Result<Self> {
        let environment = map.landscape.as_ref().map(|l| &l.environment);
        let chosen = LookChoice {
            biome: biome.unwrap_or(content.biome_of(map)),
            atmosphere: atmosphere.or(environment.and_then(|e| e.atmosphere.as_deref())),
            fog: environment.and_then(|e| e.fog.as_ref()),
        };
        Self::compose(data, &looks_of(content), chosen)
    }

    /// The look of `biome` (the rules' default when `None`) under its default atmosphere,
    /// from `content`'s packages.
    pub fn of_biome(data: &Path, content: &Content, biome: Option<&str>) -> Result<Self> {
        let chosen = LookChoice {
            biome: biome.unwrap_or(&content.rules.default_biome),
            atmosphere: None,
            fog: None,
        };
        Self::compose(data, &looks_of(content), chosen)
    }

    /// The look of `biome` (the base's default when `None`) from the base package alone:
    /// tools that load no content.
    pub fn load(data: &Path, biome: Option<&str>) -> Result<Self> {
        let looks = canopy_content::biome::Looks::base(data).map_err(|e| anyhow::anyhow!("{e}"))?;
        let chosen = LookChoice {
            biome: biome.unwrap_or(&looks.default_biome),
            atmosphere: None,
            fog: None,
        };
        let view = LookView {
            biomes: &looks.biomes,
            atmospheres: &looks.atmospheres,
            files: &looks.files,
        };
        Self::compose(data, &view, chosen)
    }

    /// The biome under the chosen atmosphere (else the biome's), with `fog` merged over the
    /// atmosphere's field by field, as packages layer documents.
    fn compose(data: &Path, looks: &LookView<'_>, chosen: LookChoice<'_>) -> Result<Self> {
        let _span = tracing::info_span!("look_compose", biome = chosen.biome).entered();
        let biome = looks
            .biomes
            .get(chosen.biome)
            .with_context(|| format!("no biome {:?} in the packages", chosen.biome))?;
        let atmosphere_id = chosen
            .atmosphere
            .or_else(|| biome.get("atmosphere").and_then(serde_json::Value::as_str))
            .context("the biome names no atmosphere")?;
        let mut atmosphere = looks
            .atmospheres
            .get(atmosphere_id)
            .with_context(|| format!("unknown atmosphere {atmosphere_id:?}"))?
            .clone();
        let file = |key: &str| {
            looks
                .files
                .get(key)
                .cloned()
                .unwrap_or_else(|| key.to_owned())
        };
        let mut atmosphere_file = file(atmosphere_id);
        // An absent fog is no override (`null` would remove the atmosphere's).
        if let Some(fog) = chosen.fog {
            canopy_content::package::layer::merge(
                &mut atmosphere,
                &serde_json::json!({ "fog": fog }),
            );
            atmosphere_file.push_str(" with the map's fog");
        }
        let biome = canopy_render::look::load(
            &file(&canopy_content::biome::biome_key(chosen.biome)),
            biome.clone(),
            &atmosphere_file,
            atmosphere,
        )?;
        Ok(Self {
            biome,
            players: Players::load(data)?,
            glows: Glows::load(data)?,
        })
    }

    /// The weather a match on `map` draws: the map's, else its atmosphere's default.
    pub fn weather(&self, map: &UtcMap) -> canopy_render::environment::Weather {
        let set = map
            .landscape
            .as_ref()
            .is_some_and(|l| l.environment.weather.is_some());
        let default = self
            .biome
            .weather
            .as_ref()
            .and_then(|w| serde_json::from_value(serde_json::json!(w)).ok());
        match default {
            Some(kind) if !set => weather_kind(Some(kind)),
            _ => weather_of(map),
        }
    }
}

/// Computer players on the map's starts (the first `players` of them, all by default):
/// what a spectator watches; a mission's player 1 always (a mission needs no starts).
pub fn spectator_setup(map: &UtcMap, players: Option<usize>) -> MatchSetup {
    let slot = |player: u8| Slot {
        difficulty: Default::default(),
        player,
        kind: SlotKind::Ai,
        name: None,
        team: None,
        hero: None,
        race: None,
    };
    let mut slots: Vec<Slot> = map
        .player_starts
        .iter()
        .take(players.unwrap_or(usize::MAX))
        .map(|start| slot(start.player.saturating_sub(1)))
        .collect();
    // A mission seats player 1 with or without a start, as its campaign does.
    if map.mission.is_some() && !slots.iter().any(|s| s.player == 0) {
        slots.insert(0, slot(0));
    }
    MatchSetup {
        seed: 1,
        slots,
        ..Default::default()
    }
}

/// A map as the renderer draws it at match start.
pub struct MapScene {
    pub world: World,
    /// Hour of the day the map sets (noon when it sets none).
    pub hour: f32,
    /// Cells per side.
    pub size: u32,
    /// Where play happens: min x, max x, min z, max z (cells); the whole map unless it
    /// has a playable area.
    pub playable: [f32; 4],
    /// The minimap's square around the playable area: x, z of its corner, its side.
    pub minimap: [f32; 3],
    /// Player starts (x, z), in player order.
    pub starts: Vec<[f32; 2]>,
    /// What could not be shown (missing models), for warnings.
    pub missing: Vec<String>,
    /// Player colours (linear) by slot.
    pub colors: Vec<[f32; 3]>,
    /// Static instance of each tree entity.
    pub tree_slots: BTreeMap<canopy_sim::entity::EntityId, usize>,
    /// Static instance of each scenery object (D204).
    pub doodad_slots: BTreeMap<String, usize>,
    /// The simulation's terrain (its bridge decks).
    pub sim_terrain: Arc<canopy_sim::terrain::Terrain>,
    /// The scenery's looping effects (D118), which the presenter hands the render thread.
    pub scenery_effects: Vec<statics::SceneryEffectSpot>,
    /// The ground as drawn: the simulation's with the map's sculpted shape (D122).
    pub surface: Arc<surface::GroundSurface>,
}

impl MapScene {
    /// Water and walking heights (bridge decks too), for what lies on them.
    pub fn water_field(&self) -> live::SceneWater<'_> {
        live::SceneWater {
            desc: self.terrain(),
            terrain: &self.sim_terrain,
        }
    }
}

impl MapScene {
    pub fn terrain(&self) -> &TerrainDesc {
        self.world
            .terrain
            .as_ref()
            .expect("map scenes have terrain")
    }

    /// The live scene's presenter for the match `world` starts (built from the same
    /// world as this scene); the renderer's `actor_models` take its preloaded models.
    pub fn presenter(
        &mut self,
        world: &canopy_sim::World,
        map: &UtcMap,
        pack: Arc<canopy_assets::Pack>,
    ) -> live::Presenter {
        let mut presenter = live::Presenter::new(
            world,
            map,
            Some(pack),
            live::Setup {
                colors: self.colors.clone(),
                tree_slots: self.tree_slots.clone(),
                doodad_slots: self.doodad_slots.clone(),
                statics: self.world.statics.len(),
                surface: self.surface.clone(),
            },
        );
        presenter.effects.set_scenery(&self.scenery_effects);
        self.world.actor_models = presenter.catalog.names().to_vec();
        presenter
    }
}

/// Where the sockets of scenery models stand in model space, looked up by socket name
/// (else node) in `pack`, each model's list read once: the points lights and effects of
/// scenery start from (D118). A socket the model lacks is `None` (warned once a lookup).
pub fn socket_finder(
    pack: &canopy_assets::Pack,
) -> impl FnMut(&str, &str) -> Option<glam::Vec3> + '_ {
    let mut socket_lists: BTreeMap<String, Vec<canopy_assets::Socket>> = BTreeMap::new();
    move |model: &str, name: &str| -> Option<glam::Vec3> {
        let list = socket_lists.entry(model.to_string()).or_insert_with(|| {
            pack.model(model)
                .map(|m| m.meta.sockets)
                .unwrap_or_default()
        });
        let found = list
            .iter()
            .find(|s| s.name == name)
            .or_else(|| list.iter().find(|s| s.node == name));
        if found.is_none() {
            tracing::warn!(
                model,
                socket = name,
                "scenery socket not found: at the origin"
            );
        }
        found.map(|s| glam::Vec3::new(s.rest[3], s.rest[7], s.rest[11]))
    }
}

/// Builds the scene of `map` at the start of the match `world` begins: terrain and the
/// static models.
pub fn build(
    world: &canopy_sim::World,
    map: &UtcMap,
    pack: &canopy_assets::Pack,
    look: &Look,
) -> Result<MapScene> {
    let _span = tracing::info_span!("scene_build").entered();
    if map.size > canopy_content::map::MAX_MAP_SIZE {
        bail!(
            "maps larger than {} cells are not supported (D117)",
            canopy_content::map::MAX_MAP_SIZE
        );
    }
    let content: &Content = &world.catalog().content;
    // A map shaped in blocks is dressed from them (D80).
    let generated = generate::generate(map, &look.biome);
    let ground_map = generated.as_ref().map_or(map, |g| &g.map);
    // What units and scenery stand on: the ground the generator sculpted (D122).
    let surface = Arc::new(surface::GroundSurface::from_offsets(
        map.authoring.terrain.vertices() as usize,
        generated.as_ref().and_then(|g| g.surface.clone()),
    ));
    let (mut terrain, water) = terrain::build(
        ground_map,
        &content.landscape,
        &look.biome,
        generated.as_ref().map(|g| g.standing.as_slice()),
    )
    .map_err(anyhow::Error::msg)?;
    // The camera follows the ground units stand on (the levels and the shape), not the
    // ground the generator drops behind a cliff kit's rock.
    terrain.walkable = generated
        .as_ref()
        .and_then(|_| map.authoring.terrain.heights().ok())
        .map(|mut heights| {
            if let Some(offsets) = surface.offsets() {
                for (h, o) in heights.iter_mut().zip(offsets) {
                    *h += o;
                }
            }
            heights
        });
    terrain.caps = generated.as_ref().map(|g| g.caps.clone());
    terrain.rocks = generated.as_ref().and_then(|g| g.rocks.clone());
    terrain.lit = generated.as_ref().map(|g| g.standing.clone());
    terrain.grass = terrain::grass(
        ground_map,
        generated.as_ref().map(|g| g.standing.as_slice()),
        generated.as_ref().map_or(&[][..], |g| g.lips.as_slice()),
        &look.biome,
    );
    let scenery: statics::SceneryModels = pack
        .scenery()?
        .prototypes
        .into_iter()
        .map(|p| (p.id.clone(), p))
        .collect();
    let colors = player_colors(&look.players, map);
    let mut sockets = socket_finder(pack);
    let scene = statics::build(world, content, map, &scenery, &surface, &mut sockets);
    let details = details::of_map(
        map,
        generated.as_ref().map(|g| g.standing.as_slice()),
        &look.biome.details,
    );
    let mut dressing = None;
    if let Some(generated) = generated {
        dressing = Some(generated.dressing);
    }
    for m in &scene.missing {
        tracing::warn!(what = %m, "not shown");
    }
    let hour = map
        .landscape
        .as_ref()
        .map_or(12.0, |l| l.environment.hour as f32);
    Ok(MapScene {
        world: World {
            terrain: Some(terrain),
            landscape: match map.landscape.as_ref().and_then(|l| l.ground.as_deref()) {
                Some(id) => Some(canopy_render::landscape::LandscapeDesc::load(pack, id)?),
                None => None,
            },
            statics: scene.instances,
            glows: look.glows.by_model(content)?,
            point_lights: scene.lights,
            actor_models: Vec::new(),
            water: Some(water),
            blockout: None,
            dressing,
            details,
        },
        hour,
        size: map.size,
        playable: {
            let a = map.playable_area();
            [
                a.x as f32,
                (a.x + a.width) as f32 - 1.0,
                a.z as f32,
                (a.z + a.height) as f32 - 1.0,
            ]
        },
        minimap: {
            let a = map.playable_area();
            let side = a.width.max(a.height) as f32;
            [
                a.x as f32 + a.width as f32 / 2.0 - side / 2.0,
                a.z as f32 + a.height as f32 / 2.0 - side / 2.0,
                side,
            ]
        },
        starts: map
            .player_starts
            .iter()
            .map(|s| [s.x as f32, s.z as f32])
            .collect(),
        missing: scene.missing,
        colors,
        tree_slots: scene.tree_slots,
        doodad_slots: scene.doodad_slots,
        sim_terrain: world.terrain().clone(),
        scenery_effects: scene.effects,
        surface,
    })
}

/// The weather `map` asks for (`landscape.environment.weather`), as the renderer draws it.
pub fn weather_of(map: &canopy_content::map::UtcMap) -> canopy_render::environment::Weather {
    weather_kind(
        map.landscape
            .as_ref()
            .and_then(|l| l.environment.weather.as_ref())
            .map(|w| w.kind),
    )
}

/// The renderer's weather for a map's kind.
pub fn weather_kind(
    kind: Option<canopy_content::map::WeatherKind>,
) -> canopy_render::environment::Weather {
    use canopy_content::map::WeatherKind;
    use canopy_render::environment::Weather;
    match kind {
        Some(WeatherKind::Rain) => Weather::Rain,
        Some(WeatherKind::Snow) => Weather::Snow,
        Some(WeatherKind::EnchantedForest) => Weather::EnchantedForest,
        Some(WeatherKind::Clear | WeatherKind::Spores) | None => Weather::Clear,
    }
}
