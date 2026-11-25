//! The campaign operations that the Steps view, the map's Players panel and the campaign
//! tools all perform: adding a step (its words in the campaign's text library, D96; a
//! mission's own map), making a mission's map, and writing a map's computer players.
//! Each returns the commands of one undo step and is refused with the reason; nothing
//! here draws or reads the store.

use super::{
    MissionLink, StepKind, id_of, insert_step, map_root, mission_numbers, new_mission_section,
    new_step, steps, text, text_file, unique_step_id,
};
use crate::document::Command;
use canopy_content::Content;
use serde_json::{Value, json};

/// A campaign as an operation reads it.
pub struct Campaign<'a> {
    /// Its folder (`campaigns/<id>.utcc`).
    pub root: &'a str,
    /// Its campaign.json.
    pub value: &'a Value,
    /// Its text library, when it has one.
    pub text: Option<&'a Value>,
    /// The ids of the maps in its `missions/`.
    pub maps: &'a [String],
}

/// What a new mission map is made from: the checked content (its biome, its races'
/// halls) and the base package's version it depends on.
pub struct MapSource<'a> {
    pub content: &'a Content,
    pub version: &'a str,
}

/// A step to add.
pub struct NewStep {
    pub kind: StepKind,
    /// Its id; a free one made from the title when absent.
    pub id: Option<String>,
    /// Its title's words; the kind's own ("Mission 3", "New story") when absent.
    pub title: Option<String>,
    /// Where it goes (past the end: last).
    pub at: usize,
    /// A map the mission plays; a new one of its own when absent (not for drafts).
    pub map: Option<String>,
    /// A draft (D110): a mission without a map yet.
    pub draft: bool,
}

/// An added step: its commands, and what it became.
pub struct Added {
    pub label: String,
    pub commands: Vec<Command>,
    pub step: Value,
    pub index: usize,
}

/// The step that adds `new` to `campaign`. `line` is the campaign whose steps hold the
/// early access line already (the game has one); `source` makes a new mission's map.
pub fn add_step(
    campaign: &Campaign,
    new: NewStep,
    line: Option<&str>,
    source: Option<MapSource>,
) -> Result<Added, String> {
    let kind = new.kind;
    if kind == StepKind::EarlyAccess {
        if let Some(other) = line {
            return Err(format!(
                "The early access line stands in {other} already: the game has one (move it instead)"
            ));
        }
        if new.draft {
            return Err("The early access line is never a draft".into());
        }
    }
    let missions = steps(campaign.value)
        .iter()
        .filter(|s| StepKind::of(s) == Some(StepKind::Mission))
        .count();
    let title = new.title.unwrap_or_else(|| match kind {
        StepKind::Mission => format!("Mission {}", missions + 1),
        StepKind::EarlyAccess => "early access".into(),
        kind => format!("New {}", kind.name()),
    });
    let id = match new.id {
        Some(id) if steps(campaign.value).iter().any(|s| text(s, "id") == id) => {
            return Err(format!("A step has the id {id} already"));
        }
        Some(id) => id,
        None => unique_step_id(campaign.value, &title),
    };
    let index = new.at.min(steps(campaign.value).len());
    let label = format!("Add {}", kind.label().to_lowercase());
    let document = super::document(campaign.root);
    if kind == StepKind::EarlyAccess {
        let step = new_step(kind, &id, "", None);
        return Ok(Added {
            label: "Add the early access line".into(),
            commands: vec![insert_step(&document, campaign.value, index, step.clone())],
            step,
            index,
        });
    }
    let mut commands = Vec::new();
    let mut map = new.map;
    if kind == StepKind::Mission && map.is_none() && !new.draft {
        let source = source.ok_or("The package has not passed a check yet; see problems")?;
        let (map_id, map_commands) = new_mission_map(campaign, &id, &title, &source)?;
        commands.extend(map_commands);
        map = Some(map_id);
    }
    let mut step = new_step(kind, &id, &title, map.as_deref());
    if new.draft {
        step["draft"] = json!(true);
        if map.is_none()
            && let Some(fields) = step.as_object_mut()
        {
            fields.remove("map");
        }
    }
    // The step's words go into the text library; the step holds their keys (D96).
    let mut taken = Vec::new();
    let mut entries = Vec::new();
    let key = free_key(campaign, &id, "title", &taken);
    taken.push(key.clone());
    entries.push((key.clone(), title));
    step["title"] = json!(key);
    if let Some(page) = step.pointer_mut("/pages/0/text") {
        let key = free_key(campaign, &id, "page-1", &taken);
        entries.push((key.clone(), page.as_str().unwrap_or_default().to_string()));
        *page = json!(key);
    }
    commands.extend(put_text(campaign, entries));
    commands.push(insert_step(&document, campaign.value, index, step.clone()));
    Ok(Added {
        label,
        commands,
        step,
        index,
    })
}

/// The step that gives the mission at step `index`, titled `title`, a new map of its own
/// in the campaign's `missions/`, named after the step.
pub fn make_mission_map(
    campaign: &Campaign,
    index: usize,
    title: &str,
    source: &MapSource,
) -> Result<(String, Vec<Command>), String> {
    let step = steps(campaign.value)
        .get(index)
        .ok_or_else(|| format!("No step {index}"))?;
    let (map_id, mut commands) = new_mission_map(campaign, text(step, "id"), title, source)?;
    commands.push(Command::Set {
        document: super::document(campaign.root),
        pointer: format!("/steps/{index}/map"),
        value: json!(map_id),
        at: None,
    });
    Ok((format!("Make the map of {title}"), commands))
}

/// The command that writes `players` into the map at `document` (its map.json `map`),
/// making its mission section when it has none: from its campaign's step when it is a
/// campaign's mission (`link`), else a map of its own that plays by skirmish rules (D198).
pub fn set_players(
    document: &str,
    map: &Value,
    link: Option<&MissionLink>,
    players: Value,
) -> Command {
    let (pointer, value) = if map.get("mission").is_some_and(Value::is_object) {
        ("/mission/players", players)
    } else if let Some(link) = link {
        let step = link.step.and_then(|s| steps(&link.value).get(s));
        let title = step.map_or("", |s| link.title(s));
        let order = link
            .step
            .and_then(|s| mission_numbers(&link.value).get(s).copied().flatten())
            .unwrap_or(1);
        let mut section = new_mission_section(id_of(&link.campaign), title, order);
        section["players"] = players;
        ("/mission", section)
    } else {
        (
            "/mission",
            json!({"victory": "skirmish", "regions": [], "players": players}),
        )
    };
    Command::Set {
        document: document.to_string(),
        pointer: pointer.into(),
        value,
        at: None,
    }
}

/// A new flat map for the mission `step_id` titled `title`, under a map id free in the
/// campaign's `missions/`.
fn new_mission_map(
    campaign: &Campaign,
    step_id: &str,
    title: &str,
    source: &MapSource,
) -> Result<(String, Vec<Command>), String> {
    let base = if step_id.is_empty() {
        "mission"
    } else {
        step_id
    };
    let mut map_id = base.to_string();
    let mut n = 2;
    while campaign.maps.contains(&map_id) {
        map_id = format!("{base}-{n}");
        n += 1;
    }
    let commands = crate::map::new_map_at(
        source.content,
        source.version,
        &map_root(campaign.root, &map_id),
        &map_id,
        title,
        512,
        &source.content.rules.default_biome,
    )?;
    Ok((map_id, commands))
}

/// A key for the step's `name` (`campaign.<campaign>.<step>.<name>`) that neither the
/// library nor `taken` holds.
fn free_key(campaign: &Campaign, step: &str, name: &str, taken: &[String]) -> String {
    let base = format!("campaign.{}.{step}.{name}", id_of(campaign.root));
    let held = |key: &str| {
        taken.iter().any(|t| t == key) || campaign.text.is_some_and(|t| t.get(key).is_some())
    };
    let mut key = base.clone();
    let mut n = 2;
    while held(&key) {
        key = format!("{base}-{n}");
        n += 1;
    }
    key
}

/// The commands that write `entries` into the campaign's text library, making it when
/// it has none.
fn put_text(campaign: &Campaign, entries: Vec<(String, String)>) -> Vec<Command> {
    let file = text_file(campaign.root);
    if campaign.text.is_some() {
        entries
            .into_iter()
            .map(|(key, value)| Command::Set {
                document: file.clone(),
                pointer: crate::text::pointer(&key),
                value: json!(value),
                at: None,
            })
            .collect()
    } else {
        let map: serde_json::Map<String, Value> =
            entries.into_iter().map(|(k, v)| (k, json!(v))).collect();
        vec![Command::Create {
            document: file,
            value: Value::Object(map),
        }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_step_keeps_its_title_in_the_text_library() {
        let value = json!({"race": "red", "steps": [{"kind": "chapter", "id": "one", "title": "campaign.test.one.title"}]});
        let text = json!({"campaign.test.one.title": "One"});
        let campaign = Campaign {
            root: "campaigns/test.utcc",
            value: &value,
            text: Some(&text),
            maps: &[],
        };
        let new = NewStep {
            kind: StepKind::Story,
            id: None,
            title: Some("The Ford".into()),
            at: usize::MAX,
            map: None,
            draft: false,
        };
        let added = add_step(&campaign, new, None, None).unwrap();
        let key = added.step["title"].as_str().unwrap().to_string();
        assert_eq!(key, "campaign.test.the-ford.title");
        assert_eq!(added.index, 1);
        assert!(
            added.commands.iter().any(|c| matches!(c,
            Command::Set { document, value, .. }
                if document == "campaigns/test.utcc/text/en/campaign.json" && value == "The Ford"))
        );
        // A mission needs a map made from checked content, unless it is a draft.
        let mission = |draft| NewStep {
            kind: StepKind::Mission,
            id: None,
            title: None,
            at: 0,
            map: None,
            draft,
        };
        assert!(add_step(&campaign, mission(false), None, None).is_err());
        let draft = add_step(&campaign, mission(true), None, None).unwrap();
        assert!(draft.step.get("map").is_none());
    }
}
