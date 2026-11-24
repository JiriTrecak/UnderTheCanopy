//! The sounds of moments in units' and buildings' lives (D97): what appeared (an id newer
//! than any seen: trained, summoned, a site placed), sites finished, and deaths in sight.
//! The first view of a match only learns what stands.

use super::{cells, presenter::Stage};
use canopy_content::{game::Kind, sounds::Moment};
use canopy_sim::{catalog::Catalog, entity::EntityId, view::View};
use std::collections::BTreeSet;

/// What the moments are told from: the newest unit seen (later ones are new), the
/// buildings standing as sites, the tick deaths were last heard up to.
#[derive(Default)]
pub(super) struct Moments {
    newest_unit: Option<u32>,
    sites: BTreeSet<EntityId>,
    heard_deaths: Option<u32>,
}

impl Moments {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// The moments' sounds of this tick's view.
    pub fn sound(&mut self, stage: &mut Stage<'_>, view: &View, catalog: &Catalog) {
        let content = &stage.shared.content;
        let sounds_of = |id: &str| content.look(id).and_then(|l| l.sounds.as_deref());
        let first = self.newest_unit.is_none();
        let mut newest = self.newest_unit.unwrap_or(0);
        let mut sites = BTreeSet::new();
        for e in view.entities.iter().filter(|e| !e.remembered) {
            let id = e.id();
            let d = catalog.get(e.definition());
            if !matches!(d.kind, Kind::Unit | Kind::Building) {
                continue;
            }
            let fresh = !first && id.0 > self.newest_unit.unwrap_or(0);
            newest = newest.max(id.0);
            let site = e.public.construction.is_some();
            let finished = !site && self.sites.contains(&id);
            if site {
                sites.insert(id);
            }
            let Some(sounds) = sounds_of(d.id.as_str()) else {
                continue;
            };
            let (x, z) = cells(e.public.position);
            let at = [x as f32, z as f32];
            if fresh {
                crate::sounds::of_moment(stage.sounds, sounds, Moment::Spawn, at);
            }
            if finished {
                crate::sounds::of_moment(stage.sounds, sounds, Moment::Complete, at);
            }
        }
        self.newest_unit = Some(newest);
        self.sites = sites;
        let heard = self.heard_deaths.unwrap_or(view.tick);
        for death in view
            .deaths
            .iter()
            .filter(|c| c.tick > heard && c.tick <= view.tick)
        {
            let d = catalog.get(death.sighting.definition);
            if let Some(sounds) = sounds_of(d.id.as_str()) {
                let (x, z) = cells(death.sighting.position);
                crate::sounds::of_moment(stage.sounds, sounds, Moment::Death, [x as f32, z as f32]);
            }
        }
        self.heard_deaths = Some(view.tick);
    }
}
