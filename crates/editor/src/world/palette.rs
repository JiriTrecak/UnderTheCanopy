//! Pictures for the tool strip's pickers, so a choice shows what it lays down: each block
//! kind as the biome's ground texture for it, each cliff face as its texture, and what
//! Place puts down as its icon. Made from the cooked pack when a map's biome is first
//! seen (icons as they are first shown); uploaded to egui as the strip first draws them.

use canopy_assets::Pack;
use canopy_content::map::blocks::BlockKind;
use egui::{ColorImage, TextureHandle};
use std::sync::Arc;

/// One thing a picker offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Kind(BlockKind),
    /// The Detail brush's eraser.
    Eraser,
    /// A piece of one of the biome's detail sets: the set's place among them, the piece's
    /// in the set.
    Piece(u8, u16),
    /// A group of a detail set's pieces, mixed: the set's place, the group's first piece.
    Mix(u8, u16),
}

/// The generated previews' file type: small, lossy pictures of rendered stages.
pub const PREVIEW_EXTENSION: &str = "jpg";

/// Pictures smaller than this are taken from a larger mip.
const SIZE: u32 = 96;

#[derive(Clone, Default)]
pub struct Palette {
    /// The biome the pictures are of.
    pub biome: String,
    images: Vec<(Choice, Arc<ColorImage>)>,
    textures: Vec<(Choice, TextureHandle)>,
    /// The pack icons come from, and the icons shown so far by pack entry (none when the
    /// entry has no picture).
    pack: Option<Arc<Pack>>,
    icons: Vec<(String, Option<TextureHandle>)>,
    /// The package's generated previews (`previews/`, `canopy previews`), and those shown so
    /// far by key (none when the key has no picture).
    previews: Option<std::path::PathBuf>,
    shown: Vec<(String, Option<TextureHandle>)>,
    /// When the previews' folder last changed (`canopy previews` touches it when done).
    made: Option<std::time::SystemTime>,
}

impl std::fmt::Debug for Palette {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Palette")
            .field("biome", &self.biome)
            .field("pictures", &self.images.len())
            .finish()
    }
}

impl Palette {
    /// The pictures of `biome`'s ground and of what maps place.
    pub fn new(biome: &str, pack: &Arc<Pack>, look: &canopy_scene::Look) -> Self {
        let mut images = Vec::new();
        let mut add = |choice: Choice, entry: Option<String>, opaque: bool| {
            if let Some(image) = entry.and_then(|e| picture(pack, &e, opaque)) {
                images.push((choice, Arc::new(image)));
            }
        };
        let terrain = &look.biome.terrain;
        let tile = |asset: &str| Some(format!("{asset}/data.bin"));
        add(
            Choice::Kind(BlockKind::Ground),
            tile(&terrain.soil.albedo),
            true,
        );
        add(
            Choice::Kind(BlockKind::Wall),
            tile(&terrain.grass.albedo),
            true,
        );
        add(
            Choice::Kind(BlockKind::Rock),
            tile(&terrain.rock.albedo),
            true,
        );
        // The ground details' pieces, cut from their sets' sheets.
        for (s, set) in look.biome.details.iter().enumerate() {
            let Some(sheet) = sheet(pack, &set.albedo) else {
                continue;
            };
            let cut: Vec<ColorImage> = set
                .pieces
                .iter()
                .map(|p| piece(&sheet, set.cells, p))
                .collect();
            for group in set.groups() {
                let of = || (0..set.pieces.len()).filter(|&i| set.pieces[i].group == group);
                let Some(first) = of().next() else {
                    continue;
                };
                let four: Vec<&ColorImage> = of().take(4).map(|i| &cut[i]).collect();
                images.push((
                    Choice::Mix(s as u8, first as u16),
                    Arc::new(quarters(&four)),
                ));
            }
            for (i, image) in cut.into_iter().enumerate() {
                images.push((Choice::Piece(s as u8, i as u16), Arc::new(image)));
            }
        }
        Self {
            biome: biome.to_string(),
            images,
            textures: Vec::new(),
            pack: Some(pack.clone()),
            icons: Vec::new(),
            previews: None,
            shown: Vec::new(),
            made: None,
        }
    }

    /// Where the package's previews are (`<package>/previews`); pictures are read again
    /// when the folder was made again.
    pub fn set_previews(&mut self, dir: Option<std::path::PathBuf>) {
        let made = dir
            .as_ref()
            .and_then(|d| std::fs::metadata(d).ok())
            .and_then(|m| m.modified().ok());
        if self.previews != dir || self.made != made {
            self.previews = dir;
            self.made = made;
            self.shown.clear();
        }
    }

    /// The generated preview `key` (`scenery/<id>`, `patch/<id>`, `soil/<texture>`…: the
    /// file `previews/<key>.jpg`), if it has been made.
    pub fn preview(&mut self, ctx: &egui::Context, key: &str) -> Option<egui::TextureId> {
        if let Some((_, t)) = self.shown.iter().find(|(k, _)| k == key) {
            return t.as_ref().map(TextureHandle::id);
        }
        let image = self
            .previews
            .as_ref()
            .map(|dir| dir.join(format!("{key}.{PREVIEW_EXTENSION}")))
            .and_then(|file| image::open(file).ok())
            .map(|image| {
                let image = image.to_rgba8();
                ColorImage::from_rgba_unmultiplied(
                    [image.width() as usize, image.height() as usize],
                    image.as_raw(),
                )
            });
        let handle = image.map(|image| {
            ctx.load_texture(
                format!("block-palette/preview/{key}"),
                image,
                egui::TextureOptions::LINEAR,
            )
        });
        let id = handle.as_ref().map(TextureHandle::id);
        self.shown.push((key.to_string(), handle));
        id
    }

    /// The picture of pack entry `entry` (an icon's `…/image.png`), if it has one.
    pub fn icon(&mut self, ctx: &egui::Context, entry: &str) -> Option<egui::TextureId> {
        if let Some((_, t)) = self.icons.iter().find(|(e, _)| e == entry) {
            return t.as_ref().map(TextureHandle::id);
        }
        let image = self
            .pack
            .as_ref()
            .and_then(|pack| picture(pack, entry, false));
        let handle = image.map(|image| {
            ctx.load_texture(
                format!("block-palette/icon/{entry}"),
                image,
                egui::TextureOptions::LINEAR,
            )
        });
        let id = handle.as_ref().map(TextureHandle::id);
        self.icons.push((entry.to_string(), handle));
        id
    }

    /// The pack the pictures come from.
    pub fn pack(&self) -> Option<&Arc<Pack>> {
        self.pack.as_ref()
    }

    /// The picture of ground texture `asset` (its albedo tile, opaque), if the pack has it.
    pub fn ground(&mut self, ctx: &egui::Context, asset: &str) -> Option<egui::TextureId> {
        let entry = format!("{asset}/data.bin");
        if let Some((_, t)) = self.icons.iter().find(|(e, _)| *e == entry) {
            return t.as_ref().map(TextureHandle::id);
        }
        let image = self
            .pack
            .as_ref()
            .and_then(|pack| picture(pack, &entry, true));
        let handle = image.map(|image| {
            ctx.load_texture(
                format!("block-palette/ground/{asset}"),
                image,
                egui::TextureOptions::LINEAR,
            )
        });
        let id = handle.as_ref().map(TextureHandle::id);
        self.icons.push((entry, handle));
        id
    }

    /// Ground texture `asset`'s tile, large and repeating, for a brush's preview on the
    /// ground (its albedo, opaque), if the pack has it.
    pub fn ground_tile(&mut self, ctx: &egui::Context, asset: &str) -> Option<egui::TextureId> {
        let key = format!("{asset}/data.bin#tile");
        if let Some((_, t)) = self.icons.iter().find(|(e, _)| *e == key) {
            return t.as_ref().map(TextureHandle::id);
        }
        let image = self
            .pack
            .as_ref()
            .and_then(|pack| picture_of(pack, &format!("{asset}/data.bin"), true, TILE));
        let handle = image.map(|image| {
            ctx.load_texture(
                format!("block-palette/tile/{asset}"),
                image,
                egui::TextureOptions::LINEAR_REPEAT,
            )
        });
        let id = handle.as_ref().map(TextureHandle::id);
        self.icons.push((key, handle));
        id
    }

    /// `choice`'s picture, if it has one.
    pub fn texture(&mut self, ctx: &egui::Context, choice: Choice) -> Option<egui::TextureId> {
        if let Some((_, t)) = self.textures.iter().find(|(c, _)| *c == choice) {
            return Some(t.id());
        }
        let (_, image) = self.images.iter().find(|(c, _)| *c == choice)?;
        let handle = ctx.load_texture(
            format!("block-palette/{}/{choice:?}", self.biome),
            image.clone(),
            egui::TextureOptions::LINEAR,
        );
        let id = handle.id();
        self.textures.push((choice, handle));
        Some(id)
    }
}

/// A detail set's sheet: a mip about a thousand texels wide, straight alpha.
struct Sheet {
    width: usize,
    height: usize,
    texels: Vec<u8>,
}

fn sheet(pack: &Pack, entry: &str) -> Option<Sheet> {
    let texture = pack.texture(entry).ok()?;
    let level = (0..texture.meta.mips.len())
        .rev()
        .find(|&l| texture.level_extent(l).0 >= 1024)
        .unwrap_or(0);
    let (w, h, _) = texture.level_extent(level);
    let mut texels = texture.decode_level(level);
    let len = (w * h * 4) as usize;
    if texels.len() < len {
        return None;
    }
    texels.truncate(len);
    Some(Sheet {
        width: w as usize,
        height: h as usize,
        texels,
    })
}

/// A piece of a sheet of `cells` squares a side, whole in a [`SIZE`] square.
fn piece(sheet: &Sheet, cells: u32, piece: &canopy_render::environment::DetailPiece) -> ColorImage {
    let size = SIZE as usize;
    let cell = [
        sheet.width as f32 / cells.max(1) as f32,
        sheet.height as f32 / cells.max(1) as f32,
    ];
    let from = [
        piece.cell[0] as f32 * cell[0],
        piece.cell[1] as f32 * cell[1],
    ];
    let span = [
        piece.span[0] as f32 * cell[0],
        piece.span[1] as f32 * cell[1],
    ];
    // Sheet texels for each of the picture's, the piece in its middle.
    let step = span[0].max(span[1]) / size as f32;
    let mut out = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            // The texels under this one, averaged by their coverage.
            let lo = [
                from[0] + span[0] * 0.5 + (x as f32 - size as f32 * 0.5) * step,
                from[1] + span[1] * 0.5 + (y as f32 - size as f32 * 0.5) * step,
            ];
            let mut sum = [0.0f32; 4];
            let mut count = 0.0f32;
            let taps = (step.ceil() as usize).clamp(1, 4);
            for ty in 0..taps {
                for tx in 0..taps {
                    let sx = lo[0] + (tx as f32 + 0.5) * step / taps as f32;
                    let sy = lo[1] + (ty as f32 + 0.5) * step / taps as f32;
                    count += 1.0;
                    if sx < from[0]
                        || sy < from[1]
                        || sx >= from[0] + span[0]
                        || sy >= from[1] + span[1]
                    {
                        continue;
                    }
                    let (sx, sy) = (
                        (sx as usize).min(sheet.width - 1),
                        (sy as usize).min(sheet.height - 1),
                    );
                    let px = &sheet.texels[(sy * sheet.width + sx) * 4..][..4];
                    let a = px[3] as f32 / 255.0;
                    for c in 0..3 {
                        sum[c] += px[c] as f32 * a;
                    }
                    sum[3] += a;
                }
            }
            let o = &mut out[(y * size + x) * 4..][..4];
            if sum[3] > 0.0 {
                for c in 0..3 {
                    o[c] = (sum[c] / sum[3]).round() as u8;
                }
                o[3] = (sum[3] / count * 255.0).round() as u8;
            }
        }
    }
    ColorImage::from_rgba_unmultiplied([size, size], &out)
}

/// Up to four pictures of one size, each in a quarter of one as large.
fn quarters(pictures: &[&ColorImage]) -> ColorImage {
    let size = SIZE as usize;
    let mut out = ColorImage::filled([size, size], egui::Color32::TRANSPARENT);
    let half = size / 2;
    for (n, picture) in pictures.iter().enumerate() {
        // One alone fills the square.
        if pictures.len() == 1 {
            return (*picture).clone();
        }
        let (ox, oy) = ((n % 2) * half, (n / 2) * half);
        for y in 0..half {
            for x in 0..half {
                out.pixels[(oy + y) * size + ox + x] = picture.pixels[(y * 2) * size + x * 2];
            }
        }
    }
    out
}

/// A pack texture's first mip of at least [`SIZE`], as an image; `opaque` drops its alpha
/// (a ground texture's roughness).
fn picture(pack: &Pack, entry: &str, opaque: bool) -> Option<ColorImage> {
    picture_of(pack, entry, opaque, SIZE)
}

/// A ground tile's size in a brush's preview.
const TILE: u32 = 512;

/// A pack texture's first mip of at least `size`, as an image; `opaque` drops its alpha.
fn picture_of(pack: &Pack, entry: &str, opaque: bool, size: u32) -> Option<ColorImage> {
    let texture = pack.texture(entry).ok()?;
    let levels = texture.meta.mips.len();
    let level = (0..levels)
        .rev()
        .find(|&l| {
            let (w, h, _) = texture.level_extent(l);
            w.min(h) >= size
        })
        .unwrap_or(0);
    let (w, h, _) = texture.level_extent(level);
    let mut texels = texture.decode_level(level);
    // A texture array's first layer.
    let len = (w * h * 4) as usize;
    if texels.len() < len {
        return None;
    }
    texels.truncate(len);
    if opaque {
        for px in texels.chunks_exact_mut(4) {
            px[3] = 255;
        }
    }
    Some(ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        &texels,
    ))
}
