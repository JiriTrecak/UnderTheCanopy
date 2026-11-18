//! The look of a world as the renderer takes it: a biome (what the world is made of, one
//! file per biome) under an atmosphere's light ([`crate::look`] composes them), and the
//! values the shaders light with, resolved from it.
//!
//! There is one lighting model (docs/renderer.md, the lighting model, D182): Unreal's
//! default lit shading under one directional sun in lux and one sky light, a fixed exposure
//! and the AgX tone curve. An atmosphere's [`Light`] holds its inputs as authored; nothing
//! here derives them from an hour or a palette. The sky light's harmonics alone are derived,
//! from its upper and lower colours, when the atmosphere gives none.

use glam::Vec3;
use serde::Deserialize;
use std::path::Path;

/// Folder of the configuration, relative to the data folder.
pub const CONFIG_FOLDER: &str = "config";
/// Biome files: `base/landscape/biomes/<biome id>.json` (the base package's).
pub const BIOMES_FOLDER: &str = "base/landscape/biomes";

/// A configuration problem: file and message.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{file}: {message}")]
pub struct ConfigError {
    pub file: String,
    pub message: String,
}

/// `#rrggbb`, sRGB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hex(pub [u8; 3]);

impl<'de> Deserialize<'de> for Hex {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        parse_hex(&text).ok_or_else(|| serde::de::Error::custom(format!("{text:?} is not #rrggbb")))
    }
}

fn parse_hex(text: &str) -> Option<Hex> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok();
    Some(Hex([byte(0)?, byte(1)?, byte(2)?]))
}

impl Hex {
    /// Linear RGB.
    pub fn linear(self) -> Vec3 {
        Vec3::from_array(self.0.map(|c| srgb_to_linear(f32::from(c) / 255.0)))
    }

    /// Display (sRGB-encoded) RGB in 0–1.
    pub fn display(self) -> Vec3 {
        Vec3::from_array(self.0.map(|c| f32::from(c) / 255.0))
    }
}

pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

// --- base/landscape/biomes/<id>.json ---------------------------------------------------------

/// Everything a map's world looks like: a biome (what the world is made of) under an
/// atmosphere (how it is lit), composed by [`crate::look`]; in this one shape for tests.
#[derive(Debug, Clone, PartialEq, Deserialize)]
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
    pub fog: Option<crate::world_fog::Fog>,
    /// The atmosphere the look was made with (`atmosphere.<name>`, [`crate::look`]).
    #[serde(default)]
    pub atmosphere_id: String,
    /// Its default weather (a map's `weather.kind`), when the map sets none.
    #[serde(default)]
    pub weather: Option<String>,
}

/// A biome's ambience loops by the hour: `day` from dawn to dusk, `night` after; one
/// alone plays all day.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BlockLook {
    /// The walls' texture: every wall's, but where a map paints one of `walls`. Where the
    /// wall has a kit, only drops no piece fits (ramp sides, odd drops) keep the texture.
    pub cliff: Option<CliffLook>,
    /// The biome's own cliff kit: modelled rock pieces standing along every wall the map
    /// leaves to the biome (`terrain/walls.grid` 0), `cliff` where nothing fits.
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
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Deserialize)]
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
    /// A cliff kit standing along these walls where its pieces fit (for `blocks.walls`
    /// entries; the biome's own wall takes `blocks.kit`).
    #[serde(default)]
    pub kit: Option<KitLook>,
}

/// A cliff kit (the cliff piece contract, D125): rock pieces the generator stands
/// along every wall run that takes it, bent along the run and stretched to fit, in one
/// rock material whose strata follow world height.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KitLook {
    /// Shown in the editor's Walls tool.
    #[serde(default)]
    pub name: String,
    /// A kit manifest (`landscape/kits/<id>.json`, `{"kit": id, "pieces": […]}`) whose
    /// pieces the kit takes when it lists none itself (resolved as the biome loads).
    #[serde(default)]
    pub manifest: Option<String>,
    #[serde(default)]
    pub pieces: Vec<KitPieceLook>,
    /// Rocks the generator lays itself along every wall's curve, ZeroSpace's way, in place
    /// of `pieces`: face rocks overlapping along the face, flat lip slabs on its top edge,
    /// rubble at its foot. The ground behind such walls is left as it is (no cap, no
    /// sinking). From the manifest's `rocks` when the kit sets none.
    #[serde(default)]
    pub rocks: Option<KitRocks>,
    pub rock: RockLook,
    /// Lay the pieces as a heap (D189) rather than by the piece contract: generic rocks,
    /// each piece's variants alike, stood densely along every wall run and stacked from its
    /// foot to its lip, turned in quarter turns (as a cliff dressed by hand from a small
    /// kit), and drawn as placed scenery is, in their own materials (not in the kit's
    /// rock). None: the contract's straight, corner and diagonal pieces.
    #[serde(default)]
    pub heap: Option<HeapLook>,
}

/// How a heap kit lays its rocks (D189). Defaults: a hand-dressed cliff of two 4 m rocks,
/// measured against the same wall lines (their middles about 1.2 m behind the edge and
/// 2.9 m under the top, stacked straight up 2.75 m a layer, turned any way, 14 % larger
/// by up to 1.6×, 4 % upside down). The plateau's top runs to the very edge over a heap
/// kit's rocks.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HeapLook {
    /// Metres between rocks along the run, and the share it varies by.
    #[serde(default = "heap_spacing")]
    pub spacing: f32,
    #[serde(default = "heap_jitter")]
    pub spacing_jitter: f32,
    /// Metres a rock's middle stands out over the drop from the edge (negative: behind
    /// it, in the plateau), and how much it varies either way.
    #[serde(default = "heap_out")]
    pub out: f32,
    #[serde(default = "heap_out_jitter")]
    pub out_jitter: f32,
    /// Metres each layer down stands further out (a cliff's lean).
    #[serde(default = "heap_lean")]
    pub lean: f32,
    /// Metres between layers of a stack, and the share each layer's step varies by (the
    /// study map's stacks stand 2.5 or 3 m apart), so a long wall's layers never line up in
    /// bands.
    #[serde(default = "heap_step")]
    pub step: f32,
    #[serde(default = "heap_step_jitter")]
    pub step_jitter: f32,
    /// Share of the layers under a top that keep the rock and turn above them (a stack, as
    /// about half the study map's are); the rest take a rock and turn of their own.
    #[serde(default = "heap_stacked")]
    pub stacked: f32,
    /// Metres the top rock's top stands over the plateau (negative: under it), and the
    /// lowest's bottom under the foot.
    #[serde(default = "heap_rise")]
    pub rise: f32,
    /// Metres the top rock's height varies by either way, station to station.
    #[serde(default = "heap_rise_jitter")]
    pub rise_jitter: f32,
    #[serde(default = "heap_sink")]
    pub sink: f32,
    /// The rocks' model height: the bottom and top of their y, metres.
    #[serde(default = "heap_extent")]
    pub extent: [f32; 2],
    /// Degrees a rock's quarter turn varies by.
    #[serde(default = "heap_turn")]
    pub turn: f32,
    /// Share of rocks stood upside down, and of those tipped by up to `tilt` degrees.
    #[serde(default = "heap_flip")]
    pub flip: f32,
    #[serde(default = "heap_tipped")]
    pub tipped: f32,
    #[serde(default = "heap_tilt")]
    pub tilt: f32,
    /// Share of rocks larger, and how much larger (least, most).
    #[serde(default = "heap_big")]
    pub big: f32,
    #[serde(default = "heap_big_scale")]
    pub big_scale: [f32; 2],
    /// How much of a wall carries rock by its drop: `[drop m, share 0–1]` points, linear
    /// between them (a low bank mostly bare, a tall cliff all rock), bare in stretches about
    /// `coverLength` metres long. Empty: every wall all rock.
    #[serde(default)]
    pub cover: Vec<[f32; 2]>,
    #[serde(default = "heap_cover_length")]
    pub cover_length: f32,
    /// Where a rock's faces take the ground under it (its colour and roughness, as a rim
    /// painted into the ground): `[from, to]`, the share of a face's normal pointing up at
    /// which it starts and at which it is all ground. None: its own rock everywhere.
    #[serde(default)]
    pub ground: Option<[f32; 2]>,
}

impl HeapLook {
    /// The share of a wall of `drop` metres that carries rock.
    pub fn cover_at(&self, drop: f32) -> f32 {
        let c = &self.cover;
        match c.iter().position(|p| p[0] > drop) {
            None => c.last().map_or(1.0, |p| p[1]),
            Some(0) => c[0][1],
            Some(i) => {
                let (a, b) = (c[i - 1], c[i]);
                a[1] + (b[1] - a[1]) * (drop - a[0]) / (b[0] - a[0]).max(1e-3)
            }
        }
    }
}

fn heap_cover_length() -> f32 {
    8.0
}

fn heap_spacing() -> f32 {
    1.4
}
fn heap_jitter() -> f32 {
    0.3
}
fn heap_out() -> f32 {
    -1.6
}
fn heap_out_jitter() -> f32 {
    2.4
}
fn heap_lean() -> f32 {
    0.0
}
fn heap_step() -> f32 {
    2.75
}
fn heap_step_jitter() -> f32 {
    0.1
}
fn heap_stacked() -> f32 {
    0.5
}
fn heap_rise_jitter() -> f32 {
    0.25
}
fn heap_rise() -> f32 {
    0.6
}
fn heap_sink() -> f32 {
    0.0
}
fn heap_extent() -> [f32; 2] {
    [-2.5, 2.5]
}
fn heap_turn() -> f32 {
    45.0
}
fn heap_flip() -> f32 {
    0.04
}
fn heap_tipped() -> f32 {
    0.1
}
fn heap_tilt() -> f32 {
    2.0
}
fn heap_big() -> f32 {
    0.14
}
fn heap_big_scale() -> [f32; 2] {
    [1.2, 1.6]
}

/// A rock kit (`KitLook::rocks`): the few rocks every wall of the kit is built from.
#[derive(Debug, Clone, PartialEq, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Deserialize)]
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

/// What a kit piece is for: a straight stretch, a convex 90° corner (`outer`), a concave
/// one (`inner`), or a 45° turn (`diagonal`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KitRole {
    Straight,
    Outer,
    Inner,
    Diagonal,
}

/// One piece of a kit, with its variants. Model space: origin on the cells' edge at the
/// wall's top, +X along the wall, +Z out over the drop, −Z the plateau. A straight piece
/// spans x 0…`length`; a corner's two arms, `length` together, meet at the origin (outer:
/// x −2…0 facing +Z, then z 0…−2 facing +X; inner: then z 0…+2 facing −X); a diagonal's
/// turn by 45° (towards −Z for an outer `turn`, +Z for an inner one).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KitPieceLook {
    pub role: KitRole,
    /// Levels it drops (3 m each): 1 or 2. Taller drops stack pieces.
    #[serde(default = "one_level")]
    pub levels: u8,
    /// Nominal length in metres (a corner's or diagonal's: both arms together).
    pub length: f32,
    /// The model asset id (a kit manifest's form), and more variants in `models` (chosen
    /// by a hash of where the piece stands, never the same twice in a row).
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub models: Vec<String>,
    /// Whether a straight piece may stand mirrored along the wall (its ends alike).
    #[serde(default = "yes")]
    pub mirrors: bool,
    /// A diagonal piece's turn.
    #[serde(default)]
    pub turn: Option<KitTurn>,
    /// Metres the piece's top plate reaches in behind the edge; the wall's top and the
    /// grass stop a metre short of it, so the ground's paint runs over its inner end.
    /// Absent: a lip only (the wall's top stops 1.3 m in).
    #[serde(default)]
    pub plate: Option<f32>,
    /// A heap kit's piece (D189): its model y from bottom to top, metres, when it is not
    /// the kit's `heap.extent` (a slab among boulders).
    #[serde(default)]
    pub extent: Option<[f32; 2]>,
}

impl KitPieceLook {
    /// Every model of the piece: `model`, then `models`.
    pub fn variants(&self) -> impl Iterator<Item = &str> {
        self.model.iter().chain(&self.models).map(String::as_str)
    }

    /// Whether a diagonal turns inward (concave).
    pub fn concave(&self) -> bool {
        self.turn == Some(KitTurn::Inner)
    }
}

/// Which way a diagonal piece turns: towards the plateau (`outer`, convex) or away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KitTurn {
    Outer,
    Inner,
}

fn yes() -> bool {
    true
}

fn one_level() -> u8 {
    1
}

/// A kit's rock: strata textures mapped by world height (bands follow world Y, so pieces
/// read as one formation) and across the wall's horizontal, triplanar; up-facing surfaces
/// near the wall's top take the ground's paint.
#[derive(Debug, Clone, PartialEq, Deserialize)]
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
    /// How far below the wall's top up-facing rock takes the ground's paint, metres.
    #[serde(default = "default_paint_depth")]
    pub paint_depth: f32,
    /// Metres the lips sink at the most, wandering along every run, so no top line is
    /// level.
    #[serde(default = "default_lip_sink")]
    pub lip_sink: f32,
    /// Metres the lips bite back from the edge at the most (never out over the drop), so
    /// no top line runs straight.
    #[serde(default = "default_lip_bite")]
    pub lip_bite: f32,
    /// The colour its up-facing rock takes over the rock's own, its cracks and light kept
    /// (a lighter "top" layer, D144); from the kit manifest's `top` unless the biome sets
    /// one. None: a little lighter than the rock.
    #[serde(default)]
    pub top: Option<RockTop>,
    /// A grade of its own colour (its faces, and what the top colour leaves), from the kit
    /// manifest's `face` unless the biome sets one. None: as the pieces are.
    #[serde(default)]
    pub face: Option<RockFace>,
}

/// A kit rock's grade.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RockFace {
    /// Brightness factor.
    #[serde(default = "one")]
    pub gain: f32,
    /// Saturation factor (0 grey, 1 as it is).
    #[serde(default = "one")]
    pub saturation: f32,
}

/// A kit rock's top colour.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RockTop {
    pub tint: Hex,
    /// How much of the top colour up-facing rock takes (0–1).
    #[serde(default = "one")]
    pub strength: f32,
}

fn default_lip_bite() -> f32 {
    0.55
}

fn default_lip_sink() -> f32 {
    0.45
}

fn default_paint_depth() -> f32 {
    0.8
}

/// A set of ground details (D133, `landscape/details/<id>.json`): flat cut-outs of one
/// atlas a map presses onto its ground, stones, pebbles, stains, cracks, fallen leaves.
/// Shown only: nothing in the simulation reads them.
#[derive(Debug, Clone, PartialEq, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Deserialize)]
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
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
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

/// A map's weather motes ([`crate::motes`]): how many of each are drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Motes {
    /// Snowflakes falling round the view (a map's snow).
    pub snow: u32,
    /// Raindrops streaking down round the view (a map's rain).
    pub rain: u32,
    /// Fireflies drifting low over the ground round the view (an enchanted forest).
    pub fireflies: u32,
}

/// A map's weather (`landscape.environment.weather`): what drifts through the air. It never
/// changes the light.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Weather {
    #[default]
    Clear,
    Rain,
    Snow,
    /// Fireflies drifting low over the ground (D92).
    EnchantedForest,
}

impl Weather {
    /// The motes this weather draws.
    pub fn motes(self) -> Motes {
        match self {
            Weather::Clear => Motes::default(),
            Weather::Snow => Motes {
                snow: 9000,
                ..Motes::default()
            },
            Weather::Rain => Motes {
                rain: 12000,
                ..Motes::default()
            },
            Weather::EnchantedForest => Motes {
                fireflies: 280,
                ..Motes::default()
            },
        }
    }
}

/// An atmosphere's light (docs/renderer.md, the lighting model, D182): one directional
/// light, one sky light, a fixed exposure; their units as Unreal takes them (lux for the sun,
/// radiance for the sky), colours linear.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Light {
    /// Unit vector towards the sun, in the world's frame.
    pub sun_direction: [f32; 3],
    /// The sun's linear colour (its light colour times its temperature's).
    pub sun_color: [f32; 3],
    /// The sun's illuminance (Unreal's directional `Intensity`, lux).
    pub sun_intensity: f32,
    /// The sky light's linear radiance (its upper hemisphere, as an upward face sees it).
    pub sky_color: [f32; 3],
    pub sky_intensity: f32,
    /// The lower hemisphere's linear radiance (Unreal's `LowerHemisphereColor`).
    pub lower_color: [f32; 3],
    /// The sky light's radiance as 9 spherical-harmonic coefficients in the world's frame
    /// (lighting.wgsl `environment_irradiance`), before `sky_intensity`; without them the
    /// sky is the upper colour over the lower.
    #[serde(default)]
    pub sky_sh: Option<[[f32; 3]; 9]>,
    /// Scene-referred light times this before the tone curve (Unreal's exposure).
    pub exposure: f32,
    /// The average brightness Unreal's reflection environment normalises reflections by (its
    /// reflection captures' and sky light's, composited): reflections are scaled by a
    /// surface's indirect irradiance over this, so they dim where little light arrives.
    /// None: reflections as they are.
    #[serde(default)]
    pub reflection_average: Option<f32>,
    /// Unreal's screen-space ambient occlusion with its post-process settings; none without.
    #[serde(default)]
    pub ambient_occlusion: Option<crate::occlusion::Settings>,
    /// The stationary sun's dynamic shadow distance, metres (Unreal's
    /// `DynamicShadowDistanceStationaryLight`): inside it every surface takes the live shadow
    /// cascades, as Unreal's shade the whole scene there; beyond it lightmapped surfaces
    /// take their baked shadow, faded in over the last tenth.
    #[serde(default = "default_shadow_distance")]
    pub dynamic_shadow_distance: f32,
    /// The sun's live shadows as Unreal's cascades, out to `dynamic_shadow_distance`.
    #[serde(default)]
    pub shadow_cascades: Cascades,
    /// How ground out of sight is shown; none: as in sight.
    #[serde(default)]
    pub fog_of_war: Option<FogOfWarLook>,
    /// What follows the tone mapper: Unreal's FXAA, then a luma sharpen; none: the tone
    /// mapper's picture as it is.
    #[serde(default)]
    pub finish: Option<FinishLook>,
    /// Metres over its base above which a giant (scenery with the `canopy` capability)
    /// casts no shadow (D64): its crown or cap above stays in view but leaves the playable
    /// ground in the map's own light; its stalk or bole below keeps its long shadow.
    #[serde(default = "default_shadow_ceiling")]
    pub shadow_ceiling: f32,
    /// Unreal's natural (cos⁴) vignette, 0–1.
    #[serde(default)]
    pub vignette: f32,
    /// A 16³ look-up table blended over the identity on the tone curve's display-encoded
    /// output, as Unreal's `ColorGradingLUT`.
    #[serde(default)]
    pub lut: Option<GradeLut>,
}

/// The dynamic shadow distance of an atmosphere that sets none, metres.
pub const DEFAULT_SHADOW_DISTANCE: f32 = 140.0;
/// The giants' shadow ceiling of an atmosphere that sets none, metres (D64).
pub const DEFAULT_SHADOW_CEILING: f32 = 30.0;

fn default_shadow_distance() -> f32 {
    DEFAULT_SHADOW_DISTANCE
}

fn default_shadow_ceiling() -> f32 {
    DEFAULT_SHADOW_CEILING
}

impl Light {
    /// What makes the light unreadable: values out of their ranges.
    pub fn check(&self) -> Result<(), String> {
        let range = |name: &str, value: f32, min: f32, max: f32| {
            if value.is_finite() && (min..=max).contains(&value) {
                Ok(())
            } else {
                Err(format!(
                    "light.{name} must be within {min}–{max}, got {value}"
                ))
            }
        };
        let colour =
            |name: &str, c: [f32; 3]| c.iter().try_for_each(|&v| range(name, v, 0.0, 64.0));
        if Vec3::from_array(self.sun_direction).length() <= 1e-3 {
            return Err("light.sunDirection must point somewhere".into());
        }
        colour("sunColor", self.sun_color)?;
        colour("skyColor", self.sky_color)?;
        colour("lowerColor", self.lower_color)?;
        range("sunIntensity", self.sun_intensity, 0.0, 200_000.0)?;
        range("skyIntensity", self.sky_intensity, 0.0, 100_000.0)?;
        range("exposure", self.exposure, 1e-6, 1000.0)?;
        range(
            "dynamicShadowDistance",
            self.dynamic_shadow_distance,
            10.0,
            2000.0,
        )?;
        let c = &self.shadow_cascades;
        if !(c.resolution.is_power_of_two() && (512..=4096).contains(&c.resolution)) {
            return Err(
                "light.shadowCascades.resolution must be a power of two in 512–4096".into(),
            );
        }
        range("shadowCascades.exponent", c.exponent, 1.0, 8.0)?;
        range("shadowCascades.transition", c.transition, 0.0, 0.5)?;
        range("shadowCeiling", self.shadow_ceiling, 5.0, 500.0)?;
        range("vignette", self.vignette, 0.0, 1.0)?;
        if let Some(o) = &self.ambient_occlusion {
            range("ambientOcclusion.quality", o.quality, 0.0, 100.0)?;
            range("ambientOcclusion.intensity", o.intensity, 0.0, 1.0)?;
        }
        if let Some(lut) = &self.lut
            && lut.rgb.len() != GradeLut::SIZE.pow(3) * 6
        {
            return Err("light.lut.rgb must hold 4096 rrggbb entries".into());
        }
        Ok(())
    }
}

/// Unreal's cascaded shadow maps for its directional light ([`crate::shadow::cascades`]): two
/// cascades, the split at 1 / (1 + `exponent`) of the dynamic shadow distance.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Cascades {
    /// Texels across each cascade's map.
    pub resolution: u32,
    /// Unreal's `CascadeDistributionExponent`.
    pub exponent: f32,
    /// The share of the near cascade's length it crosses into the far one over.
    pub transition: f32,
}

impl Default for Cascades {
    /// Unreal's defaults for a stationary sun (its exponent and transition), at 2048 texels.
    fn default() -> Self {
        Self {
            resolution: 2048,
            exponent: 3.0,
            transition: 0.1,
        }
    }
}

/// The passes after the tone mapper (`shaders/finish.wgsl`): Unreal's FXAA on the display
/// colour, then a luma sharpen.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FinishLook {
    pub sharpen_intensity: f32,
    pub sharpen_clamp: f32,
    pub sharpen_relaxation: f32,
    /// Centimetres of depth between neighbours at which the sharpening is still whole.
    pub sharpen_depth_threshold: f32,
}

/// The fog of war (a post-process material before the tone mapper): out of sight the scene's
/// light becomes saturate(0.8 x light + 0.1) x `color`, a quarter desaturated.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FogOfWarLook {
    pub color: [f32; 3],
    /// Metres between the 16 rings the sight's edge is blurred over.
    pub ring: f32,
    /// Metres one repeat of the edge's drifting noise covers.
    pub noise_tile: f32,
    /// The fog's strength multiplier and sum: the scene's own share
    /// is saturate(multiplier x the display-encoded sight + sum).
    pub strength_multiplier: f32,
    pub strength_sum: f32,
}

/// Bloom of highlights over `threshold` (linear light), added before the exposure. An
/// atmosphere without `bloom` has none.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bloom {
    pub strength: f32,
    pub threshold: f32,
    pub knee: f32,
    pub radius: f32,
}

impl Bloom {
    /// No bloom.
    pub const OFF: Self = Self {
        strength: 0.0,
        threshold: 1.0,
        knee: 0.1,
        radius: 1.0,
    };
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GradeLut {
    pub intensity: f32,
    /// 4096 `rrggbb` entries, red fastest.
    pub rgb: String,
}

impl GradeLut {
    const SIZE: usize = 16;

    /// The table at `c` (0–1 each), trilinear.
    fn sample(&self, c: Vec3) -> Vec3 {
        let n = Self::SIZE;
        let bytes = self.rgb.as_bytes();
        let at = |r: usize, g: usize, b: usize| {
            let i = ((b * n + g) * n + r) * 6;
            let ch = |k: usize| {
                std::str::from_utf8(bytes.get(i + k..i + k + 2).unwrap_or(b"00"))
                    .ok()
                    .and_then(|h| u8::from_str_radix(h, 16).ok())
                    .unwrap_or(0) as f32
                    / 255.0
            };
            Vec3::new(ch(0), ch(2), ch(4))
        };
        let p = c.clamp(Vec3::ZERO, Vec3::ONE) * (n - 1) as f32;
        let i = p.floor().min(Vec3::splat((n - 2) as f32));
        let f = p - i;
        let (r, g, b) = (i.x as usize, i.y as usize, i.z as usize);
        let mut out = Vec3::ZERO;
        for (db, wb) in [(0, 1.0 - f.z), (1, f.z)] {
            for (dg, wg) in [(0, 1.0 - f.y), (1, f.y)] {
                for (dr, wr) in [(0, 1.0 - f.x), (1, f.x)] {
                    out += at(r + dr, g + dg, b + db) * (wr * wg * wb);
                }
            }
        }
        out
    }
}

/// Most extra ground layers a biome may carry (`terrain.extra`). With the six built-in
/// ones and the map's painted walls they stay under the renderer's
/// [`crate::terrain::MAX_LAYERS`]; only the layers a map paints upload their textures.
pub const MAX_EXTRA_GROUNDS: usize = 32;

/// The six built-in ground layers. Which grid drives each is the renderer's rule (old
/// `authoredTerrain`): soil is the base, grass follows the grass coverage, dirt and stones
/// paint channels, waterbed the water depth and rock the rock coverage and slope.
#[derive(Debug, Clone, PartialEq, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Deserialize)]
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
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroundCover {
    pub radius: f32,
    pub strength: f32,
}

pub(crate) fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, ConfigError> {
    let file = path.display().to_string();
    let error = |message: String| ConfigError {
        file: file.clone(),
        message,
    };
    let bytes = std::fs::read(path).map_err(|e| error(e.to_string()))?;
    serde_json::from_slice(&bytes).map_err(|e| error(e.to_string()))
}

fn one() -> f32 {
    1.0
}

impl BiomeConfig {
    /// Reads and checks `base/landscape/biomes/<biome>.json` under the data folder under
    /// its default atmosphere (`base/landscape/atmospheres/`); [`crate::look`] for maps
    /// of other packages, chosen atmospheres and a map's overrides.
    pub fn load(data: &Path, biome: &str) -> Result<Self, ConfigError> {
        let sources = crate::look::Sources::base(data);
        crate::look::load(&sources, biome, None, None)
    }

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

// --- Resolved values -----------------------------------------------------------------

/// What the shaders light with: an atmosphere's [`Light`] as the passes take it.
#[derive(Debug, Clone, PartialEq)]
pub struct Lighting {
    /// Unit vector towards the sun.
    pub sun_direction: Vec3,
    /// Linear irradiance of the sun (colour × intensity, lux).
    pub sun: Vec3,
    /// The sun's colour and intensity separately (`sun = sun_color · sun_intensity`).
    pub sun_color: Vec3,
    pub sun_intensity: f32,
    /// The sky light's upper and lower hemispheres' radiance, times its intensity.
    pub sky: Vec3,
    pub lower: Vec3,
    /// Background colour behind the world (linear, may exceed 1): the sky's.
    pub background: Vec3,
    /// The sky light's radiance as spherical harmonics (y up), times its intensity.
    pub environment: [Vec3; 9],
    /// The average brightness reflections are normalised by ([`Light::reflection_average`]);
    /// 0: none.
    pub reflection_average: f32,
    /// Unreal's screen-space ambient occlusion ([`Light::ambient_occlusion`]).
    pub occlusion: Option<crate::occlusion::Settings>,
    /// Metres over a giant's base above which it casts no shadow
    /// ([`Light::shadow_ceiling`]).
    pub shadow_ceiling: f32,
    /// Scene light times this before the tone curve.
    pub exposure: f32,
    /// The stationary sun's dynamic shadow distance, metres: the cascades' reach.
    pub dynamic_shadow_distance: f32,
    /// Unreal's shadow cascades for the sun.
    pub cascades: Cascades,
    /// The fog of war's look; none: ground out of sight is shown as in sight.
    pub fog_of_war: Option<FogOfWarLook>,
    /// The passes after the tone mapper; none without.
    pub finish: Option<FinishLook>,
    /// Unreal's natural vignette, 0–1.
    pub vignette: f32,
    /// The world fog (none unless the atmosphere or the map sets one).
    pub fog: crate::world_fog::WorldFog,
}

/// Hours wrapped to 0–24.
pub fn wrap_hour(hour: f32) -> f32 {
    if hour.is_finite() {
        hour.rem_euclid(24.0)
    } else {
        0.0
    }
}

impl Lighting {
    /// A look's light.
    pub fn resolve(biome: &BiomeConfig) -> Self {
        Self::of(&biome.light, biome.fog.as_ref())
    }

    /// The sun and the sky light as Unreal takes them, under `fog`.
    pub fn of(u: &Light, fog: Option<&crate::world_fog::Fog>) -> Self {
        let color = Vec3::from_array(u.sun_color);
        let sky = Vec3::from_array(u.sky_color) * u.sky_intensity;
        let lower = Vec3::from_array(u.lower_color) * u.sky_intensity;
        // The sky light as the environment's harmonics: its light and its reflections.
        let environment = match u.sky_sh {
            Some(sh) => sh.map(|c| Vec3::from_array(c) * u.sky_intensity),
            None => sky_harmonics(sky, lower),
        };
        Self {
            sun_direction: Vec3::from_array(u.sun_direction).normalize_or(Vec3::Y),
            sun: color * u.sun_intensity,
            sun_color: color,
            sun_intensity: u.sun_intensity,
            sky,
            lower,
            background: sky,
            environment,
            reflection_average: u.reflection_average.unwrap_or(0.0).max(0.0),
            occlusion: u.ambient_occlusion,
            shadow_ceiling: u.shadow_ceiling,
            exposure: u.exposure.max(1e-6),
            dynamic_shadow_distance: u.dynamic_shadow_distance.max(1.0),
            cascades: u.shadow_cascades,
            fog_of_war: u.fog_of_war,
            finish: u.finish,
            vignette: u.vignette,
            fog: crate::world_fog::WorldFog::of(fog),
        }
    }
}

/// A sky of radiance `up` over a ground of radiance `down` as order-2 spherical harmonics
/// (y up): the constant and the up-down terms.
pub fn sky_harmonics(up: Vec3, down: Vec3) -> [Vec3; 9] {
    let mut e = [Vec3::ZERO; 9];
    e[0] = (up + down) * 0.5 * (4.0 * std::f32::consts::PI).sqrt();
    e[1] = (up - down) * 0.5 * 0.488_603 * 2.0 * std::f32::consts::PI;
    e
}

// --- Colour grade --------------------------------------------------------------------

/// Edge length of the baked grade volume.
pub const GRADE_SIZE: u32 = 32;

/// Bakes the light's look-up table (the identity without one) into a [`GRADE_SIZE`]³ RGBA8
/// volume (red fastest): the post pass looks it up with the tone curve's display-encoded
/// colour.
pub fn bake_grade(lut: Option<&GradeLut>) -> Vec<u8> {
    let n = GRADE_SIZE;
    let mut out = Vec::with_capacity((n * n * n * 4) as usize);
    for b in 0..n {
        for g in 0..n {
            for r in 0..n {
                let c = Vec3::new(r as f32, g as f32, b as f32) / (n - 1) as f32;
                let c = match lut {
                    Some(lut) => c.lerp(lut.sample(c), lut.intensity),
                    None => c,
                }
                .clamp(Vec3::ZERO, Vec3::ONE);
                out.extend(c.to_array().map(|v| (v * 255.0).round() as u8));
                out.push(255);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// An atmosphere that leaves the shadows to the engine gets Unreal's cascades out to the
    /// default distance; a light out of its ranges is refused.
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

    /// Without harmonics of its own, the sky light faces up at its upper colour and down at
    /// its lower one.
    #[test]
    fn the_sky_light_is_its_upper_colour_over_its_lower() {
        let lit = Lighting::resolve(&biome());
        let e = lit.environment;
        // Radiance along +y and −y from the constant and the up-down terms.
        let along = |y: f32| e[0] * 0.282_095 + e[1] * 0.488_603 * y;
        let up = along(1.0) / (2.0 * std::f32::consts::PI);
        assert!((along(1.0) - along(-1.0)).dot(Vec3::ONE) > 0.0);
        assert!(up.x > 0.0 && lit.sky.distance(lit.background) < 1e-6);
        assert!(lit.sun.distance(Vec3::new(10.0, 8.0, 6.0)) < 1e-4);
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

    #[test]
    fn a_grade_without_a_table_is_the_identity() {
        let volume = bake_grade(None);
        assert_eq!(volume.len(), (GRADE_SIZE.pow(3) * 4) as usize);
        for (i, texel) in volume.chunks_exact(4).enumerate() {
            let i = i as u32;
            let expect =
                [i % 32, (i / 32) % 32, i / 1024].map(|v| (v as f32 / 31.0 * 255.0).round() as u8);
            assert_eq!(&texel[..3], &expect);
        }
    }
}
