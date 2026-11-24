//! The game's one UI: `canopy_ui::Ui` (menus, overlays and the in-match HUD) with its
//! theme images and on-demand images (map previews, crests, portraits) bound from the
//! cooked pack, drawn by the renderer's UI pass (`canopy_render::ui::UiLayer`) so the
//! HUD, the screens and plugged-in render targets share one texture table and one pass.
//!
//! Pack textures are straight alpha (the cooker un-premultiplies) and sRGB colour
//! textures are bound through their sRGB views, which the pass re-encodes (D33). The UI
//! draws into a non-sRGB view of the target so blending happens in sRGB space as in the
//! browser.

use crate::paths::Paths;
use anyhow::{Context, Result};
use canopy_assets::Pack;
use canopy_render::{Gpu, ui::UiLayer};
use canopy_ui::{FontSources, ImageDesc, ImageKey, TextureId, Ui, UiConfig};
use std::collections::BTreeMap;

/// First texture id the host hands out: above the renderer's render targets and its own
/// pack images.
const FIRST_TEXTURE: u32 = 1 << 20;

pub struct UiHost {
    pub ui: Ui,
    /// Image names (pack entries or theme names) already bound.
    images: BTreeMap<String, Option<ImageKey>>,
    textures: Vec<wgpu::Texture>,
    /// Textures uploaded but not yet bound in the renderer's UI pass.
    pending: Vec<(TextureId, wgpu::TextureView)>,
    next_texture: u32,
    /// Display scale (physical pixels per logical pixel).
    scale: f32,
}

impl UiHost {
    /// Builds the UI from `config/ui` and binds the theme's images from the pack.
    pub fn new(paths: &Paths, gpu: &Gpu, pack: &Pack) -> Result<Self> {
        let mut config = UiConfig::load(&paths.ui_config()).context("config/ui")?;
        config.localize(&crate::text::lookup);
        let mut ui = Ui::new(
            config,
            FontSources {
                bundled: Vec::new(),
                system: true,
            },
        )
        .map_err(|e| anyhow::anyhow!("ui: {e}"))?;
        ui.set_localizer(crate::text::lookup);
        let mut host = Self {
            ui,
            images: BTreeMap::new(),
            textures: Vec::new(),
            pending: Vec::new(),
            next_texture: FIRST_TEXTURE,
            scale: 1.0,
        };
        let theme: Vec<(String, String)> = host
            .ui
            .theme_images()
            .map(|(n, a)| (n.to_owned(), a.to_owned()))
            .collect();
        for (name, asset) in theme {
            if host.bind(gpu, pack, &name, &asset).is_none() {
                tracing::warn!(image = %name, %asset, "theme image missing from the pack");
            }
        }
        Ok(host)
    }

    pub fn set_scale(&mut self, scale: f32) {
        self.scale = scale.max(0.1);
    }

    /// Physical pixels per logical pixel.
    pub fn ui_scale(&self) -> f32 {
        self.scale
    }

    fn next_id(&mut self) -> TextureId {
        let id = TextureId(self.next_texture);
        self.next_texture += 1;
        id
    }

    /// Binds the pack texture `entry` under `name`; `None` when the pack lacks it.
    fn bind(&mut self, gpu: &Gpu, pack: &Pack, name: &str, entry: &str) -> Option<ImageKey> {
        if let Some(key) = self.images.get(name) {
            return *key;
        }
        let key = pack.texture(entry).ok().map(|texture| {
            let gpu_texture =
                canopy_render::texture::upload(&gpu.device, &gpu.queue, gpu.features, &texture);
            let view = gpu_texture.create_view(&wgpu::TextureViewDescriptor::default());
            let id = self.next_id();
            self.pending.push((id, view));
            self.textures.push(gpu_texture);
            let meta = &texture.meta;
            let srgb = gpu_texture_is_srgb(meta.format, gpu.features.bc);
            self.ui.register_image(
                name,
                ImageDesc {
                    texture: id,
                    size: [meta.source_width as f32, meta.source_height as f32],
                    uv: [0.0, 0.0, 1.0, 1.0],
                    premultiplied: false,
                    srgb_view: srgb,
                    opaque: false,
                },
            )
        });
        self.images.insert(name.to_owned(), key);
        key
    }

    /// The image of a pack entry, bound on first use.
    pub fn pack_image(&mut self, gpu: &Gpu, pack: &Pack, entry: &str) -> Option<ImageKey> {
        self.bind(gpu, pack, entry, entry)
    }

    /// Binds decoded sRGB pixels (straight alpha, RGBA8, `width × height`) under `name`:
    /// images from outside the pack (release gallery screenshots). A bound name keeps its
    /// first image.
    pub fn rgba_image(
        &mut self,
        gpu: &Gpu,
        name: &str,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Option<ImageKey> {
        if let Some(key) = self.images.get(name) {
            return *key;
        }
        if width == 0 || height == 0 || rgba.len() != (width * height * 4) as usize {
            return None;
        }
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        // A plain (non-sRGB) texture: the pass samples the stored sRGB values as they are
        // and blends in sRGB space (D33).
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(name),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        gpu.queue.write_texture(
            texture.as_image_copy(),
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            size,
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let id = self.next_id();
        self.pending.push((id, view));
        self.textures.push(texture);
        let key = self.ui.register_image(
            name,
            ImageDesc {
                texture: id,
                size: [width as f32, height as f32],
                uv: [0.0, 0.0, 1.0, 1.0],
                premultiplied: false,
                srgb_view: false,
                opaque: false,
            },
        );
        self.images.insert(name.to_owned(), Some(key));
        Some(key)
    }

    /// Binds the images uploaded since the last frame in the renderer's UI pass (before
    /// submitting a draw list that uses them).
    pub fn flush(&mut self, gpu: &Gpu, layer: &mut UiLayer) {
        for (id, view) in self.pending.drain(..) {
            layer.set_texture(gpu, id, &view);
        }
    }
}

/// Whether the uploaded texture of a stored format is sampled through an sRGB view.
fn gpu_texture_is_srgb(format: canopy_assets::TextureFormat, bc: bool) -> bool {
    let stored = if format.is_compressed() && !bc {
        format.uncompressed()
    } else {
        format
    };
    stored.is_srgb()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// The shipped theme and layouts read and compile (styles, templates, tooltips), and
    /// every screen lays out.
    #[test]
    fn the_shipped_interface_compiles() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../config/ui");
        let mut config = UiConfig::load(&dir).expect("config/ui reads");
        crate::text::localize(&mut config, &dir.join("../.."));
        // Every key a layout names is in the text library (D96).
        let text = crate::text::get();
        let missing: Vec<_> = config
            .text_keys()
            .into_iter()
            .filter(|(_, key)| text.get(key).is_none())
            .collect();
        assert!(
            missing.is_empty(),
            "layout keys missing from the text library: {missing:?}"
        );
        // CI checkouts have Git LFS pointers for the bundled fonts: lay out with the
        // system's fonts there.
        let pointers = config
            .font_data
            .iter()
            .any(|f| f.starts_with(b"version https://git-lfs"));
        if pointers {
            config.font_data.clear();
        }
        let mut ui = Ui::new(
            config,
            FontSources {
                bundled: Vec::new(),
                system: pointers,
            },
        )
        .expect("config/ui compiles");
        ui.set_viewport(1600, 900, 1.0);
        for screen in [
            "main-menu",
            "saves",
            "hud",
            "loading",
            "mission-hud",
            "releases",
            "feedback",
        ] {
            ui.show(screen, true);
            ui.frame(0.0);
            assert!(ui.find(screen).is_some(), "{screen}");
        }
        // `Game::new` disables it outside a repository checkout.
        assert!(ui.find("main-menu/editor").is_some());
        every_fixed_path_the_screens_name_is_in_the_layouts(&mut ui);
    }

    /// Every node path the screens' code names as a literal (`"lobby/start"`) is in the
    /// shipped layouts: a typo would otherwise only log once at run time.
    fn every_fixed_path_the_screens_name_is_in_the_layouts(ui: &mut Ui) {
        let documents: Vec<String> =
            std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../config/ui/layouts"))
                .expect("layouts")
                .filter_map(|e| Some(e.ok()?.path().file_stem()?.to_str()?.to_string()))
                .collect();
        for document in &documents {
            ui.show(document, true);
        }
        ui.frame(0.0);
        let screens = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/screens");
        let mut sources = Vec::new();
        let mut folders = vec![screens.clone()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(&folder).expect("a folder") {
                let path = entry.expect("a file").path();
                if path.is_dir() {
                    // The capture harness drives rows made at run time.
                    if !path.ends_with("capture") {
                        folders.push(path);
                    }
                } else if path.extension().is_some_and(|e| e == "rs") {
                    sources.push(path);
                }
            }
        }
        let mut missing = Vec::new();
        for path in sources {
            let source = std::fs::read_to_string(&path).expect("source");
            for literal in source.split('"').skip(1).step_by(2) {
                let node = literal.split('/').next().unwrap_or_default();
                let fixed = literal.contains('/')
                    && !literal.ends_with('/')
                    && literal.bytes().all(|b| {
                        b.is_ascii_lowercase() || b.is_ascii_digit() || b"/-".contains(&b)
                    });
                if fixed && documents.iter().any(|d| d == node) && ui.find(literal).is_none() {
                    missing.push(format!("{}: {literal}", path.display()));
                }
            }
        }
        assert!(missing.is_empty(), "paths no layout has: {missing:#?}");
    }
}
