//! The reference overlay (docs/editor.md): a picture from disk laid over the map's view to
//! match a scene to it — normal blend at an opacity, difference, or its outlines alone —
//! with the view letterboxed to the picture's aspect so a camera framed like the picture's
//! lines up. Its panel also gives the camera as `canopy shot` arguments and takes such
//! arguments to jump there, so a view matched here renders headless identically. The
//! picture's path, opacity and blend are remembered per map in the user folder, never in
//! the map; the picture itself is only read.

use crate::map::Camera;
use crate::reference_overlay::{Blend, Overlay, Picture};
use crate::theme::*;
use canopy_render::camera::{GAME_PITCH_DEGREES, Lens, game_fov_degrees};
use egui::{Align2, Id, Order, Rect, RichText, Ui, vec2};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The key that shows and hides the overlay.
pub const KEY: egui::Key = egui::Key::I;

/// The closest zoom a shot's `--camera` takes (`game/src/view.rs`, `FREE_MIN_ZOOM`).
pub const FREE_MIN_ZOOM: f32 = 0.05;
/// The farthest zoom a shot takes (the spectator's).
const MAX_ZOOM: f32 = 6.0;

/// The overlay's state in a map's session.
#[derive(Debug, Clone)]
pub struct Reference {
    /// The picture's file, as typed or picked.
    pub path: String,
    /// Whether the overlay shows (I).
    pub shown: bool,
    pub opacity: f32,
    pub blend: Blend,
    /// The picture read from `loaded`.
    pub picture: Option<Arc<Picture>>,
    loaded: String,
    pub error: Option<String>,
    /// Whether the panel shows.
    pub open: bool,
    /// The view preset being typed or pasted.
    pub paste: String,
    /// The user folder, where the settings are remembered; and whether this map's were
    /// read yet.
    pub user: Option<PathBuf>,
    restored: bool,
    /// The viewport's size in pixels last frame (the preset's `--size` when no picture).
    pub pixels: [u32; 2],
}

impl Default for Reference {
    fn default() -> Self {
        Self {
            path: String::new(),
            shown: false,
            opacity: 0.5,
            blend: Blend::Normal,
            picture: None,
            loaded: String::new(),
            error: None,
            open: false,
            paste: String::new(),
            user: None,
            restored: false,
            pixels: [0, 0],
        }
    }
}

/// What is remembered of a map's overlay.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
struct Stored {
    path: String,
    opacity: f32,
    blend: String,
    shown: bool,
}

const FILE: &str = "editor/references.json";

fn read_all(user: &Path) -> BTreeMap<String, Stored> {
    std::fs::read_to_string(user.join(FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

impl Reference {
    /// What the stage lays over the picture, while the overlay shows.
    pub fn overlay(&self) -> Option<Overlay> {
        let picture = self.picture.clone().filter(|_| self.shown)?;
        Some(Overlay {
            picture,
            opacity: self.opacity,
            blend: self.blend,
        })
    }

    /// The picture's aspect while the overlay shows: the view takes its shape.
    pub fn aspect(&self) -> Option<f32> {
        self.picture
            .as_ref()
            .filter(|_| self.shown)
            .map(|p| p.aspect())
    }

    /// Reads this map's remembered overlay, once.
    pub fn restore(&mut self, root: &str) {
        if self.restored {
            return;
        }
        self.restored = true;
        let Some(user) = &self.user else { return };
        if let Some(stored) = read_all(user).remove(root) {
            self.path = stored.path;
            self.opacity = stored.opacity.clamp(0.0, 1.0);
            self.blend = Blend::parse(&stored.blend).unwrap_or_default();
            self.shown = stored.shown;
            if !self.path.is_empty() {
                self.load();
            }
        }
    }

    /// Writes this map's overlay to the user folder.
    fn remember(&self, root: &str) {
        let Some(user) = &self.user else { return };
        let mut all = read_all(user);
        let stored = Stored {
            path: self.path.clone(),
            opacity: self.opacity,
            blend: self.blend.id().to_string(),
            shown: self.shown,
        };
        if all.get(root) == Some(&stored) {
            return;
        }
        all.insert(root.to_string(), stored);
        let file = user.join(FILE);
        if let Some(folder) = file.parent()
            && std::fs::create_dir_all(folder).is_ok()
        {
            let value = serde_json::to_value(&all).unwrap_or_default();
            let _ = std::fs::write(file, crate::document::format(&value));
        }
    }

    /// Reads the picture at `path`.
    pub fn load(&mut self) {
        let path = self.path.trim().to_string();
        if path.is_empty() {
            self.picture = None;
            self.loaded.clear();
            return;
        }
        let file = PathBuf::from(&path);
        let stamp = std::fs::metadata(&file)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos() as u64);
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            path.hash(&mut h);
            stamp.hash(&mut h);
            h.finish()
        };
        if self.loaded == path && self.picture.as_ref().is_some_and(|p| p.key == key) {
            return;
        }
        match Picture::load(&file, key) {
            Ok(picture) => {
                self.picture = Some(Arc::new(picture));
                self.loaded = path;
                self.error = None;
            }
            Err(error) => {
                self.picture = None;
                self.loaded.clear();
                self.error = Some(error);
            }
        }
    }

    /// I: shows or hides the overlay; with no picture yet, opens the panel instead.
    pub fn toggle(&mut self, root: &str) {
        if self.picture.is_none() {
            self.open = true;
            if !self.path.trim().is_empty() {
                self.load();
                self.shown = self.picture.is_some();
            }
        } else {
            self.shown = !self.shown;
        }
        self.remember(root);
    }
}

/// The part of `rect` a view of `aspect` draws in, centred (all of it without one).
pub fn letterbox(rect: Rect, aspect: Option<f32>) -> Rect {
    let Some(aspect) = aspect else {
        return rect;
    };
    let size = if rect.width() / rect.height().max(1.0) > aspect {
        vec2(rect.height() * aspect, rect.height())
    } else {
        vec2(rect.width(), rect.width() / aspect.max(0.01))
    };
    Rect::from_center_size(rect.center(), size.floor())
}

/// The map's id as `canopy shot --map` takes it: its package's folder name.
fn map_id(root: &str) -> &str {
    let name = root
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(root);
    name.strip_suffix(".utcm").unwrap_or(name)
}

/// The lens a camera looks through, vertical degrees at 16:9.
fn lens_degrees(camera: &Camera) -> f32 {
    camera.lens.unwrap_or(crate::map::view::FOV.to_degrees())
}

/// The camera as `canopy shot` arguments: `--camera x,z,zoom,yaw --pitch --fov`.
pub fn preset(camera: &Camera) -> String {
    let fov = lens_degrees(camera).clamp(10.0, 75.0);
    let zoom = camera.distance / Lens::framed(fov).distance;
    let mut yaw = camera.yaw.to_degrees() % 360.0;
    if yaw > 180.0 {
        yaw -= 360.0;
    } else if yaw <= -180.0 {
        yaw += 360.0;
    }
    format!(
        "--camera {:.2},{:.2},{:.4},{:.2} --pitch {:.2} --fov {:.2}",
        camera.focus[0],
        camera.focus[1],
        zoom.clamp(FREE_MIN_ZOOM, MAX_ZOOM),
        yaw,
        camera.pitch.to_degrees().clamp(10.0, 89.0),
        fov,
    )
}

/// The camera `text` (`canopy shot` arguments; others are passed over) describes, as the
/// shot sets it up: the zoom as given (below a player's nearest too), no `--pitch` the
/// game's pitch, no `--fov` the game's lens.
pub fn parse_preset(text: &str) -> Result<Camera, String> {
    let words: Vec<&str> = text
        .split_whitespace()
        .map(|w| w.trim_matches(|c| c == '"' || c == '\''))
        .collect();
    let mut camera = None;
    let mut pitch = None;
    let mut fov = None;
    let mut i = 0;
    while i < words.len() {
        let (flag, inline) = match words[i].split_once('=') {
            Some((f, v)) => (f, Some(v)),
            None => (words[i], None),
        };
        let mut value = || -> Result<&str, String> {
            if let Some(v) = inline {
                return Ok(v);
            }
            i += 1;
            words
                .get(i)
                .copied()
                .ok_or_else(|| format!("{flag} wants a value"))
        };
        match flag {
            "--camera" => {
                let v = value()?;
                let parts: Vec<f32> = v
                    .split(',')
                    .map(|p| p.trim().parse::<f32>())
                    .collect::<Result<_, _>>()
                    .map_err(|_| format!("--camera {v}: expected x,z,zoom[,yaw]"))?;
                camera = Some(match parts[..] {
                    [x, z, zoom] => [x, z, zoom, 0.0],
                    [x, z, zoom, yaw] => [x, z, zoom, yaw],
                    _ => return Err(format!("--camera {v}: expected x,z,zoom[,yaw]")),
                });
            }
            "--pitch" => {
                let v = value()?;
                let p: f32 = v.parse().map_err(|_| format!("--pitch {v}"))?;
                pitch = Some(p.clamp(10.0, 89.0));
            }
            "--fov" => {
                let v = value()?;
                let f: f32 = v.parse().map_err(|_| format!("--fov {v}"))?;
                fov = Some(f.clamp(10.0, 75.0));
            }
            _ => {}
        }
        i += 1;
    }
    let [x, z, zoom, yaw] = camera.ok_or("no --camera x,z,zoom[,yaw] in the preset")?;
    let fov = fov.unwrap_or_else(game_fov_degrees);
    Ok(Camera {
        focus: [x, z],
        distance: zoom.clamp(FREE_MIN_ZOOM, MAX_ZOOM) * Lens::framed(fov).distance,
        yaw: yaw.to_radians(),
        pitch: pitch.unwrap_or(GAME_PITCH_DEGREES).to_radians(),
        lens: Some(fov),
    })
}

/// The overlay's panel, floating at the top right of the view `full` while it is open.
pub fn panel(ctx: &egui::Context, session: &mut crate::map::Session, full: Rect) {
    if !session.blocks.reference.open {
        return;
    }
    let root = session.root.clone();
    let hour = session.scene.as_ref().map(|s| s.hour);
    egui::Area::new(Id::new(("reference-panel", &root)))
        .order(Order::Foreground)
        .pivot(Align2::RIGHT_TOP)
        .fixed_pos(full.right_top() + vec2(-12.0, 60.0))
        .constrain_to(full)
        .show(ctx, |ui| {
            super::strip_frame()
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(340.0);
                    contents(ui, session, &root, hour);
                });
        });
}

fn contents(ui: &mut Ui, session: &mut crate::map::Session, root: &str, hour: Option<f32>) {
    let before = (
        session.blocks.reference.path.clone(),
        session.blocks.reference.opacity,
        session.blocks.reference.blend,
        session.blocks.reference.shown,
    );
    let reference = &mut session.blocks.reference;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Reference picture").size(13.0).color(TEXT));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .small_button("Hide")
                .on_hover_text("Hide this panel (the overlay stays as it is)")
                .clicked()
            {
                reference.open = false;
            }
        });
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let field = ui.add(
            egui::TextEdit::singleline(&mut reference.path)
                .hint_text("Picture file (PNG, JPEG, WebP)")
                .desired_width(250.0),
        );
        if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            reference.load();
            reference.shown = reference.picture.is_some();
        }
        if ui.button("Browse…").clicked()
            && let Some(file) = rfd::FileDialog::new()
                .add_filter("Pictures", &["png", "jpg", "jpeg", "webp"])
                .pick_file()
        {
            reference.path = file.display().to_string();
            reference.load();
            reference.shown = reference.picture.is_some();
        }
    });
    if let Some(error) = &reference.error {
        ui.label(RichText::new(error).size(11.0).color(ERROR));
    }
    if let Some(picture) = &reference.picture {
        ui.label(
            RichText::new(format!(
                "{} × {}; the view takes its shape",
                picture.width, picture.height
            ))
            .size(11.0)
            .color(FAINT),
        );
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let enabled = reference.picture.is_some();
        ui.add_enabled(
            enabled,
            egui::Checkbox::new(&mut reference.shown, "Show over the view"),
        )
        .on_hover_text("Shows or hides the picture   I");
        ui.label(RichText::new("I").monospace().size(11.0).color(FAINT));
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("Opacity").size(12.0).color(MUTED));
        let mut percent = (reference.opacity * 100.0).round();
        if ui
            .add(
                egui::Slider::new(&mut percent, 0.0..=100.0)
                    .step_by(1.0)
                    .suffix("%"),
            )
            .changed()
        {
            reference.opacity = percent / 100.0;
        }
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("Blend").size(12.0).color(MUTED));
        for blend in Blend::ALL {
            if ui
                .selectable_label(reference.blend == blend, blend.name())
                .on_hover_text(match blend {
                    Blend::Normal => "The picture over the view",
                    Blend::Difference => "Black where the view and the picture agree",
                    Blend::Outlines => "The picture's edges alone, to line up shapes",
                })
                .clicked()
            {
                reference.blend = blend;
            }
        }
    });
    let after = (
        reference.path.clone(),
        reference.opacity,
        reference.blend,
        reference.shown,
    );
    if after != before {
        reference.remember(root);
    }
    ui.add_space(6.0);
    ui.separator();
    ui.label(RichText::new("View (canopy shot)").size(12.0).color(MUTED));
    let mut line = format!("--map {} {}", map_id(root), preset(&session.camera));
    if let Some(hour) = hour {
        line.push_str(&format!(" --hour {hour:.2}"));
    }
    let reference = &mut session.blocks.reference;
    let size = match &reference.picture {
        Some(p) if reference.shown => [p.width, p.height],
        _ => reference.pixels,
    };
    if size[0] > 0 && size[1] > 0 {
        line.push_str(&format!(" --size {}x{}", size[0], size[1]));
    }
    ui.add(egui::Label::new(RichText::new(&line).monospace().size(11.0).color(SOFT)).wrap());
    let mut go = false;
    ui.horizontal(|ui| {
        if ui
            .button("Copy view")
            .on_hover_text("Copies the view as canopy shot arguments")
            .clicked()
        {
            ui.ctx().copy_text(line.clone());
        }
        if session.camera.lens.is_some()
            && ui
                .button("Editor lens")
                .on_hover_text(format!(
                    "Back to the editor's own lens ({:.1}°) from the preset's ({:.1}°)",
                    crate::map::view::FOV.to_degrees(),
                    lens_degrees(&session.camera)
                ))
                .clicked()
        {
            // The same ground across the view at the focus.
            let half = |radians: f32| (radians / 2.0).tan();
            let ratio =
                half(lens_degrees(&session.camera).to_radians()) / half(crate::map::view::FOV);
            session.camera.lens = None;
            session.camera.distance *= ratio;
        }
    });
    let reference = &mut session.blocks.reference;
    ui.horizontal(|ui| {
        let field = ui.add(
            egui::TextEdit::singleline(&mut reference.paste)
                .hint_text("Paste a view: --camera x,z,zoom,yaw --pitch --fov")
                .desired_width(270.0),
        );
        go |= field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        go |= ui
            .button("Go")
            .on_hover_text("Moves the camera to the pasted view")
            .clicked();
    });
    if go {
        match parse_preset(&reference.paste) {
            Ok(camera) => {
                session.camera = camera;
                session.blocks.looking = None;
                session.blocks.reference.error = None;
            }
            Err(error) => session.blocks.reference.error = Some(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A preset read back gives the camera it was written from.
    #[test]
    fn a_preset_round_trips() {
        let camera = Camera {
            focus: [116.5, 124.25],
            distance: 61.0,
            yaw: 0.3,
            pitch: 1.2,
            lens: Some(22.0),
        };
        let back = parse_preset(&format!(
            "--map canyon-bench {} --hour 16.5",
            preset(&camera)
        ))
        .unwrap();
        assert!((back.focus[0] - camera.focus[0]).abs() < 0.01);
        assert!((back.focus[1] - camera.focus[1]).abs() < 0.01);
        assert!((back.distance - camera.distance).abs() / camera.distance < 1e-3);
        assert!((back.yaw - camera.yaw).abs() < 1e-3);
        assert!((back.pitch - camera.pitch).abs() < 1e-3);
        assert_eq!(back.lens, Some(22.0));
    }

    /// Without a pitch or lens the shot's are the game's: zoom 1 is the game's distance.
    #[test]
    fn a_bare_camera_is_the_games() {
        let camera = parse_preset("--camera 10,20,1").unwrap();
        assert!((camera.distance - canopy_render::camera::game_distance()).abs() < 1e-3);
        assert!((camera.pitch.to_degrees() - GAME_PITCH_DEGREES).abs() < 1e-3);
        assert!(parse_preset("--pitch 60").is_err());
        // Closer than a player's nearest zoom, kept as given.
        let close = parse_preset("--camera 10,20,0.2").unwrap();
        assert!((close.distance - 0.2 * canopy_render::camera::game_distance()).abs() < 1e-3);
    }

    /// The letterbox keeps the picture's aspect inside the view.
    #[test]
    fn the_view_takes_the_pictures_shape() {
        let reference = Reference {
            shown: true,
            picture: Some(Arc::new(Picture {
                key: 1,
                width: 1600,
                height: 900,
                pixels: Vec::new(),
            })),
            ..Default::default()
        };
        let view = Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(1000.0, 1000.0));
        let boxed = letterbox(view, reference.aspect());
        assert_eq!(boxed.width(), 1000.0);
        assert!((boxed.height() - 562.0).abs() <= 1.0);
    }
}
