//! The map's own interface (D202, docs/scripting.md "Map interface"): the map's layouts
//! built beside the game's screens, the script's settings that hold for this player
//! applied each frame (the toolkit's setters change only what changed), bindings shown as
//! the view computed them, and presses of the map's nodes: a button whose action is
//! `toggle:<path>`, `show:<path>` or `hide:<path>` changes only this screen (no command,
//! nothing in the replay); any other press goes back to the script as a command.

use canopy_content::Content;
use canopy_sim::{
    action::Action,
    mission::{sandbox::Scalar, ui::Field},
    view::MissionView,
};
use canopy_ui::{NodeId, Ui};
use serde_json::Value;

/// The layouts the base game offers every map (`config/ui/layouts`): shown and filled by
/// a script like a map's own.
pub const BUILT_IN: [&str; 5] = ["boss-bar", "banner", "countdown", "scoreboard", "hero-pick"];

#[derive(Default)]
pub struct MapInterface {
    /// The map's own layouts.
    layouts: Vec<String>,
    /// Nodes this player showed or hid with a local action, by path: they hold over the
    /// script's settings.
    local: std::collections::BTreeMap<String, bool>,
}

/// What a press of a node of the map's interface does.
#[derive(Debug, PartialEq)]
pub enum Press {
    /// Changed this screen only.
    Local,
    /// A command for the script (`UIAction`).
    Command(Action),
}

impl MapInterface {
    /// Builds the map's layouts (their `@key` strings in the match's text, the map's own
    /// lines included). A layout the toolkit refuses is left out and logged.
    pub fn build(
        ui: &mut Ui,
        content: &Content,
        layouts: &std::collections::BTreeMap<String, String>,
    ) -> Self {
        let mut documents = Vec::new();
        for (name, text) in layouts {
            match serde_json::from_str::<Value>(text) {
                Ok(mut value) => {
                    localize(&mut value, content);
                    documents.push((name.clone(), value.to_string()));
                }
                Err(e) => tracing::warn!(layout = %name, error = %e, "map layout is not JSON"),
            }
        }
        if let Err(e) = ui.set_extra_documents(documents.clone()) {
            tracing::warn!(error = %e, "map layouts not built");
            return Self::default();
        }
        Self {
            layouts: documents.into_iter().map(|(n, _)| n).collect(),
            local: Default::default(),
        }
    }

    /// Takes the map's layouts away (the match is over).
    pub fn clear(ui: &mut Ui) {
        if let Err(e) = ui.set_extra_documents(Vec::new()) {
            tracing::warn!(error = %e, "map layouts not removed");
        }
        for name in BUILT_IN {
            ui.show(name, false);
        }
    }

    /// Whether a node path belongs to a layout the script drives: the map's own or a
    /// built-in one.
    pub fn owns(&self, path: &str) -> bool {
        let layout = path.split('/').next().unwrap_or(path);
        self.layouts.iter().any(|l| l == layout) || BUILT_IN.contains(&layout)
    }

    /// Applies the settings that hold for this player; the images it shows go to `request`
    /// (the game registers them from the pack).
    pub fn update(
        &self,
        ui: &mut Ui,
        content: &Content,
        mission: Option<&MissionView>,
        request: &mut dyn FnMut(&str),
    ) {
        let Some(m) = mission else {
            return;
        };
        for s in &m.ui {
            if s.field == Field::Shown {
                ui.show(&s.path, matches!(s.value, Scalar::Boolean(true)));
                continue;
            }
            let Some(id) = ui.find(&s.path) else {
                continue;
            };
            match s.field {
                Field::Bind => {
                    if let Some(b) = m.bound.get(&s.path) {
                        ui.set_text(id, &content.text.say(&b.text));
                        if let Some(fill) = b.fill {
                            ui.set_value(id, fill);
                        }
                    }
                }
                Field::List => {
                    let Scalar::List(entries) = &s.value else {
                        continue;
                    };
                    ui.set_count(id, entries.len());
                    for (i, entry) in entries.iter().enumerate() {
                        let (Some(item), Scalar::Table(fields)) = (ui.child(id, i), entry) else {
                            continue;
                        };
                        for (child, value) in fields {
                            // `enabled` and `visible` as booleans are the entry's own.
                            if let Scalar::Boolean(_) = value {
                                let field = match child.as_str() {
                                    "enabled" => Field::Enabled,
                                    "visible" => Field::Visible,
                                    _ => continue,
                                };
                                one(ui, content, item, field, value, request);
                                continue;
                            }
                            if let Some(node) = ui.find_in(item, child) {
                                apply(ui, content, node, value, request);
                            }
                        }
                    }
                }
                Field::Text | Field::Value | Field::Image | Field::Visible | Field::Enabled => {
                    one(ui, content, id, s.field, &s.value, request);
                }
                Field::Shown => {}
            }
        }
        for (path, visible) in &self.local {
            if let Some(id) = ui.find(path) {
                ui.set_visible(id, *visible);
            }
        }
    }

    /// What a press of a node the script drives does: a local action changes this screen
    /// at once; anything else is a command for the script. `None`: not the map's.
    pub fn press(&mut self, ui: &mut Ui, action: &canopy_ui::Action) -> Option<Press> {
        let path = action.path.as_deref()?;
        if !self.owns(path) || !matches!(action.kind, canopy_ui::ActionKind::Click { .. }) {
            return None;
        }
        let name = action.name.as_deref().unwrap_or("press");
        let local = [
            ("toggle:", None),
            ("show:", Some(true)),
            ("hide:", Some(false)),
        ]
        .into_iter()
        .find_map(|(prefix, to)| Some((name.strip_prefix(prefix)?, to)));
        if let Some((target, to)) = local {
            let visible = to.unwrap_or_else(|| !ui.is_shown(target));
            if let Some(id) = ui.find(target) {
                ui.set_visible(id, visible);
            }
            self.local.insert(target.to_string(), visible);
            return Some(Press::Local);
        }
        Some(Press::Command(Action::Interface {
            node: path.to_string(),
            action: name.to_string(),
            index: action.index.map(|i| i as u32),
        }))
    }
}

/// One field of a node.
fn one(
    ui: &mut Ui,
    content: &Content,
    id: NodeId,
    field: Field,
    value: &Scalar,
    request: &mut dyn FnMut(&str),
) {
    match (field, value) {
        (Field::Text, Scalar::String(text)) => ui.set_text(id, &content.text.say(text)),
        (Field::Value, Scalar::Integer(n)) => ui.set_value(id, *n as f32),
        (Field::Value, Scalar::Number(n)) => ui.set_value(id, *n as f32),
        (Field::Image, Scalar::String(asset)) => {
            let key = content.image_path(asset).map(|path| {
                request(path);
                ui.image_key(path)
            });
            ui.set_image(id, key);
        }
        (Field::Visible, Scalar::Boolean(b)) => ui.set_visible(id, *b),
        (Field::Enabled, Scalar::Boolean(b)) => ui.set_enabled(id, *b),
        _ => {}
    }
}

/// A list entry's child: text, or a table of its fields.
fn apply(
    ui: &mut Ui,
    content: &Content,
    id: NodeId,
    value: &Scalar,
    request: &mut dyn FnMut(&str),
) {
    match value {
        Scalar::String(_) => one(ui, content, id, Field::Text, value, request),
        Scalar::Table(_) => {
            for (key, field) in [
                ("text", Field::Text),
                ("value", Field::Value),
                ("image", Field::Image),
                ("visible", Field::Visible),
                ("enabled", Field::Enabled),
            ] {
                let v = value.field(key);
                if !v.is_nil() {
                    one(ui, content, id, field, v, request);
                }
            }
        }
        _ => {}
    }
}

/// Replaces strings written as text keys (`"@line.map.title"`) with the match's text.
fn localize(value: &mut Value, content: &Content) {
    match value {
        Value::String(s) => {
            if let Some(key) = s.strip_prefix('@')
                && let Some(text) = content.text.get(key)
            {
                *s = text.to_string();
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| localize(v, content)),
        Value::Object(map) => map.values_mut().for_each(|v| localize(v, content)),
        _ => {}
    }
}
