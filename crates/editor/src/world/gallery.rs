//! The map panel's galleries: everything the panels place or paint is a tile with its
//! picture, its name under it and an optional small tag (a camp's strength, a player),
//! the full name on hover; a set or category is a dropdown above its gallery.
//!
//! Pictures come, in order, from the package's generated previews (`previews/`, made by
//! `canopy previews`), the cooked pack (icons, ground textures, detail sheets), or a sign
//! drawn here.

use crate::theme::*;
use egui::{Color32, FontId, Rect, Response, Sense, Stroke, Ui, pos2, vec2};

/// A small label on a tile's picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Tag {
    pub text: String,
    pub color: Color32,
}

impl Tag {
    pub fn new(text: impl Into<String>, color: Color32) -> Self {
        Self {
            text: text.into(),
            color,
        }
    }
}

/// The tiles a row holds in the panel.
const COLUMNS: usize = 3;
/// Space between tiles.
const GAP: f32 = 4.0;

/// The width of a tile when `columns` fill the panel.
pub fn tile_width(ui: &Ui, columns: usize) -> f32 {
    ((ui.available_width() - GAP * (columns as f32 - 1.0)) / columns as f32).floor()
}

/// One tile: `paint` draws the picture in its square; the name goes under it on one line,
/// the tag over the picture's corner, `hover` (or the name) when hovered. A tile that is
/// not `clickable` only shows (a scatter set's pieces).
#[allow(clippy::too_many_arguments)]
pub fn tile(
    ui: &mut Ui,
    width: f32,
    name: &str,
    hover: Option<&str>,
    tag: Option<&Tag>,
    on: bool,
    clickable: bool,
    paint: impl FnOnce(&Ui, Rect),
) -> Response {
    let sense = if clickable {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, width + 16.0), sense);
    response.widget_info(|| {
        if clickable {
            egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, name)
        } else {
            egui::WidgetInfo::labeled(egui::WidgetType::Label, true, name)
        }
    });
    let hovered = clickable && response.hovered();
    let painter = ui.painter();
    if on || hovered {
        painter.rect(
            rect,
            8,
            if on { ACCENT_FILL } else { RAISED },
            Stroke::new(1.0, if on { ACCENT } else { BORDER }),
            egui::StrokeKind::Inside,
        );
    }
    let image = Rect::from_min_size(rect.min + vec2(5.0, 5.0), vec2(width - 10.0, width - 10.0));
    if ui.is_rect_visible(image) {
        paint(ui, image);
        let radius = corner(image);
        ui.painter().rect_stroke(
            image,
            radius,
            Stroke::new(1.0, Color32::from_black_alpha(70)),
            egui::StrokeKind::Inside,
        );
        if let Some(tag) = tag {
            chip(ui, image, tag);
        }
    }
    let mut job = egui::text::LayoutJob::simple(
        name.to_string(),
        FontId::proportional(11.0),
        if on {
            ACCENT_TEXT
        } else if hovered {
            TEXT
        } else {
            SOFT
        },
        rect.width() - 6.0,
    );
    job.wrap.max_rows = 1;
    job.halign = egui::Align::Center;
    let galley = ui.painter().layout_job(job);
    ui.painter()
        .galley(pos2(rect.center().x, image.bottom() + 2.0), galley, TEXT);
    response.on_hover_text(hover.unwrap_or(name))
}

/// The rounding of a picture of `rect`.
pub fn corner(rect: Rect) -> u8 {
    (rect.width() * 0.08).clamp(3.0, 6.0) as u8
}

/// A tag in the picture's top left corner: its text on a dark chip, a stripe of its colour.
fn chip(ui: &Ui, image: Rect, tag: &Tag) {
    let font = FontId::proportional(9.5);
    let galley = ui
        .painter()
        .layout_no_wrap(tag.text.clone(), font, Color32::WHITE);
    let size = vec2(galley.size().x + 10.0, 15.0);
    let at = Rect::from_min_size(image.min + vec2(3.0, 3.0), size);
    let painter = ui.painter();
    painter.rect_filled(at, 4, Color32::from_black_alpha(190));
    painter.rect_filled(
        Rect::from_min_size(at.min, vec2(3.0, size.y)),
        egui::CornerRadius {
            nw: 4,
            sw: 4,
            ne: 0,
            se: 0,
        },
        tag.color,
    );
    painter.galley(
        pos2(at.left() + 6.0, at.center().y - galley.size().y / 2.0),
        galley,
        Color32::WHITE,
    );
}

/// A grid of `items`, three to a row; `show` draws one tile at the width given and says
/// whether it was clicked. Returns the index clicked.
pub fn grid<T>(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    items: &[T],
    mut show: impl FnMut(&mut Ui, &T, f32) -> bool,
) -> Option<usize> {
    let mut chosen = None;
    let width = tile_width(ui, COLUMNS);
    egui::Grid::new(("gallery", salt))
        .spacing(vec2(GAP, GAP))
        .show(ui, |ui| {
            for (i, item) in items.iter().enumerate() {
                if show(ui, item, width) {
                    chosen = Some(i);
                }
                if i % COLUMNS == COLUMNS - 1 {
                    ui.end_row();
                }
            }
        });
    chosen
}

/// A picture filling `rect`, or nothing when there is none.
pub fn image(ui: &Ui, rect: Rect, texture: Option<egui::TextureId>) -> bool {
    match texture {
        Some(texture) => {
            egui::Image::from_texture((texture, rect.size()))
                .corner_radius(corner(rect))
                .paint_at(ui, rect);
            true
        }
        None => false,
    }
}

/// A plain tile's sign when nothing has a picture: `icon` faint on the panel's raised
/// colour.
pub fn sign(ui: &Ui, rect: Rect, icon: crate::icons::Icon) {
    let painter = ui.painter();
    painter.rect_filled(rect, corner(rect), RAISED);
    crate::icons::paint(
        painter,
        crate::icons::square(rect.center(), rect.width() * 0.45),
        icon,
        FAINT,
    );
}

/// A dropdown choosing one of `options` (value, name), labelled `label` for screen
/// readers and the captures; the value chosen when it changed.
pub fn dropdown<T: Clone + PartialEq>(
    ui: &mut Ui,
    label: &str,
    current: &T,
    options: &[(T, String)],
) -> Option<T> {
    let shown = options
        .iter()
        .find(|(v, _)| v == current)
        .map_or_else(String::new, |(_, n)| n.clone());
    let mut chosen = None;
    let width = ui.available_width();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(egui::RichText::new(label).size(11.5).color(MUTED));
        egui::ComboBox::from_id_salt(("gallery-dropdown", label))
            .selected_text(egui::RichText::new(shown.as_str()).size(12.5))
            .width((width - 70.0).max(120.0))
            .height(420.0)
            .show_ui(ui, |ui| {
                for (value, name) in options {
                    if ui.selectable_label(value == current, name).clicked() {
                        chosen = Some(value.clone());
                    }
                }
            })
            .response
            .widget_info(|| {
                let mut info = egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, label);
                info.current_text_value = Some(shown.clone());
                info
            });
    });
    chosen.filter(|c| c != current)
}

/// A dropdown whose button shows the chosen item's picture and name and whose list is a
/// gallery: `paint` draws an item's picture, `items` are (value, name, hover).
/// Returns the value chosen when it changed.
pub fn picture_dropdown<T: Clone + PartialEq>(
    ui: &mut Ui,
    label: &str,
    current: &T,
    items: &[(T, String, Option<String>)],
    mut paint: impl FnMut(&Ui, Rect, &T),
) -> Option<T> {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 52.0), Sense::click());
    let shown = items.iter().find(|(v, ..)| v == current);
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, label);
        info.current_text_value = shown.map(|(_, n, _)| n.clone());
        info
    });
    ui.painter().rect(
        rect,
        7,
        if response.hovered() { RAISED } else { SELECTED },
        Stroke::new(1.0, BORDER),
        egui::StrokeKind::Inside,
    );
    let thumb = Rect::from_min_size(rect.min + vec2(5.0, 5.0), vec2(42.0, 42.0));
    if let Some((value, ..)) = shown {
        paint(ui, thumb, value);
    }
    ui.painter().text(
        pos2(thumb.right() + 10.0, rect.center().y - 7.0),
        egui::Align2::LEFT_CENTER,
        label.to_uppercase(),
        FontId::proportional(9.0),
        TINT,
    );
    ui.painter().text(
        pos2(thumb.right() + 10.0, rect.center().y + 8.0),
        egui::Align2::LEFT_CENTER,
        shown.map_or("", |(_, n, _)| n.as_str()),
        FontId::proportional(13.0),
        TEXT,
    );
    // A caret saying it opens.
    let c = pos2(rect.right() - 16.0, rect.center().y);
    ui.painter().line(
        vec![
            c + vec2(-4.0, -2.0),
            c + vec2(0.0, 2.0),
            c + vec2(4.0, -2.0),
        ],
        Stroke::new(1.5, MUTED),
    );
    let mut chosen = None;
    egui::Popup::from_toggle_button_response(&response)
        .align(egui::RectAlign::BOTTOM_START)
        .gap(4.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(width.max(260.0));
            egui::ScrollArea::vertical()
                .max_height(460.0)
                .show(ui, |ui| {
                    if let Some(i) = grid(ui, ("picture-dropdown", label), items, |ui, item, w| {
                        let (value, name, hover) = item;
                        tile(
                            ui,
                            w,
                            name,
                            hover.as_deref(),
                            None,
                            value == current,
                            true,
                            |ui, r| paint(ui, r, value),
                        )
                        .clicked()
                    }) {
                        chosen = Some(items[i].0.clone());
                        ui.close();
                    }
                });
        });
    chosen.filter(|c| c != current)
}
