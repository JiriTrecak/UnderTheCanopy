//! A biome (D118): what a map's world is made of, its ground layers, water, ground cover,
//! block recipe (walls, rock kits, abyss), grass, ground detail sets (D133) and ambience;
//! composed with an atmosphere into a [`BiomeConfig`] ([`super::compose`]).

use super::{Bloom, Fog, Hex, Light};
use serde::Deserialize;

// --- A biome, resolved ---------------------------------------------------------------------

/// Everything a map's world looks like: a biome (what the world is made of) under an
/// atmosphere (how it is lit), composed by [`crate::look`]; in this one shape for tests.
#[derive(Debug, Clone, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BiomeConfig {
    pub name: String,
    /// What the biome is about, for the map editor's biome picker.
    #[serde(default)]
    pub description: Option<String>,
    /// Its picture in the picker: an icon asset (`<id>/image.png` in the pack).
    #[serde(default)]
    pub preview: Option<String>,
    /// The atmosphere's light.
    pub light: Light,
    /// Bloom of bright highlights (post).
    pub bloom: Bloom,
    pub terrain: TerrainLayers,
    /// Catalogue water profile of the world's water, unless the map chooses its own.
    pub water: String,
    /// Grass coverage added around foliage (and trees) when the map is compiled.
    pub ground_cover: GroundCover,
    /// How a map's blocks are dressed (D80; `canopy_scene::generate`). Maps without
    /// blocks, or biomes without this, look as authored.
    #[serde(default)]
    pub blocks: Option<BlockLook>,
    /// The grass a map paints cell by cell (`terrain/grass-cover.grid`: n is `grass[n - 1]`),
    /// drawn as blades ([`crate::terrain::grass`]).
    #[serde(default)]
    pub grass: Vec<GrassKind>,
    /// The ground details a map of this biome may lay (D133): sets of flat cut-outs
    /// pressed onto the ground ([`crate::details`]), drawn in this order.
    #[serde(default)]
    pub details: Vec<DetailSet>,
    /// What the place sounds like (D97): sound event ids the game plays; the renderer
    /// only carries them.
    #[serde(default)]
    pub ambience: Option<Ambience>,
    /// Distance and height fog over the whole world (D118, [`crate::world_fog`]); none by
    /// default.
    #[serde(default)]
    pub fog: Option<Fog>,
    /// The atmosphere the look was made with (`atmosphere.<name>`, [`crate::look`]).
    #[serde(default)]
    pub atmosphere_id: String,
    /// Its default weather, when the map sets none.
    #[serde(default)]
    pub weather: Option<crate::map::WeatherKind>,
}

/// A biome's ambience loops by the hour: `day` from dawn to dusk, `night` after; one
/// alone plays all day.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Ambience {
    #[serde(default)]
    pub day: Option<String>,
    #[serde(default)]
    pub night: Option<String>,
}

/// How a map's blocks look in this biome (D80, D125): every drop between levels is a
/// sheer wall from its top to its foot in the biome's wall texture, and voids fall into
/// the abyss. Nothing else is generated: the ground is the map's own paint, cell by cell
/// (`terrain/ground.grid`), and everything on it is placed by hand.
#[derive(Debug, Clone, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BlockLook {
    /// The walls' texture: every wall's, but where a map paints one of `walls`. Where the
    /// wall has a kit, it is the sheet straight down behind the kit's rocks.
    pub cliff: Option<CliffLook>,
    /// The biome's own cliff kit: modelled rocks laid along every wall the map leaves to the
    /// biome (`terrain/walls.grid` 0).
    #[serde(default)]
    pub kit: Option<KitLook>,
    /// The other walls a map can paint cell by cell (`terrain/walls.grid`: n is `walls[n - 1]`),
    /// each a texture and optionally a kit of its own.
    #[serde(default)]
    pub walls: Vec<CliffLook>,
    /// What a void block falls into (the [`AbyssLook`] default when absent).
    #[serde(default)]
    pub abyss: AbyssLook,
}

/// What a map's voids fall into (a void block draws no ground): the faces of its ledges
/// drop `depth` metres to a floor, and every surface under a ledge's rim (faces, the
/// floor, bodies falling in) fades into `color` over the first `fade` metres down.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AbyssLook {
    /// What the bottom of the void is: the colour everything fades into.
    pub color: Hex,
    /// Metres under the rim over which surfaces fade into the colour (0.5–32).
    pub fade: f32,
    /// Metres from the rim down to the void's floor; at least `fade` (up to 64).
    pub depth: f32,
}

impl Default for AbyssLook {
    fn default() -> Self {
        // Night-black with a breath of blue, faces fading over 16 m to a floor 28 m down
        // (D118: the deepest of the options reviewed, chosen over pure black).
        Self {
            color: Hex([4, 5, 10]),
            fade: 16.0,
            depth: 28.0,
        }
    }
}

/// A wall's texture: one image from the wall's top to its foot, tiled along it (D125).
#[derive(Debug, Clone, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CliffLook {
    /// Shown in the editor's Walls tool.
    #[serde(default)]
    pub name: String,
    /// Pack texture entries.
    pub albedo: String,
    pub normal: Option<String>,
    /// Metres one texture tile covers.
    pub tile: f32,
    pub roughness: f32,
    /// A cliff kit laid along these walls (for `blocks.walls` entries; the biome's own
    /// wall takes `blocks.kit`).
    #[serde(default)]
    pub kit: Option<KitLook>,
}

/// A cliff kit (D193): a few rocks the generator lays along every wall run that takes it,
/// in one rock material whose strata follow world height.
#[derive(Debug, Clone, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KitLook {
    /// Shown in the editor's Walls tool.
    #[serde(default)]
    pub name: String,
    /// The kit manifest (`landscape/kits/<id>.json`) its `rocks` came from (resolved as the
    /// biome loads).
    #[serde(default)]
    pub manifest: Option<String>,
    /// Face rocks overlapping along the face, flat lip slabs on its top edge, rubble at its
    /// foot (D193).
    pub rocks: KitRocks,
    pub rock: RockLook,
}

/// A rock kit (`KitLook::rocks`): the few rocks every wall of the kit is built from.
#[derive(Debug, Clone, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KitRocks {
    /// Upright rocks along the face, about `face_step` apart, any turn, their tops just
    /// under the plateau, sunk under the foot; stacked for drops of more than a level.
    pub face: Vec<KitRock>,
    /// Flat slabs along the top edge, about `lip_step` apart, their tops at the plateau,
    /// overhanging the face a little.
    #[serde(default)]
    pub lip: Vec<KitRock>,
    /// Loose rocks along the foot, about `rubble_step` apart.
    #[serde(default)]
    pub rubble: Vec<KitRock>,
    /// Metres between face rocks along the wall.
    #[serde(default = "face_step")]
    pub face_step: f32,
    /// Metres between lip slabs.
    #[serde(default = "lip_step")]
    pub lip_step: f32,
    /// Metres between rubble rocks.
    #[serde(default = "rubble_step")]
    pub rubble_step: f32,
    /// Metres a face rock stands tall (its model scaled to it); a slab's width across.
    #[serde(default = "face_height")]
    pub face_height: f32,
    #[serde(default = "lip_width")]
    pub lip_width: f32,
}

/// One rock of a rock kit: its model and the model's bounds (model space, metres).
#[derive(Debug, Clone, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KitRock {
    pub model: String,
    pub min: [f32; 3],
    pub max: [f32; 3],
}

fn face_step() -> f32 {
    1.1
}

fn lip_step() -> f32 {
    2.0
}

fn rubble_step() -> f32 {
    2.4
}

fn face_height() -> f32 {
    4.4
}

fn lip_width() -> f32 {
    3.0
}

/// A kit's rock: strata textures mapped by world height (bands follow world Y, so rocks
/// read as one formation) and across the wall's horizontal, triplanar.
#[derive(Debug, Clone, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RockLook {
    /// Pack texture entries: albedo (sRGB, roughness in alpha) and normal.
    pub albedo: String,
    #[serde(default)]
    pub normal: Option<String>,
    /// Metres of height one texture tile covers (its strata repeat this often).
    pub band: f32,
    /// Metres one texture tile covers along the wall.
    pub tile: f32,
    pub roughness: f32,
    /// A grade of its own colour, from the kit manifest's `face` unless the biome sets one.
    /// None: as the rocks are.
    #[serde(default)]
    pub face: Option<RockFace>,
}

/// A kit rock's grade.
#[derive(Debug, Clone, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RockFace {
    /// Brightness factor.
    #[serde(default = "one")]
    pub gain: f32,
    /// Saturation factor (0 grey, 1 as it is).
    #[serde(default = "one")]
    pub saturation: f32,
}

/// A set of ground details (D133, `landscape/details/<id>.json`): flat cut-outs of one
/// atlas a map presses onto its ground, stones, pebbles, stains, cracks, fallen leaves.
/// Shown only: nothing in the simulation reads them.
#[derive(Debug, Clone, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DetailSet {
    /// What a map's details name; a set file's is its file name.
    pub id: String,
    /// Shown in the editor's Detail tool.
    pub name: String,
    /// Pack texture entry: the cut-outs' colour with their coverage in alpha (straight, the
    /// colour bled past the edge; a soft dark rim outside a piece is the shade where it
    /// meets the ground), `cells` × `cells` squares.
    pub albedo: String,
    /// Pack texture entry over the same squares: the surface's lean in red and green (a
    /// normal map's x and y, along the image's right and down) and its height in blue.
    /// Without it the pieces lie flat.
    #[serde(default)]
    pub relief: Option<String>,
    /// Squares along the atlas's side.
    pub cells: u32,
    /// The pieces, in the order they are drawn: a group named earlier lies under the
    /// groups named after it (stains under pebbles under stones).
    pub pieces: Vec<DetailPiece>,
    /// Its pieces are bases' decals (D167): pads drawn under hall spots; the editor gives
    /// a new base the first piece of the biome's first such set.
    #[serde(default)]
    pub bases: bool,
}

/// One piece of a [`DetailSet`].
#[derive(Debug, Clone, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DetailPiece {
    /// What a map's details name, unique in the set.
    pub name: String,
    /// What it is ("Stones", "Pebbles"): the Detail tool lays a group's pieces mixed, and
    /// the groups are the set's layers.
    pub group: String,
    /// Its first square in the atlas, column and row.
    pub cell: [u32; 2],
    /// Squares it covers across and down.
    #[serde(default = "detail_span")]
    pub span: [u32; 2],
    /// How wide it lies, metres: the smallest and largest the Detail tool lays.
    pub size: [f32; 2],
    /// How high its relief's white stands above the ground for each metre of its width:
    /// what its shadow is cast from. Zero lies flat and casts none (stains).
    #[serde(default)]
    pub relief: f32,
}

fn detail_span() -> [u32; 2] {
    [1, 1]
}

impl DetailSet {
    /// The piece `name`, with its place in [`Self::pieces`].
    pub fn piece(&self, name: &str) -> Option<(usize, &DetailPiece)> {
        self.pieces.iter().enumerate().find(|(_, p)| p.name == name)
    }

    /// The groups in the order they are drawn (each where its first piece stands).
    pub fn groups(&self) -> Vec<&str> {
        let mut groups: Vec<&str> = Vec::new();
        for piece in &self.pieces {
            if !groups.contains(&piece.group.as_str()) {
                groups.push(&piece.group);
            }
        }
        groups
    }
}

/// Most detail sets a biome may offer, and most pieces in one.
pub const DETAIL_MAX_SETS: usize = 8;
pub const DETAIL_MAX_PIECES: usize = 256;

/// A kind of grass: blades rooted in the ground's colour, turning to their own towards the
/// tip, leaning and swaying in the wind.
#[derive(Debug, Clone, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GrassKind {
    /// Shown in the editor's Grass tool.
    pub name: String,
    /// A blade's height, metres: from the first to the second, at random.
    pub height: [f32; 2],
    /// A blade's width at its root, metres.
    pub width: f32,
    /// Blades per square metre (at most [`GRASS_MAX_DENSITY`]).
    pub density: f32,
    /// The blade's own colour above its root, and at its tip.
    pub color: Hex,
    pub tip: Hex,
    /// Share of the blade's height over which it turns from the ground's colour to its own.
    #[serde(default = "grass_root")]
    pub root: f32,
    /// Random brightness from blade to blade (0–1).
    #[serde(default = "grass_variation")]
    pub variation: f32,
    /// How far blades lean from upright (0 upright, 1 lying almost flat).
    pub lean: f32,
    /// How much the wind sways them (0 still, 1 strongly).
    pub wind: f32,
    /// How much blades gather into tufts (0 evenly spread, 1 tight tufts).
    #[serde(default)]
    pub clump: f32,
    /// Another kind growing among these: its number (from 1) and its share of the blades.
    #[serde(default)]
    pub mix: Option<GrassMix>,
}

/// Another kind of grass mixed into one.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GrassMix {
    /// Its number in the biome's `grass` (from 1).
    pub kind: u8,
    /// Its share of the blades (0–1).
    pub share: f32,
}

/// Most blades per square metre a grass kind may have.
pub const GRASS_MAX_DENSITY: f32 = 160.0;
/// Most grass kinds a biome may have (`terrain/grass-cover.grid` keeps 4 bits a cell).
pub const GRASS_MAX_KINDS: usize = 15;

fn grass_root() -> f32 {
    0.3
}

fn grass_variation() -> f32 {
    0.15
}

/// Most extra ground layers a biome may carry (`terrain.extra`). With the six built-in
/// ones and the map's painted walls they stay under the renderer's
/// [`crate::terrain::MAX_LAYERS`]; only the layers a map paints upload their textures.
pub const MAX_EXTRA_GROUNDS: usize = 32;

/// The six built-in ground layers. Which grid drives each is the renderer's rule (old
/// `authoredTerrain`): soil is the base, grass follows the grass coverage, dirt and stones
/// paint channels, waterbed the water depth and rock the rock coverage and slope.
#[derive(Debug, Clone, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainLayers {
    pub soil: GroundLayer,
    pub grass: GroundLayer,
    pub dirt: GroundLayer,
    pub waterbed: GroundLayer,
    pub stones: GroundLayer,
    pub rock: GroundLayer,
    /// More tiled grounds after the six, fed only by paint (a block recipe's patches):
    /// paint of a material one of them names goes to it.
    #[serde(default)]
    pub extra: Vec<GroundLayer>,
}

impl TerrainLayers {
    /// In layer order: the six built-in layers, then the extra ones.
    pub fn ordered(&self) -> Vec<&GroundLayer> {
        [
            &self.soil,
            &self.grass,
            &self.dirt,
            &self.waterbed,
            &self.stones,
            &self.rock,
        ]
        .into_iter()
        .chain(&self.extra)
        .collect()
    }
}

fn white() -> Hex {
    Hex([255; 3])
}

/// A tiled ground texture pair and how it blends.
#[derive(Debug, Clone, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GroundLayer {
    /// Terrain-material asset whose `data.bin` is albedo + roughness.
    pub albedo: String,
    /// Terrain-material asset whose `data.bin` is normal + height.
    pub normal: String,
    /// Texture repeats per 12.5 world units (UV = world · tiling · 0.08).
    pub tiling: f32,
    /// How much the texture's height raises its painted weight (Unreal's height blend,
    /// `2 w - 1 + blend x height`, D188), so a layer breaks through along its texture's
    /// tops where it is thin; 0 or less: by weight alone.
    pub blend: f32,
    /// Darkens the layer towards its fringe, 0–1.
    #[serde(default)]
    pub edge: f32,
    /// How far the paint's edge wanders, 0–1: at 1 the paint is read up to about a metre
    /// away along world-space noise and frays in specks (`edge_warp` in `terrain.wgsl`).
    #[serde(default)]
    pub breakup: f32,
    #[serde(default = "white")]
    pub tint: Hex,
    /// The texture turned on the ground, degrees anticlockwise seen from above (Unreal's
    /// landscape layer rotation; its normals turn with it).
    #[serde(default)]
    pub rotation: f32,
    /// Where the texture's repeat starts, in repeats along its own u and v (after turning).
    #[serde(default)]
    pub offset: [f32; 2],
}

impl GroundLayer {
    /// The texture's frame on the ground (`TerrainLayer::frame`): cosine and sine of its
    /// turn, its offset.
    pub fn frame(&self) -> [f32; 4] {
        let a = self.rotation.to_radians();
        [a.cos(), a.sin(), self.offset[0], self.offset[1]]
    }
}

/// Old `groundCover`: foliage within `radius` (× its scale) adds grass coverage up to
/// `strength`; trees always reach [`TREE_COVER_RADIUS`].
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GroundCover {
    pub radius: f32,
    pub strength: f32,
}

fn one() -> f32 {
    1.0
}

impl BiomeConfig {
    /// The ranges of the light, the ground, the grass, the details, bloom and fog.
    pub fn validate(&self) -> Result<(), String> {
        let range = |name: &str, value: f32, min: f32, max: f32| {
            if value.is_finite() && (min..=max).contains(&value) {
                Ok(())
            } else {
                Err(format!("{name} must be within {min}–{max}, got {value}"))
            }
        };
        self.light.check()?;
        if self.terrain.extra.len() > MAX_EXTRA_GROUNDS {
            return Err(format!(
                "terrain.extra takes at most {MAX_EXTRA_GROUNDS} layers"
            ));
        }
        let names = ["soil", "grass", "dirt", "waterbed", "stones", "rock"]
            .iter()
            .map(|n| n.to_string())
            .chain((0..self.terrain.extra.len()).map(|k| format!("extra[{k}]")));
        for (name, layer) in names.zip(self.terrain.ordered()) {
            range(&format!("terrain.{name}.tiling"), layer.tiling, 0.001, 16.0)?;
            range(&format!("terrain.{name}.blend"), layer.blend, -4.0, 4.0)?;
            range(&format!("terrain.{name}.edge"), layer.edge, 0.0, 1.0)?;
            range(&format!("terrain.{name}.breakup"), layer.breakup, 0.0, 1.0)?;
            range(
                &format!("terrain.{name}.rotation"),
                layer.rotation,
                -360.0,
                360.0,
            )?;
            for o in layer.offset {
                range(&format!("terrain.{name}.offset"), o, -1.0, 1.0)?;
            }
            if layer.albedo.is_empty() || layer.normal.is_empty() {
                return Err(format!("terrain.{name} needs albedo and normal assets"));
            }
        }
        if let Some(blocks) = &self.blocks {
            let a = &blocks.abyss;
            range("blocks.abyss.fade", a.fade, 0.5, 32.0)?;
            range("blocks.abyss.depth", a.depth, a.fade, 64.0)?;
        }
        if self.grass.len() > GRASS_MAX_KINDS {
            return Err(format!("grass takes at most {GRASS_MAX_KINDS} kinds"));
        }
        for (i, g) in self.grass.iter().enumerate() {
            let name = |field: &str| format!("grass.{i}.{field}");
            range(&name("height"), g.height[0], 0.01, 4.0)?;
            range(&name("height"), g.height[1], g.height[0], 4.0)?;
            range(&name("width"), g.width, 0.002, 0.5)?;
            range(&name("density"), g.density, 0.0, GRASS_MAX_DENSITY)?;
            range(&name("root"), g.root, 0.0, 1.0)?;
            range(&name("variation"), g.variation, 0.0, 1.0)?;
            range(&name("lean"), g.lean, 0.0, 1.0)?;
            range(&name("wind"), g.wind, 0.0, 2.0)?;
            range(&name("clump"), g.clump, 0.0, 1.0)?;
            if let Some(mix) = &g.mix {
                range(&name("mix.share"), mix.share, 0.0, 1.0)?;
                if mix.kind == 0 || usize::from(mix.kind) > self.grass.len() {
                    return Err(format!("{}: no grass kind {}", name("mix.kind"), mix.kind));
                }
            }
        }
        if self.details.len() > DETAIL_MAX_SETS {
            return Err(format!("details take at most {DETAIL_MAX_SETS} sets"));
        }
        for (i, set) in self.details.iter().enumerate() {
            let at = |field: &str| format!("details.{i} ({}): {field}", set.id);
            if set.id.is_empty() || self.details[..i].iter().any(|s| s.id == set.id) {
                return Err(at("id must be set and unique"));
            }
            if !(1..=64).contains(&set.cells) {
                return Err(at("cells must be 1–64"));
            }
            if set.pieces.is_empty() || set.pieces.len() > DETAIL_MAX_PIECES {
                return Err(at(&format!("takes 1–{DETAIL_MAX_PIECES} pieces")));
            }
            for (n, piece) in set.pieces.iter().enumerate() {
                let name = |field: &str| at(&format!("pieces.{n} ({}) {field}", piece.name));
                if piece.name.is_empty() || set.pieces[..n].iter().any(|p| p.name == piece.name) {
                    return Err(name("name must be set and unique"));
                }
                if piece.group.is_empty() {
                    return Err(name("group must be set"));
                }
                let fits = |axis: usize| {
                    piece.span[axis] >= 1 && piece.cell[axis] + piece.span[axis] <= set.cells
                };
                if !(fits(0) && fits(1)) {
                    return Err(name("must lie within the atlas"));
                }
                range(&name("size"), piece.size[0], 0.02, 32.0)?;
                range(&name("size"), piece.size[1], piece.size[0], 32.0)?;
                range(&name("relief"), piece.relief, 0.0, 1.0)?;
            }
        }
        let b = &self.bloom;
        range("bloom.strength", b.strength, 0.0, 8.0)?;
        range("bloom.threshold", b.threshold, 0.0, 8.0)?;
        range("bloom.knee", b.knee, 0.0, 2.0)?;
        range("bloom.radius", b.radius, 0.0, 8.0)?;
        range("groundCover.radius", self.ground_cover.radius, 0.0, 32.0)?;
        range("groundCover.strength", self.ground_cover.strength, 0.0, 1.0)?;
        if let Some(fog) = &self.fog {
            fog.validate()?;
        }
        Ok(())
    }
}

/// Reach of a tree's ground cover, world units × its scale (old `mapScene`).
pub const TREE_COVER_RADIUS: f32 = 3.0;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{
        Bloom, Cascades, DEFAULT_SHADOW_CEILING, DEFAULT_SHADOW_DISTANCE, parse_hex,
    };

    fn layer() -> GroundLayer {
        GroundLayer {
            albedo: "a".into(),
            normal: "n".into(),
            tiling: 1.0,
            blend: 0.5,
            edge: 0.0,
            breakup: 0.0,
            tint: white(),
            rotation: 0.0,
            offset: [0.0; 2],
        }
    }

    fn light() -> Light {
        serde_json::from_str(
            r#"{"sunDirection": [0.6, 0.5, -0.2], "sunColor": [1, 0.8, 0.6],
                "sunIntensity": 10, "skyColor": [0.3, 0.4, 0.7], "skyIntensity": 1,
                "lowerColor": [0.2, 0.15, 0.1], "exposure": 1}"#,
        )
        .unwrap()
    }

    fn biome() -> BiomeConfig {
        BiomeConfig {
            description: None,
            preview: None,
            name: "Test".into(),
            light: light(),
            bloom: Bloom::OFF,
            terrain: TerrainLayers {
                soil: layer(),
                grass: layer(),
                dirt: layer(),
                waterbed: layer(),
                stones: layer(),
                rock: layer(),
                extra: Vec::new(),
            },
            water: "w".into(),
            ground_cover: GroundCover {
                radius: 1.3,
                strength: 0.8,
            },
            blocks: None,
            grass: Vec::new(),
            details: Vec::new(),
            ambience: None,
            fog: None,
            atmosphere_id: String::new(),
            weather: None,
        }
    }

    #[test]
    fn a_light_takes_defaults_and_is_checked() {
        let light = light();
        assert_eq!(light.shadow_cascades, Cascades::default());
        assert_eq!(light.dynamic_shadow_distance, DEFAULT_SHADOW_DISTANCE);
        assert_eq!(light.shadow_ceiling, DEFAULT_SHADOW_CEILING);
        assert_eq!(biome().validate(), Ok(()));
        let mut bad = biome();
        bad.light.shadow_cascades.resolution = 1000;
        assert!(bad.validate().unwrap_err().contains("resolution"));
        let mut bad = biome();
        bad.light.exposure = 0.0;
        assert!(bad.validate().unwrap_err().contains("exposure"));
        let mut bad = biome();
        bad.light.sun_direction = [0.0; 3];
        assert!(bad.validate().is_err());
        assert!(parse_hex("#12345g").is_none());
        assert_eq!(parse_hex("#ff8000"), Some(Hex([255, 128, 0])));
    }

    #[test]
    fn detail_sets_are_checked_piece_by_piece() {
        let piece = |name: &str, cell: [u32; 2], span: [u32; 2]| DetailPiece {
            name: name.into(),
            group: "stones".into(),
            cell,
            span,
            size: [0.4, 1.2],
            relief: 0.05,
        };
        let set = |pieces: Vec<DetailPiece>| DetailSet {
            id: "test".into(),
            name: "Test".into(),
            albedo: "a".into(),
            relief: None,
            cells: 4,
            pieces,
            bases: false,
        };
        let with = |sets: Vec<DetailSet>| {
            let mut biome = biome();
            biome.details = sets;
            biome.validate()
        };
        let good = set(vec![
            piece("slab", [0, 0], [2, 2]),
            piece("chip", [3, 3], [1, 1]),
        ]);
        assert_eq!(with(vec![good.clone()]), Ok(()));
        assert_eq!(good.groups(), ["stones"]);
        assert_eq!(good.piece("chip").map(|(i, _)| i), Some(1));
        // A piece off the atlas, a name twice, a set twice, a size the wrong way round.
        let off = with(vec![set(vec![piece("slab", [3, 0], [2, 1])])]);
        assert!(off.unwrap_err().contains("within the atlas"));
        let twice = set(vec![
            piece("slab", [0, 0], [1, 1]),
            piece("slab", [1, 0], [1, 1]),
        ]);
        assert!(with(vec![twice]).unwrap_err().contains("unique"));
        assert!(with(vec![good.clone(), good.clone()]).is_err());
        let mut backwards = good.clone();
        backwards.pieces[0].size = [2.0, 1.0];
        assert!(with(vec![backwards]).unwrap_err().contains("size"));
        assert!(with(vec![set(Vec::new())]).is_err());
    }
}
