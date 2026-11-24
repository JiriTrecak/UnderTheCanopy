//! Definitions compiled once into simulation form, addressed by a small index instead of
//! string ids on hot paths.

use canopy_content::{
    Content, Id,
    game::{Definition, Kind},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Index of a definition in [`Catalog::definitions`] (sorted by id).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Def(pub u16);

/// The loaded content plus lookups the simulation needs.
#[derive(Debug)]
pub struct Catalog {
    pub content: Arc<Content>,
    /// The ability library, compiled (`abilities`).
    pub spells: crate::abilities::Spells,
    /// Item effects by definition (`items`).
    pub items: crate::items::Items,
    /// Each definition's harvest family: the main `source` of a harvest that also gathers
    /// it (fruit kinds of one good are one family, D167), else itself.
    families: Vec<Def>,
    /// Each lookout's own crew unit (`garrison.crew`), by definition.
    crews: Vec<Option<Def>>,
}

impl Catalog {
    pub fn new(content: Arc<Content>) -> Self {
        assert!(
            content.definitions.len() <= usize::from(u16::MAX),
            "too many definitions"
        );
        let find = |id: &str| {
            content
                .definitions
                .binary_search_by(|d| d.id.as_str().cmp(id))
                .ok()
                .map(|index| Def(index as u16))
        };
        let mut families: Vec<Def> = (0..content.definitions.len())
            .map(|i| Def(i as u16))
            .collect();
        for d in &content.definitions {
            let Some(creation) = &d.creation else {
                continue;
            };
            let sources = creation.harvest_sources();
            let Some(main) = sources.first().and_then(|s| find(s.as_str())) else {
                continue;
            };
            for other in sources.iter().skip(1).filter_map(|s| find(s.as_str())) {
                families[usize::from(other.0)] = main;
            }
        }
        let crews = content
            .definitions
            .iter()
            .map(|d| find(d.garrison.as_ref()?.crew.as_ref()?.as_str()))
            .collect();
        Self {
            spells: crate::abilities::Spells::new(&content),
            items: crate::items::Items::new(&content),
            families,
            crews,
            content,
        }
    }

    pub fn find(&self, id: &str) -> Option<Def> {
        self.content
            .definitions
            .binary_search_by(|d| d.id.as_str().cmp(id))
            .ok()
            .map(|index| Def(index as u16))
    }

    pub fn get(&self, def: Def) -> &Definition {
        &self.content.definitions[usize::from(def.0)]
    }

    pub fn id(&self, def: Def) -> &Id {
        &self.get(def).id
    }

    /// The harvest family `def` belongs to: the main source of a good gathered from
    /// several kinds (D167), else `def` itself.
    pub fn family(&self, def: Def) -> Def {
        self.families[usize::from(def.0)]
    }

    /// The crew unit of a lookout building, if it has one.
    pub fn crew(&self, def: Def) -> Option<Def> {
        self.crews[usize::from(def.0)]
    }

    pub fn kind(&self, def: Def) -> Kind {
        self.get(def).kind
    }
}
