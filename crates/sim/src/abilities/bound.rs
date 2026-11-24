//! A unit's ability bindings: its definition's, then those of the items it carries (D207).
//!
//! An item's bindings take indexes from [`ITEM_BINDINGS`] up, eight per inventory slot, so the
//! definition's own indexes never move. Item abilities are at rank 1 and need the carrier to
//! be a caster (a mana pool). The item's use is cast as the binding `item-<slot>`.

use super::library::{BindingDecl, Spells};
use crate::{catalog::Catalog, entity::Entity};

/// The first index of item bindings.
pub const ITEM_BINDINGS: u8 = 128;
/// Bindings per inventory slot.
const PER_SLOT: u8 = 8;

/// One binding of a unit with its rank now.
#[derive(Debug, Clone, Copy)]
pub struct Bound<'a> {
    pub index: u8,
    pub decl: &'a BindingDecl,
    pub rank: u8,
    /// The inventory slot of the item that gives it.
    pub slot: Option<u8>,
}

/// The binding id that casts the use of the item in `slot`.
pub fn item_binding(slot: usize) -> String {
    format!("item-{slot}")
}

/// The inventory slot whose use the binding id `item-<slot>` casts; `None` for a
/// definition's own binding. Binding ids are the commands' wire form (D10), parsed here once.
pub fn item_slot(id: &str) -> Option<usize> {
    id.strip_prefix("item-")?.parse().ok()
}

/// The ability upgrades `e` has: those of the items it carries, then those it keeps.
pub fn upgrades<'a>(catalog: &'a Catalog, e: &'a Entity) -> Vec<&'a str> {
    let Some(q) = e.equipment.as_ref() else {
        return Vec::new();
    };
    q.slots
        .iter()
        .flatten()
        .filter_map(|&d| catalog.get(d).item_effect.as_ref())
        .flat_map(|effect| effect.upgrades())
        .chain(&q.upgrades)
        .map(String::as_str)
        .collect()
}

/// `decl` as `e`'s upgrades make it: its first upgrade `e` has, or itself.
fn upgraded<'a>(decl: &'a BindingDecl, upgrades: &[&str]) -> &'a BindingDecl {
    decl.upgrades
        .iter()
        .find(|(by, _)| upgrades.contains(&by.as_str()))
        .map_or(decl, |(_, d)| d)
}

/// Every binding of `e`, the definition's first (with their learned ranks), then its items'.
pub fn all<'a>(catalog: &'a Catalog, e: &Entity) -> Vec<Bound<'a>> {
    let Some(c) = e.caster.as_ref() else {
        return Vec::new();
    };
    let have = upgrades(catalog, e);
    let mut out: Vec<Bound<'a>> = catalog
        .spells
        .caster(e.definition)
        .map(|p| {
            p.bindings
                .iter()
                .enumerate()
                .map(|(i, decl)| Bound {
                    index: i as u8,
                    decl: upgraded(decl, &have),
                    rank: c.ranks.get(i).copied().unwrap_or(0),
                    slot: None,
                })
                .collect()
        })
        .unwrap_or_default();
    out.extend(items(&catalog.spells, e));
    out
}

/// The bindings the items `e` carries give it.
pub fn items<'a>(spells: &'a Spells, e: &Entity) -> impl Iterator<Item = Bound<'a>> {
    let slots = e
        .caster
        .as_ref()
        .and(e.equipment.as_ref())
        .map_or(&[][..], |q| q.slots.as_slice());
    slots.iter().enumerate().flat_map(move |(slot, item)| {
        item.map_or(&[][..], |d| spells.item(d))
            .iter()
            .take(usize::from(PER_SLOT))
            .enumerate()
            .map(move |(k, decl)| Bound {
                index: ITEM_BINDINGS + slot as u8 * PER_SLOT + k as u8,
                decl,
                rank: 1,
                slot: Some(slot as u8),
            })
    })
}

/// The binding at `index`.
pub fn at<'a>(catalog: &'a Catalog, e: &Entity, index: u8) -> Option<Bound<'a>> {
    if index < ITEM_BINDINGS {
        let decl = upgraded(
            catalog
                .spells
                .caster(e.definition)?
                .bindings
                .get(usize::from(index))?,
            &upgrades(catalog, e),
        );
        let rank = e.caster.as_ref()?.ranks.get(usize::from(index)).copied()?;
        return Some(Bound {
            index,
            decl,
            rank,
            slot: None,
        });
    }
    items(&catalog.spells, e).find(|b| b.index == index)
}

/// The binding called `id`: one of the definition's, or `item-<slot>`, that item's use.
pub fn find<'a>(catalog: &'a Catalog, e: &Entity, id: &str) -> Option<Bound<'a>> {
    if let Some(slot) = item_slot(id) {
        return items(&catalog.spells, e).find(|b| {
            b.slot == Some(slot as u8)
                && !super::library::passive(
                    &catalog.content.abilities.abilities[usize::from(b.decl.ability.0)],
                )
        });
    }
    let (i, _) = catalog.spells.caster(e.definition)?.binding(id)?;
    at(catalog, e, i as u8)
}
