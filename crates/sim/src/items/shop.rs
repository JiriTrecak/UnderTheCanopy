//! Shops (D198, D207, D208, D214, D220): a shop sells its wares to a player for a unit of
//! theirs with an inventory standing near, goods from the player's stock and the item
//! straight into the carrier's inventory (or, from a home shop, into the player's stash).
//! A ware that is a unit is a hire (a tavern): it appears by the shop for any unit of the
//! player's near it, heroes within the player's hero roster. An item with a recipe is
//! bought whole from the parts its buyer holds. Each ware has a limited stock that grows
//! back one at a time. Shops also buy items back at half price.
//!
//! A purchase is the protocol's `produce` with the shop as the actor and the item as the
//! definition ([`buys`]).

use crate::{
    abilities::Ctx,
    catalog::{Catalog, Def},
    entity::{Entity, EntityId},
    neutrals::footprint_distance2,
    state::{FactKind, State},
};
use canopy_content::{
    Id,
    game::{Cost, Ware},
    items::ItemEffect,
    placement::Owner,
};
use serde::{Deserialize, Serialize};

/// A shop's wares in play.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Shop {
    pub stalls: Vec<Stall>,
}

/// One ware and how many are left.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stall {
    pub ware: Ware,
    pub stock: u32,
    /// The tick the next one grows back, while the stock is short.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restock_at: Option<u32>,
}

impl Shop {
    /// A fully stocked shop selling `wares`.
    pub fn new(wares: &[Ware]) -> Self {
        Self {
            stalls: wares
                .iter()
                .map(|w| Stall {
                    ware: w.clone(),
                    stock: w.stock,
                    restock_at: None,
                })
                .collect(),
        }
    }
}

/// Grows back one of every ware whose wait is over (step 3, with the springs).
pub fn restock(state: &mut State) {
    let tick = state.tick;
    for e in state.entities.iter_mut() {
        let Some(shop) = &mut e.shop else {
            continue;
        };
        for stall in &mut shop.stalls {
            if stall.restock_at.is_some_and(|t| t <= tick) {
                stall.stock = (stall.stock + 1).min(stall.ware.stock);
                stall.restock_at =
                    (stall.stock < stall.ware.stock).then_some(tick + stall.ware.restock_ticks);
            }
        }
    }
}

/// Whether `action` buys from a shop: `produce` addressed to an entity with wares.
pub fn buys(state: &State, action: &crate::action::Action) -> bool {
    match action {
        crate::action::Action::Produce { actor, .. } => state
            .entities
            .get(EntityId(*actor))
            .is_some_and(|e| e.shop.is_some()),
        _ => false,
    }
}

/// Why `hero` cannot take `item` now (a free slot, or a hero for a power-up).
fn take_problem(catalog: &Catalog, hero: &Entity, item: Def) -> Option<&'static str> {
    let on_pickup = matches!(
        catalog.items.get(item).map(|d| &d.effect),
        Some(ItemEffect::Consumable {
            on_pickup: Some(true),
            ..
        })
    );
    if on_pickup {
        return hero
            .progression
            .is_none()
            .then_some("message.only-a-hero-can-use-this");
    }
    let free = hero
        .equipment
        .as_ref()
        .is_some_and(|q| q.slots.contains(&None));
    (!free && !stacks_on(catalog, hero, item)).then_some("message.inventory-is-full")
}

/// Whether another `item` would join one `hero` already holds (D213: stacking charges).
pub fn stacks_on(catalog: &Catalog, hero: &Entity, item: Def) -> bool {
    catalog
        .items
        .get(item)
        .and_then(|d| d.effect.charge_rules())
        .is_some_and(|r| r.stacks)
        && hero
            .equipment
            .as_ref()
            .is_some_and(|q| q.slots.contains(&Some(item)))
}

/// The units of `owner` that could carry what a shop sells, within its range, nearest
/// first (then by id).
pub fn buyers(catalog: &Catalog, state: &State, owner: Owner, shop: &Entity) -> Vec<EntityId> {
    near(catalog, state, owner, shop, |e| {
        catalog.get(e.definition).behaviors.inventory.is_some()
    })
}

/// The units of `owner` near a shop who can hire from it: any unit standing within its
/// range, nearest first (then by id).
fn hirers(catalog: &Catalog, state: &State, owner: Owner, shop: &Entity) -> Vec<EntityId> {
    near(catalog, state, owner, shop, |_| true)
}

/// The units of `owner` in the world within `shop`'s range that `accept` takes, nearest
/// first (then by id).
fn near(
    catalog: &Catalog,
    state: &State,
    owner: Owner,
    shop: &Entity,
    accept: impl Fn(&Entity) -> bool,
) -> Vec<EntityId> {
    let tick = state.tick;
    let mut near: Vec<(u64, EntityId)> = state
        .entities
        .iter()
        .filter(|e| {
            e.owner == owner
                && e.ready_tick <= tick
                && !e.fallen
                && crate::spatial::present(e)
                && accept(e)
        })
        .filter_map(|e| reach2(catalog, shop, e).map(|d2| ((d2 * 1000.0) as u64, e.id)))
        .collect();
    near.sort_unstable();
    near.into_iter().map(|(_, id)| id).collect()
}

/// The squared distance from `shop`'s footprint to `e` when `e` stands within the shop's
/// range (plus its body).
fn reach2(catalog: &Catalog, shop: &Entity, e: &Entity) -> Option<f64> {
    let range = catalog.get(shop.definition).shop.as_ref()?.range;
    let radius = catalog
        .get(e.definition)
        .dimensions
        .as_ref()
        .map_or(0.0, |d| d.radius);
    let reach = range + radius;
    let d2 = footprint_distance2(catalog, shop, e.position);
    (d2 <= reach * reach).then_some(d2)
}

/// Buying an item with a recipe whole (D208), as Dota's shop does: the parts a hero holds
/// go into it, and the rest is bought from the shop, a part with a recipe of its own in
/// turn. `price` and `used` are what that costs and the slots it takes the parts from.
#[derive(Debug, Clone, PartialEq)]
pub struct Whole {
    pub price: Vec<Cost>,
    pub used: Vec<usize>,
}

/// What buying `item` whole costs a hero holding `slots`, `price_of` giving a part's price
/// where it is sold; `None` when it has no recipe or a missing part is not sold.
pub fn whole(
    catalog: &Catalog,
    slots: &[Option<Def>],
    item: Def,
    price_of: &dyn Fn(Def) -> Option<Vec<Cost>>,
) -> Option<Whole> {
    fn gather(
        catalog: &Catalog,
        free: &mut [Option<Def>],
        item: Def,
        top: bool,
        price_of: &dyn Fn(Def) -> Option<Vec<Cost>>,
        out: &mut Whole,
    ) -> bool {
        if !top && let Some(at) = free.iter().position(|s| *s == Some(item)) {
            free[at] = None;
            out.used.push(at);
            return true;
        }
        if let Some((_, parts)) = catalog.items.recipes.iter().find(|(r, _)| *r == item) {
            return parts
                .iter()
                .all(|&p| gather(catalog, free, p, false, price_of, out));
        }
        let Some(price) = price_of(item) else {
            return false;
        };
        for cost in price {
            match out.price.iter_mut().find(|c| c.item == cost.item) {
                Some(c) => c.amount += cost.amount,
                None => out.price.push(cost),
            }
        }
        true
    }
    catalog.items.recipes.iter().find(|(r, _)| *r == item)?;
    let mut free = slots.to_vec();
    let mut out = Whole {
        price: Vec::new(),
        used: Vec::new(),
    };
    gather(catalog, &mut free, item, true, price_of, &mut out).then_some(out)
}

/// A shop's price of `item`, among its wares.
fn price_at(catalog: &Catalog, shop: &Shop, item: Def) -> Option<Vec<Cost>> {
    let id = catalog.id(item);
    shop.stalls
        .iter()
        .find(|st| &st.ware.item == id)
        .map(|st| st.ware.price.clone())
}

/// What `item` costs whole: the price `shop` lists for it, else the first shop of the
/// catalog that lists it (in id order), else the sum of its recipe's parts (D208). None: no
/// shop sells it or any of its parts.
pub fn list_price(catalog: &Catalog, shop: Option<&Shop>, item: Def) -> Option<Vec<Cost>> {
    fn of(catalog: &Catalog, shop: Option<&Shop>, item: Def, depth: u32) -> Option<Vec<Cost>> {
        if let Some(price) = shop.and_then(|s| price_at(catalog, s, item)) {
            return Some(price);
        }
        let id = catalog.id(item);
        let listed = catalog.content.definitions.iter().find_map(|d| {
            d.shop
                .as_ref()?
                .wares
                .iter()
                .find(|w| &w.item == id)
                .map(|w| w.price.clone())
        });
        if listed.is_some() {
            return listed;
        }
        let (_, parts) = catalog.items.recipes.iter().find(|(r, _)| *r == item)?;
        if depth > 8 {
            return None;
        }
        let mut total: Vec<Cost> = Vec::new();
        for &part in parts {
            for cost in of(catalog, shop, part, depth + 1)? {
                match total.iter_mut().find(|c| c.item == cost.item) {
                    Some(c) => c.amount += cost.amount,
                    None => total.push(cost),
                }
            }
        }
        Some(total)
    }
    of(catalog, shop, item, 0)
}

/// What a shop pays for an item: half its price (Warcraft III's and Dota's), rounded down;
/// an item with charges by its share of the charges it comes with.
pub fn sale_value(
    catalog: &Catalog,
    shop: Option<&Shop>,
    item: Def,
    charges: Option<u32>,
) -> Vec<Cost> {
    let initial = catalog
        .items
        .get(item)
        .and_then(|d| d.effect.charge_rules())
        .map(|r| r.initial)
        .filter(|&n| n > 0);
    let mut out = list_price(catalog, shop, item).unwrap_or_default();
    for c in &mut out {
        let mut amount = u64::from(c.amount);
        if let (Some(initial), Some(left)) = (initial, charges) {
            amount = amount * u64::from(left.min(initial)) / u64::from(initial);
        }
        c.amount = (amount / 2) as u32;
    }
    out.retain(|c| c.amount > 0);
    out
}

/// Whether `hero` stands close enough to `shop` to trade with it (its range from the
/// footprint, plus the hero's body).
pub fn in_reach(catalog: &Catalog, shop: &Entity, hero: &Entity) -> bool {
    reach2(catalog, shop, hero).is_some()
}

/// Sells slot `slot`'s item of `hero` to `shop` for half its price, paid to the hero's
/// owner (step 9, a delivery's end).
pub fn sell(
    ctx: &mut Ctx,
    state: &mut State,
    hero: EntityId,
    shop: EntityId,
    slot: usize,
) -> Result<(), &'static str> {
    let catalog = ctx.catalog();
    let (Some(h), Some(s)) = (state.entities.get(hero), state.entities.get(shop)) else {
        return Err("message.shop-is-not-visible");
    };
    let q = h
        .equipment
        .as_ref()
        .ok_or("message.inventory-slot-is-empty")?;
    let item = q
        .slots
        .get(slot)
        .copied()
        .flatten()
        .ok_or("message.inventory-slot-is-empty")?;
    let charges = q
        .runtime
        .get(slot)
        .cloned()
        .flatten()
        .and_then(|r| r.charges);
    let value = sale_value(catalog, s.shop.as_deref(), item, charges);
    if value.is_empty() {
        return Err("message.cannot-sell-this-item");
    }
    let owner = h.owner;
    crate::items::inventory::set_slot(catalog, state, hero, slot, None);
    let wallet = state.wallets.entry(owner).or_default();
    for c in &value {
        crate::economy::stock::add(wallet, &c.item, c.amount);
    }
    for c in &value {
        crate::economy::stock::record(
            state,
            owner,
            FactKind::Produced,
            crate::msg!(
                "message.sold",
                name = canopy_content::text::name(catalog.id(item))
            ),
            Some((&c.item, c.amount)),
        );
    }
    Ok(())
}

/// Buys `item` at `shop` for `owner` (step 1).
pub fn buy(
    ctx: &mut Ctx,
    state: &mut State,
    owner: Owner,
    shop: EntityId,
    item: &Id,
) -> Result<(), String> {
    let catalog = ctx.catalog();
    let s = state
        .entities
        .get(shop)
        .ok_or("message.shop-is-not-visible")?;
    // A shop with a stash is a home shop, bought from wherever its players stand (D214).
    let home = crate::items::stash::slots(catalog, s).is_some();
    if (!home && !ctx.senses.sight(state).seen(owner, s)) || s.hp.is_some_and(|hp| hp == 0) {
        return Err("message.shop-is-not-visible".into());
    }
    let stalls = &s.shop.as_ref().expect("a shop").stalls;
    let Some(slot) = stalls.iter().position(|st| &st.ware.item == item) else {
        return Err("message.not-sold-here".into());
    };
    let stall = &stalls[slot];
    if stall.stock == 0 {
        return Err("message.sold-out".into());
    }
    let def = catalog.find(item.as_str()).ok_or("message.not-sold-here")?;
    let price = stall.ware.price.clone();
    if catalog.kind(def) == canopy_content::game::Kind::Unit {
        return hire(ctx, state, owner, shop, slot, def, price);
    }
    let candidates = buyers(catalog, state, owner, s);
    if candidates.is_empty() {
        // A shop with a stash sends it home to wait (D214).
        if let Some(slots) = crate::items::stash::slots(catalog, s)
            && let Some(carrier) = carrier_of(catalog, state, owner)
        {
            return buy_to_stash(ctx, state, owner, shop, slot, def, slots, carrier);
        }
        return Err("message.a-hero-must-stand-near-the-shop".into());
    }
    if catalog.items.recipes.iter().any(|(r, _)| *r == def) {
        return buy_whole(ctx, state, owner, shop, slot, def, &candidates);
    }
    let mut problem = None;
    let hero = candidates.into_iter().find(|&h| {
        let e = state.entities.get(h).expect("buyer");
        match take_problem(catalog, e, def) {
            None => true,
            Some(p) => {
                problem.get_or_insert(p);
                false
            }
        }
    });
    let Some(hero) = hero else {
        return Err(problem.unwrap_or("message.inventory-is-full").into());
    };
    charge(
        &mut ctx.economy.ctx(state, catalog, ctx.spatial),
        owner,
        &price,
        &crate::msg!(
            "message.bought",
            name = canopy_content::text::name(catalog.id(def))
        ),
    )?;
    sold(state, shop, slot);
    crate::mission::record_sale(state, catalog, catalog.id(def).as_str(), hero, shop, owner);
    let on_pickup = matches!(
        catalog.items.get(def).map(|d| &d.effect),
        Some(ItemEffect::Consumable {
            on_pickup: Some(true),
            ..
        })
    );
    if on_pickup {
        crate::items::effects::power_up(ctx, state, hero, def);
        return Ok(());
    }
    let e = state.entities.get_mut(hero).expect("hero");
    assert!(super::receive(catalog, e, def, None), "free slot");
    Ok(())
}

/// A unit of `owner` that could carry items, fallen heroes too (a stash waits for them).
fn carrier_of(catalog: &Catalog, state: &State, owner: Owner) -> Option<EntityId> {
    state
        .entities
        .iter()
        .find(|e| {
            e.owner == owner
                && (e.unit.is_some() || e.fallen)
                && catalog.get(e.definition).behaviors.inventory.is_some()
                && crate::abilities::actor::illusion(e).is_none()
        })
        .map(|e| e.id)
}

/// Buys `def` into `owner`'s stash (D214): an item with a recipe whole from the parts
/// waiting there, the rest at this shop's prices.
#[allow(clippy::too_many_arguments)]
fn buy_to_stash(
    ctx: &mut Ctx,
    state: &mut State,
    owner: Owner,
    shop: EntityId,
    slot: usize,
    def: Def,
    slots: u32,
    carrier: EntityId,
) -> Result<(), String> {
    let catalog = ctx.catalog();
    let held = crate::items::stash::as_slots(state, owner);
    let stalls = state
        .entities
        .get(shop)
        .and_then(|e| e.shop.as_ref())
        .expect("a shop");
    let (price, used) = if catalog.items.recipes.iter().any(|(r, _)| *r == def) {
        let price_of = |d: Def| price_at(catalog, stalls, d);
        let plan = whole(catalog, &held, def, &price_of).ok_or("message.not-sold-here")?;
        (plan.price, plan.used)
    } else {
        (stalls.stalls[slot].ware.price.clone(), Vec::new())
    };
    let joins = catalog
        .items
        .get(def)
        .and_then(|d| d.effect.charge_rules())
        .is_some_and(|r| r.stacks)
        && held.contains(&Some(def));
    if !joins && held.len() - used.len() >= slots as usize {
        return Err("message.stash-is-full".into());
    }
    charge(
        &mut ctx.economy.ctx(state, catalog, ctx.spatial),
        owner,
        &price,
        &crate::msg!(
            "message.bought",
            name = canopy_content::text::name(catalog.id(def))
        ),
    )?;
    sold(state, shop, slot);
    crate::mission::record_sale(
        state,
        catalog,
        catalog.id(def).as_str(),
        carrier,
        shop,
        owner,
    );
    if let Some(stash) = state.stashes.get_mut(&owner) {
        let mut used = used;
        used.sort_unstable();
        for at in used.into_iter().rev() {
            stash.remove(at);
        }
    }
    crate::items::stash::deposit(catalog, state, owner, def);
    Ok(())
}

/// Buys an item with a recipe whole (D208) for the nearest buyer it fits: its parts out of
/// the hero's slots, the rest paid for, the item in the first part's slot (or a free one).
fn buy_whole(
    ctx: &mut Ctx,
    state: &mut State,
    owner: Owner,
    shop: EntityId,
    slot: usize,
    def: Def,
    candidates: &[EntityId],
) -> Result<(), String> {
    let catalog = ctx.catalog();
    let stalls = state
        .entities
        .get(shop)
        .and_then(|e| e.shop.as_ref())
        .expect("a shop");
    let price_of = |d: Def| price_at(catalog, stalls, d);
    let mut problem = "message.not-sold-here";
    let found = candidates.iter().find_map(|&h| {
        let e = state.entities.get(h)?;
        let slots = &e.equipment.as_ref()?.slots;
        let plan = whole(catalog, slots, def, &price_of)?;
        let at = plan
            .used
            .iter()
            .min()
            .copied()
            .or_else(|| slots.iter().position(Option::is_none));
        match at {
            Some(at) => Some((h, plan, at)),
            None => {
                problem = "message.inventory-is-full";
                None
            }
        }
    });
    let Some((hero, plan, at)) = found else {
        return Err(problem.into());
    };
    charge(
        &mut ctx.economy.ctx(state, catalog, ctx.spatial),
        owner,
        &plan.price,
        &crate::msg!(
            "message.bought",
            name = canopy_content::text::name(catalog.id(def))
        ),
    )?;
    sold(state, shop, slot);
    crate::mission::record_sale(state, catalog, catalog.id(def).as_str(), hero, shop, owner);
    for &used in &plan.used {
        crate::items::inventory::set_slot(catalog, state, hero, used, None);
    }
    crate::items::inventory::set_slot(catalog, state, hero, at, Some(def));
    Ok(())
}

/// Takes `price` from `owner`'s stock and wallet, each good a fact under `fact`.
fn charge(
    ectx: &mut crate::economy::Ctx,
    owner: Owner,
    price: &[Cost],
    fact: &str,
) -> Result<(), &'static str> {
    let reservation =
        crate::economy::stock::reserve(ectx.state, ectx.catalog, ectx.index, owner, price)
            .ok_or("message.insufficient-resources")?;
    crate::economy::stock::pay(ectx.state, &reservation);
    for cost in price {
        crate::economy::stock::record(
            ectx.state,
            owner,
            FactKind::Consumed,
            fact,
            Some((&cost.item, cost.amount)),
        );
    }
    Ok(())
}

/// One fewer of stall `slot`'s ware; it starts growing back.
fn sold(state: &mut State, shop: EntityId, slot: usize) {
    let tick = state.tick;
    let stall = &mut state
        .entities
        .get_mut(shop)
        .and_then(|e| e.shop.as_mut())
        .expect("a shop")
        .stalls[slot];
    stall.stock -= 1;
    // A ware that never restocks (0) stays sold.
    if stall.restock_at.is_none() && stall.ware.restock_ticks > 0 {
        stall.restock_at = Some(tick + stall.ware.restock_ticks);
    }
}

/// Hires unit `def` from stall `slot` of `shop` for `owner` (D198): a hero only while the
/// player's roster has room; it appears at the shop's nearest free spot toward the buyer.
fn hire(
    ctx: &mut Ctx,
    state: &mut State,
    owner: Owner,
    shop: EntityId,
    slot: usize,
    def: Def,
    price: Vec<Cost>,
) -> Result<(), String> {
    let catalog = ctx.catalog();
    let s = state.entities.get(shop).expect("a shop");
    let Some(&buyer) = hirers(catalog, state, owner, s).first() else {
        return Err("message.a-unit-must-stand-near-the-shop".into());
    };
    let roster = crate::heroes::Roster::of(state, catalog, owner);
    if let Some(problem) = crate::economy::supply::hero_admission(catalog, def, &roster) {
        return Err(problem);
    }
    let toward = state.entities.get(buyer).expect("buyer").position;
    let mut ectx = ctx.economy.ctx(state, catalog, ctx.spatial);
    let exit = crate::economy::sites::deployment_avoiding(&mut ectx, shop, toward, def, 8, &[])
        .ok_or("message.no-room-to-deploy")?;
    charge(
        &mut ectx,
        owner,
        &price,
        &crate::msg!(
            "message.hired",
            name = canopy_content::text::name(catalog.id(def))
        ),
    )?;
    let unit = crate::spawn::insert(
        ectx.state,
        catalog,
        crate::spawn::Spawn {
            definition: def,
            owner,
            position: crate::entity::Milli {
                x: exit.x * 1000,
                y: exit.y * 1000,
            },
            surface: None,
            rotation: 0,
            placement: None,
            initial: Default::default(),
            complete: true,
            ready_tick: ectx.state.tick + 1,
        },
    );
    ectx.index.sync(ectx.state, catalog);
    sold(state, shop, slot);
    let name = state
        .entities
        .get(unit)
        .map(crate::mission::script_name)
        .unwrap_or_default();
    crate::mission::record_sale(state, catalog, &name, buyer, shop, owner);
    Ok(())
}

/// A shop's wares as a viewer sees them.
#[derive(Debug, Clone, PartialEq)]
pub struct WareView {
    pub item: Def,
    pub price: Vec<Cost>,
    pub stock: u32,
    pub most: u32,
    /// Ticks until the next one grows back, and the whole wait.
    pub restock: Option<(u32, u32)>,
    /// The shop panel's tab (D207).
    pub tab: Option<String>,
    /// Bought only as a part of an item bought whole (D208).
    pub hidden: bool,
}

/// What anyone who sees a shop knows of its wares.
pub fn view(catalog: &Catalog, tick: u32, e: &Entity) -> Option<Vec<WareView>> {
    let shop = e.shop.as_ref()?;
    Some(
        shop.stalls
            .iter()
            .filter_map(|st| {
                Some(WareView {
                    item: catalog.find(st.ware.item.as_str())?,
                    price: st.ware.price.clone(),
                    stock: st.stock,
                    most: st.ware.stock,
                    restock: st
                        .restock_at
                        .map(|t| (t.saturating_sub(tick), st.ware.restock_ticks)),
                    tab: st.ware.tab.clone(),
                    hidden: st.ware.hidden,
                })
            })
            .collect(),
    )
}
