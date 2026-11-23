//! What Place can put down, in the toolbar's sections (D142), each in categories of
//! groups. Gameplay: player starts, amber and substance nodes, creep camps by strength,
//! buildings and units by race (and the neutral ones: springs, shops), hero items lying
//! on the ground by tier, breakable crates and rubble. Plants: the foliage scenery.
//! Scenery: the rest of the world's scenery by its category. Cameras: a mission's saved
//! camera. Made from the content whenever it changes, so new definitions and scenery
//! appear by themselves; a new kind of thing is a new category here.

use super::Placing;
use super::gallery::Tag;
use crate::map::tools::Tier;
use canopy_content::Content;
use canopy_content::assets::SceneryCategory;
use canopy_content::game::{Definition, Kind};

/// One thing to place.
#[derive(Debug, Clone)]
pub struct Entry {
    pub placing: Placing,
    pub name: String,
    /// Its picture: a pack entry (a definition's icon).
    pub icon: Option<String>,
    /// Its generated picture (`crate::previews`), before the icon.
    pub preview: Option<String>,
    /// A camp's followers: their icon and how many, drawn with the leader's.
    pub with: Option<(String, u8)>,
    /// The small label on its tile (a camp's strength, a base's player).
    pub tag: Option<Tag>,
    /// What its tile says on hover, when more than its name.
    pub hover: Option<String>,
    /// Whether it belongs to no player (creeps, nodes, neutral buildings).
    pub neutral: bool,
}

impl Entry {
    fn new(placing: Placing, name: impl Into<String>, neutral: bool) -> Self {
        Self {
            placing,
            name: name.into(),
            icon: None,
            preview: None,
            with: None,
            tag: None,
            hover: None,
            neutral,
        }
    }
}

/// A camp's strength as its tag shows it.
pub fn tier_tag(tier: Tier) -> Tag {
    let color = match tier {
        Tier::Easy => egui::Color32::from_rgb(0x4a, 0xde, 0x80),
        Tier::Medium => egui::Color32::from_rgb(0xfb, 0xbf, 0x24),
        Tier::Hard => egui::Color32::from_rgb(0xf8, 0x71, 0x71),
    };
    Tag::new(tier.title(), color)
}

#[derive(Debug, Clone)]
pub struct Group {
    pub name: String,
    pub entries: Vec<Entry>,
}

#[derive(Debug, Clone)]
pub struct Category {
    pub name: String,
    pub groups: Vec<Group>,
    /// The toolbar's subtool that places it.
    pub section: Section,
}

/// Which of the toolbar's subtools places a category (D142).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    Gameplay,
    Plants,
    Scenery,
    Cameras,
}

#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub categories: Vec<Category>,
    /// The content it was made from (its address), to make it again when that changes.
    pub source: usize,
}

/// A mine: a building that is harvested and yields (a fruit site, D167).
pub fn is_mine(d: &Definition) -> bool {
    d.kind == Kind::Building && d.harvesting.is_some() && d.resource_yield.is_some()
}

impl Catalog {
    pub fn new(content: &Content) -> Self {
        let icon = |d: &Definition| Some(format!("{}/image.png", d.icon.as_str()));
        let entry = |d: &Definition, neutral: bool| Entry {
            icon: icon(d),
            ..Entry::new(
                Placing::Definition(d.id.to_string()),
                d.name.clone(),
                neutral,
            )
        };
        fn sorted(mut list: Vec<&Definition>) -> Vec<&Definition> {
            list.sort_by(|a, b| {
                (a.display_order.unwrap_or(i64::MAX), &a.name)
                    .cmp(&(b.display_order.unwrap_or(i64::MAX), &b.name))
            });
            list
        }
        // What some building is placed on (a substance deposit), and the fruit sites (a
        // base places them, D167).
        let deposits: Vec<&str> = content
            .definitions
            .iter()
            .filter_map(|d| d.placement_on.as_ref().map(|p| p.source.as_str()))
            .collect();
        let special = |d: &Definition| {
            is_mine(d) || deposits.contains(&d.id.as_str()) || d.breakable.is_some()
        };
        let in_roster = |d: &Definition| {
            content
                .rules
                .races
                .values()
                .any(|r| r.roster.iter().any(|id| id == &d.id))
        };
        let by_kind = |kind: Kind| {
            let mut groups: Vec<Group> = content
                .rules
                .races
                .values()
                .map(|race| Group {
                    name: race.name.clone(),
                    entries: sorted(
                        race.roster
                            .iter()
                            .filter_map(|id| content.definition(id.as_str()))
                            .filter(|d| d.kind == kind)
                            .collect(),
                    )
                    .into_iter()
                    .map(|d| entry(d, false))
                    .collect(),
                })
                .filter(|g| !g.entries.is_empty())
                .collect();
            let neutral: Vec<Entry> = sorted(
                content
                    .definitions
                    .iter()
                    .filter(|d| d.kind == kind && !in_roster(d) && !special(d))
                    .collect(),
            )
            .into_iter()
            .map(|d| entry(d, true))
            .collect();
            if !neutral.is_empty() {
                groups.push(Group {
                    name: "Neutral".into(),
                    entries: neutral,
                });
            }
            groups
        };
        // The camps the content offers (`tools::compositions`), strongest leaders first
        // within each strength.
        let camps = Group {
            name: "Camps".into(),
            entries: crate::map::tools::compositions(content)
                .into_iter()
                .filter_map(|camp| {
                    let leader = content.definition(&camp.leader)?;
                    let follower = content.definition(&camp.follower)?;
                    let levels = leader.level.unwrap_or(1)
                        + follower.level.unwrap_or(1) * u32::from(camp.followers);
                    let hover = format!(
                        "{} camp: {}, {} × {} · {levels} levels",
                        camp.tier.title(),
                        leader.name,
                        camp.followers,
                        follower.name,
                    );
                    Some(Entry {
                        icon: icon(leader),
                        with: icon(follower).map(|i| (i, camp.followers)),
                        tag: Some(tier_tag(camp.tier)),
                        hover: Some(hover),
                        ..Entry::new(Placing::Camp(camp), leader.name.clone(), true)
                    })
                })
                .collect(),
        };
        let mut nodes: Vec<Entry> = Vec::new();
        nodes.extend(
            content
                .definitions
                .iter()
                .filter(|d| deposits.contains(&d.id.as_str()))
                .map(|d| entry(d, true)),
        );
        // Crates, barrels and rubble: broken for what they hold, or to open a way.
        let breakables = Group {
            name: "Breakables".into(),
            entries: sorted(
                content
                    .definitions
                    .iter()
                    .filter(|d| d.breakable.is_some())
                    .collect(),
            )
            .into_iter()
            .map(|d| entry(d, true))
            .collect(),
        };
        // Hero items lying on the ground, by tier.
        let mut items: Vec<Group> = Vec::new();
        for d in sorted(
            content
                .definitions
                .iter()
                .filter(|d| d.kind == Kind::Item && d.item_effect.is_some())
                .collect(),
        ) {
            let name = d
                .item_tier
                .map_or_else(|| "Other".to_string(), |t| format!("Tier {t}"));
            match items.iter_mut().find(|g| g.name == name) {
                Some(g) => g.entries.push(entry(d, true)),
                None => items.push(Group {
                    name,
                    entries: vec![entry(d, true)],
                }),
            }
        }
        items.sort_by(|a, b| (a.name == "Other", &a.name).cmp(&(b.name == "Other", &b.name)));
        // Bases (D167): each player's main base, and expansions.
        let starts = Group {
            name: "Bases".into(),
            entries: (1..=canopy_content::placement::MAX_PLAYERS)
                .map(|n| Entry {
                    preview: Some(crate::previews::base("main")),
                    tag: Some(Tag::new(format!("P{n}"), egui::Color32::WHITE)),
                    ..Entry::new(Placing::MainBase(n), format!("Main base P{n}"), false)
                })
                .chain(std::iter::once(Entry {
                    preview: Some(crate::previews::base("expansion")),
                    icon: canopy_content::map::bases::fruit_kinds(content)
                        .first()
                        .and_then(|d| icon(d)),
                    ..Entry::new(Placing::Expansion, "Expansion", true)
                }))
                .collect(),
        };
        let mut plants: Vec<Group> = Vec::new();
        let mut scenery: Vec<Group> = Vec::new();
        for item in canopy_content::assets::scenery(&content.manifest)
            .filter(|s| s.editor_hidden != Some(true) && s.deck.is_none())
        {
            let (list, group) = match item.category {
                SceneryCategory::Foliage => (&mut plants, "Plants and trees"),
                SceneryCategory::Landmark => (&mut scenery, "Landmarks"),
                SceneryCategory::Terrain => (&mut scenery, "Ground"),
                SceneryCategory::Water => (&mut scenery, "Water"),
                SceneryCategory::Resource => (&mut scenery, "Resources"),
                SceneryCategory::Units => (&mut scenery, "Creatures"),
                SceneryCategory::Other => (&mut scenery, "Other"),
            };
            let entry = Entry {
                preview: Some(crate::previews::scenery(item.id.as_str())),
                ..Entry::new(
                    Placing::Scenery(item.id.to_string()),
                    item.name.clone(),
                    true,
                )
            };
            match list.iter_mut().find(|g| g.name == group) {
                Some(g) => g.entries.push(entry),
                None => list.push(Group {
                    name: group.into(),
                    entries: vec![entry],
                }),
            }
        }
        for group in plants.iter_mut().chain(&mut scenery) {
            group.entries.sort_by(|a, b| a.name.cmp(&b.name));
        }
        let category = |name: &str, section: Section, groups: Vec<Group>| Category {
            name: name.into(),
            groups,
            section,
        };
        let categories = vec![
            category("Starts", Section::Gameplay, vec![starts]),
            category(
                "Resources",
                Section::Gameplay,
                vec![Group {
                    name: "Resource nodes".into(),
                    entries: nodes,
                }],
            ),
            category("Camps", Section::Gameplay, vec![camps]),
            category("Buildings", Section::Gameplay, by_kind(Kind::Building)),
            category("Units", Section::Gameplay, by_kind(Kind::Unit)),
            category("Items", Section::Gameplay, items),
            category("Breakables", Section::Gameplay, vec![breakables]),
            category("Plants", Section::Plants, plants),
            category("Scenery", Section::Scenery, scenery),
            category(
                "Cameras",
                Section::Cameras,
                vec![Group {
                    name: "Cinematics".into(),
                    entries: vec![Entry::new(Placing::Camera, "Camera", true)],
                }],
            ),
        ];
        Self {
            categories: categories
                .into_iter()
                .filter(|c| c.groups.iter().any(|g| !g.entries.is_empty()))
                .collect(),
            source: 0,
        }
    }

    /// The section whose categories hold `placing`.
    pub fn section_of(&self, placing: &Placing) -> Option<Section> {
        self.categories
            .iter()
            .find(|c| {
                c.groups
                    .iter()
                    .any(|g| g.entries.iter().any(|e| &e.placing == placing))
            })
            .map(|c| c.section)
    }

    /// The first thing `section` places.
    pub fn first(&self, section: Section) -> Option<Placing> {
        self.categories
            .iter()
            .filter(|c| c.section == section)
            .flat_map(|c| &c.groups)
            .flat_map(|g| &g.entries)
            .map(|e| e.placing.clone())
            .next()
    }

    /// The entry that places `placing`.
    pub fn find(&self, placing: &Placing) -> Option<&Entry> {
        self.categories
            .iter()
            .flat_map(|c| &c.groups)
            .flat_map(|g| &g.entries)
            .find(|e| &e.placing == placing)
    }
}
