//! Presentation for an audience (D202): cues each player's game plays once (sounds, music,
//! pings, floating text, a camera move, a selection) and the map's interface settings
//! (`UI`). There is no "local player": every call names who sees it.

use super::{Api, Arg, Args, Reply, keepable, none};
use crate::{
    entity::Milli,
    mission::{
        cinema::{self, Cue, CueKind},
        sandbox::Scalar,
        ui::{Field, MAX_ITEMS, Setting},
    },
};
use canopy_content::{game::Kind as DefKind, placement::Owner};

impl Api<'_> {
    /// Zero-based players an audience names: a Player, a Team, a list of players; empty:
    /// everyone.
    pub(super) fn audience(&self, audience: Arg) -> Result<Vec<u8>, String> {
        let one = |who: Arg| -> Result<Vec<u8>, String> {
            if let Ok(team) = who.team() {
                return Ok(self
                    .team(team)
                    .into_iter()
                    .filter_map(|o| match o {
                        Owner::Player(p) => Some(p),
                        Owner::Nobody => None,
                    })
                    .collect());
            }
            match who.player()? {
                Owner::Player(p) => Ok(vec![p]),
                Owner::Nobody => Err("An audience is players, not nobody".into()),
            }
        };
        let mut players = match audience.opt() {
            None => return Ok(Vec::new()),
            Some(list) if list.list().is_ok() => {
                let mut all = Vec::new();
                for p in list.items()? {
                    all.extend(one(p)?);
                }
                if all.is_empty() {
                    return Err("An audience names at least one player".into());
                }
                all
            }
            Some(who) => one(who)?,
        };
        players.sort_unstable();
        players.dedup();
        Ok(players)
    }

    /// A cue for its audience; a skipped scene sends none.
    fn cue(&mut self, audience: Vec<u8>, kind: CueKind) -> Reply {
        if self.skipping() {
            return none();
        }
        let cinema = &mut self.draft.cinema;
        cinema.cues_sent += 1;
        cinema.cues.push(Cue {
            id: cinema.cues_sent,
            start: self.state.tick,
            audience,
            kind,
        });
        none()
    }

    fn sound(&self, id: &str) -> Result<String, String> {
        if self.catalog.content.sounds.get(id).is_none() {
            return Err(format!("Unknown sound: {id}"));
        }
        Ok(id.to_string())
    }
}

/// A point in cells as milli-cells, rounded.
fn point(x: Arg, y: Arg) -> Result<Milli, String> {
    let cell = f64::from(Milli::CELL);
    Ok(Milli {
        x: (x.number()? * cell).round() as i32,
        y: (y.number()? * cell).round() as i32,
    })
}

/// A cue's colour: white unless named (white, black or `#rrggbb`).
fn colour(options: Arg) -> Result<[u8; 3], String> {
    match options.field("colour").opt() {
        None => Ok([255, 255, 255]),
        Some(c) => {
            cinema::color(c.text()?).ok_or_else(|| "A colour is white, black or #rrggbb".into())
        }
    }
}

pub fn sound_play(api: &mut Api, a: &Args) -> Reply {
    let options = a.get(1);
    let audience = api.audience(options.field("players"))?;
    let at = match (options.field("x").opt(), options.field("y").opt()) {
        (None, None) => None,
        (Some(x), Some(y)) => Some(point(x, y)?),
        _ => return Err("x and y go together".into()),
    };
    let sound = api.sound(a.get(0).text()?)?;
    api.cue(audience, CueKind::Sound { sound, at })
}

pub fn sound_set_music(api: &mut Api, a: &Args) -> Reply {
    let audience = api.audience(a.get(1).field("players"))?;
    let sound = api.sound(a.get(0).text()?)?;
    api.cue(audience, CueKind::Music { sound })
}

pub fn minimap_ping(api: &mut Api, a: &Args) -> Reply {
    let options = a.get(2);
    let audience = api.audience(options.field("players"))?;
    let color = colour(options)?;
    let at = point(a.get(0), a.get(1))?;
    api.cue(audience, CueKind::Ping { at, color })
}

pub fn floating_text_show(api: &mut Api, a: &Args) -> Reply {
    let options = a.get(3);
    let audience = api.audience(options.field("players"))?;
    let color = colour(options)?;
    let at = point(a.get(0), a.get(1))?;
    let text = match a.get(2).raw() {
        Scalar::Integer(n) => n.to_string(),
        Scalar::Number(n) => format!("{}", n.round()),
        _ => a.get(2).text()?.to_string(),
    };
    api.cue(audience, CueKind::Text { at, text, color })
}

pub fn camera_focus(api: &mut Api, a: &Args) -> Reply {
    let audience = cued(api, a)?;
    let cell = f64::from(Milli::CELL);
    let at = Milli {
        x: (a.get(1).number()? * cell) as i32,
        y: (a.get(2).number()? * cell) as i32,
    };
    api.cue(audience, CueKind::Look { at })
}

pub fn selection_set(api: &mut Api, a: &Args) -> Reply {
    let audience = cued(api, a)?;
    let mut units = Vec::new();
    for unit in a.get(1).items()?.take(crate::action::MAX_ACTORS) {
        units.push(api.living(unit.unit()?)?.id.0);
    }
    api.cue(audience, CueKind::Select { units })
}

/// The players a camera move or selection is for: never everyone.
fn cued(api: &Api, a: &Args) -> Result<Vec<u8>, String> {
    let audience = api.audience(a.get(0))?;
    if audience.is_empty() {
        return Err("Takes a Player, a Team or a list of players".into());
    }
    Ok(audience)
}

pub fn ui_show(api: &mut Api, a: &Args) -> Reply {
    set(api, a, Field::Shown, Scalar::Boolean(true))
}

pub fn ui_hide(api: &mut Api, a: &Args) -> Reply {
    set(api, a, Field::Shown, Scalar::Boolean(false))
}

pub fn ui_set_text(api: &mut Api, a: &Args) -> Reply {
    let value = api.words(a.get(2), a.get(3))?;
    set(api, a, Field::Text, value)
}

pub fn ui_set_value(api: &mut Api, a: &Args) -> Reply {
    let value = Scalar::number(a.get(2).number()?);
    set(api, a, Field::Value, value)
}

pub fn ui_set_image(api: &mut Api, a: &Args) -> Reply {
    let value = Scalar::String(api.image(a.get(2).text()?)?);
    set(api, a, Field::Image, value)
}

pub fn ui_set_visible(api: &mut Api, a: &Args) -> Reply {
    set(api, a, Field::Visible, Scalar::Boolean(a.get(2).flag()?))
}

pub fn ui_set_enabled(api: &mut Api, a: &Args) -> Reply {
    set(api, a, Field::Enabled, Scalar::Boolean(a.get(2).flag()?))
}

/// A repeat list's entries: each a table of its children's values (a text, a number, a
/// table of `text`, `image`, `value`, `visible`, `enabled`), or the entry's own `enabled`
/// or `visible`.
pub fn ui_set_list(api: &mut Api, a: &Args) -> Reply {
    let items = a.get(2).list()?;
    if items.len() > MAX_ITEMS {
        return Err(format!("A list shows at most {MAX_ITEMS} entries"));
    }
    let mut entries = Vec::new();
    for item in items {
        let Scalar::Table(fields) = item else {
            return Err("Each entry is a table of its children's values".into());
        };
        let mut entry = Vec::new();
        for (child, value) in fields {
            let value = match value {
                Scalar::String(_) | Scalar::Integer(_) | Scalar::Number(_) => {
                    api.words(Arg::of(value), Arg::of(&Scalar::Nil))?
                }
                Scalar::Table(parts) => {
                    let known = ["text", "image", "value", "visible", "enabled"];
                    if let Some((k, _)) = parts.iter().find(|(k, _)| !known.contains(&k.as_str())) {
                        return Err(format!("Unknown option {k} (known: {})", known.join(", ")));
                    }
                    let mut out = Vec::new();
                    for (k, v) in parts {
                        out.push(match (k.as_str(), v) {
                            ("image", Scalar::Nil) => continue,
                            ("image", Scalar::String(id)) => {
                                (k.clone(), Scalar::String(api.image(id)?))
                            }
                            ("image", _) => return Err("image is an asset or a content id".into()),
                            ("text", raw) => {
                                (k.clone(), api.words(Arg::of(raw), Arg::of(&Scalar::Nil))?)
                            }
                            _ => (k.clone(), v.clone()),
                        });
                    }
                    Scalar::Table(out)
                }
                Scalar::Boolean(_) if matches!(child.as_str(), "enabled" | "visible") => {
                    value.clone()
                }
                _ => {
                    return Err(format!(
                        "{child}: a text, a number or a table (or the entry's own enabled or visible)"
                    ));
                }
            };
            entry.push((child.clone(), value));
        }
        entries.push(Scalar::Table(entry));
    }
    set(api, a, Field::List, Scalar::List(entries))
}

pub fn ui_bind(api: &mut Api, a: &Args) -> Reply {
    let value = api.binding(a.get(2))?;
    set(api, a, Field::Bind, value)
}

/// A setting of a node for an audience (`Enum.Audience.All`: everyone, observers too).
fn set(api: &mut Api, a: &Args, field: Field, value: Scalar) -> Reply {
    let audience = match a.get(0).text() {
        Ok(_) => Vec::new(),
        Err(_) => {
            let players = api.audience(a.get(0))?;
            if players.is_empty() {
                return Err(
                    "An audience is Enum.Audience.All, a Player, a Team or a list of players"
                        .into(),
                );
            }
            players
        }
    };
    let path = a.get(1).text()?.to_string();
    if path.starts_with('/') || path.ends_with('/') || path.contains("//") {
        return Err(format!("Not a node path: {path}"));
    }
    keepable(&value, "A setting")?;
    api.draft.ui.set(Setting {
        path,
        field,
        audience,
        value,
    });
    none()
}

impl Api<'_> {
    /// An image for the interface: an asset, or a content id (its icon).
    fn image(&self, id: &str) -> Result<String, String> {
        let asset = self.definition(id).map_or(id, |d| d.icon.as_str());
        if self.catalog.content.image_path(asset).is_none() {
            return Err(format!("No image: {id}"));
        }
        Ok(asset.to_string())
    }

    /// Text for the interface: a key (with arguments by name) or plain words, a number.
    fn words(&self, text: Arg, args: Arg) -> Result<Scalar, String> {
        let words = match text.raw() {
            Scalar::Integer(n) => return Ok(Scalar::String(n.to_string())),
            Scalar::Number(n) => return Ok(Scalar::String(format!("{n}"))),
            Scalar::String(s) if !s.is_empty() && s.encode_utf16().count() <= 2000 => s,
            _ => return Err("Text is a key, a number or plain words".into()),
        };
        let entries = match args.raw() {
            Scalar::Table(entries) => entries,
            Scalar::Nil => return Ok(Scalar::String(words.clone())),
            Scalar::List(items) if items.is_empty() => return Ok(Scalar::String(words.clone())),
            _ => return Err("Text arguments are a table of named values".into()),
        };
        let mut message = canopy_content::text::Message::new(words);
        for (name, value) in entries {
            message = match value {
                Scalar::Integer(n) => message.with(name, *n as f64),
                Scalar::Number(n) => message.with(name, *n),
                Scalar::String(s) if self.catalog.find(s).is_some() => {
                    message.with(name, canopy_content::text::MessageArg::Name(s.clone()))
                }
                Scalar::String(s) => message.with(name, s.as_str()),
                _ => return Err(format!("Argument {name} is a number or text")),
            };
        }
        Ok(Scalar::String(message.encode()))
    }

    /// What a binding names, checked: `{unit = U, stat = "health"|"mana"}`,
    /// `{player = P, stock = item}`, `{timer = name}`, `{store = key}`, `{clock = true}`.
    fn binding(&self, raw: Arg) -> Result<Scalar, String> {
        let known = ["unit", "stat", "player", "stock", "timer", "store", "clock"];
        let Scalar::Table(entries) = raw.raw() else {
            return Err("A binding is a table: {unit = u, stat = \"health\"}, {player = p, stock = id}, {timer = name}, {store = key} or {clock = true}".into());
        };
        if let Some((k, _)) = entries.iter().find(|(k, _)| !known.contains(&k.as_str())) {
            return Err(format!("Unknown option {k} (known: {})", known.join(", ")));
        }
        let field = |k: &str| raw.raw().field(k);
        let text = |k: &str| matches!(field(k), Scalar::String(s) if !s.is_empty() && s.encode_utf16().count() <= 120);
        let ok = if !field("unit").is_nil() {
            if !matches!(field("unit"), Scalar::Handle(h) if h.kind == crate::mission::sandbox::Kind::Unit)
            {
                return Err("Expected a Unit".into());
            }
            matches!(field("stat"), Scalar::String(s) if s == "health" || s == "mana")
        } else if !field("player").is_nil() {
            if !matches!(field("player"), Scalar::Handle(h) if h.kind == crate::mission::sandbox::Kind::Player)
            {
                return Err("Expected a Player".into());
            }
            text("stock")
                && matches!(field("stock"), Scalar::String(id) if self
                    .definition(id)
                    .is_some_and(|d| d.kind == DefKind::Item && d.currency == Some(true)))
        } else if !field("timer").is_nil() {
            text("timer")
        } else if !field("store").is_nil() {
            text("store")
        } else {
            matches!(field("clock"), Scalar::Boolean(true))
        };
        if !ok {
            return Err("A binding names a unit's health or mana, a player's currency, a timer, a stored value or the clock".into());
        }
        Ok(raw.raw().clone())
    }
}
