//! Neutral map features (Warcraft III's destructibles, fountains and shops), all neutral
//! buildings a map places:
//!
//! - **Breakables** (crates, barrels, rubble closing a path) are attacked only when ordered
//!   to, and drop what they hold when they break. What they hold is fixed when they are
//!   made: the placement's items, else a roll of a loot pool on the state's generator.
//! - **Springs** restore health and mana to every living unit near them, of any owner, on a
//!   fixed pulse.
//! - **Shops** sell their wares to a player for a hero of theirs standing near: goods from
//!   the player's stock, the item straight into the hero's inventory. A ware that is a unit
//!   is a hire (a tavern, D198): it appears by the shop for any unit of the player's near
//!   it, heroes within the player's hero roster. Each ware has a limited stock that grows
//!   back one at a time. A purchase is the protocol's `produce`
//!   with the shop as the actor and the item as the definition (the protocol is frozen,
//!   D10).

use crate::{
    abilities::Ctx,
    catalog::{Catalog, Def},
    entity::{Entity, EntityId},
    spatial::Spatial,
    state::{FactKind, State},
    stats::Stats,
};
use canopy_content::{
    Id,
    game::Ware,
    items::ItemEffect,
    placement::{InitialState, Owner, Placement, Point},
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

/// The parts a new entity of `def` takes from this module: a shop's stock, and what a
/// breakable holds (rolled now when it holds nothing named).
pub fn furnish(state: &mut State, catalog: &Catalog, entity: &mut Entity, initial: &InitialState) {
    let d = catalog.get(entity.definition);
    if let Some(shop) = &d.shop {
        let wares = initial.wares.as_deref().unwrap_or(&shop.wares);
        entity.shop = Some(Box::new(Shop::new(wares)));
    }
    let Some(breakable) = &d.breakable else {
        return;
    };
    if initial.inventory.is_some() {
        return;
    }
    let pool = initial
        .loot_pool
        .as_ref()
        .or(breakable.loot_pool.as_ref())
        .and_then(|id| catalog.content.rules.loot_pools.get(id));
    let items = match pool {
        Some(pool) => crate::camps::roll(state, pool),
        None => breakable.drops.clone().unwrap_or_default(),
    };
    for item in items {
        crate::economy::stock::add(&mut entity.inventory, &item, 1);
    }
}

/// A breakable that broke drops what it holds around where it stood.
pub fn on_death(state: &mut State, catalog: &Catalog, spatial: &Spatial, dead: EntityId) {
    let Some(e) = state.entities.get(dead) else {
        return;
    };
    if catalog.get(e.definition).breakable.is_none() {
        return;
    }
    let held: Vec<(Id, u32)> = e.inventory.iter().map(|(i, &n)| (i.clone(), n)).collect();
    let (x, y) = e.position.cell();
    let origin = (x, y, e.surface.clone());
    state
        .entities
        .get_mut(dead)
        .expect("dead")
        .inventory
        .clear();
    let tick = state.tick;
    for (item, count) in held {
        for _ in 0..count {
            let (px, py) = crate::camps::drop_position(state, spatial, origin.clone(), dead);
            let placement = Placement {
                activation: None,
                id: String::new(),
                map_knowledge: None,
                definition: item.clone(),
                position: Point {
                    x: f64::from(px),
                    y: f64::from(py),
                    surface: origin.2.clone(),
                },
                rotation: 0.0,
                owner: Owner::Nobody,
                initial_state: Some(InitialState {
                    quantity: Some(1),
                    ..Default::default()
                }),
                appearance: None,
                locked: None,
                vital: None,
            };
            if let Ok(id) = crate::spawn::create(state, catalog, &placement) {
                let e = state.entities.get_mut(id).expect("created");
                e.placement = None;
                e.ready_tick = tick + 1;
            }
        }
    }
}

/// Squared distance in cells from `p` to the footprint of `e` (0 inside it).
pub(crate) fn footprint_distance2(catalog: &Catalog, e: &Entity, p: crate::entity::Milli) -> f64 {
    let (hx, hy) = crate::combat::senses::half_extents(catalog, e);
    let dx = (f64::from(p.x - e.position.x) / 1000.0).abs() - hx;
    let dy = (f64::from(p.y - e.position.y) / 1000.0).abs() - hy;
    let (dx, dy) = (dx.max(0.0), dy.max(0.0));
    dx * dx + dy * dy
}

/// Step 3, after regeneration: springs pulse and shops grow their wares back.
pub fn tick(catalog: &Catalog, state: &mut State) {
    let _span = tracing::trace_span!("neutral features").entered();
    let tick = state.tick;
    let mut springs = Vec::new();
    for e in state.entities.iter_mut() {
        if let Some(shop) = &mut e.shop {
            for stall in &mut shop.stalls {
                if stall.restock_at.is_some_and(|t| t <= tick) {
                    stall.stock = (stall.stock + 1).min(stall.ware.stock);
                    stall.restock_at =
                        (stall.stock < stall.ware.stock).then_some(tick + stall.ware.restock_ticks);
                }
            }
        }
        if let Some(r) = &catalog.get(e.definition).restoration
            && e.ready_tick <= tick
            && e.hp.is_none_or(|hp| hp > 0)
            && e.construction.is_none()
            && tick.is_multiple_of(r.interval_ticks)
        {
            springs.push(e.id);
        }
    }
    for spring in springs {
        restore(catalog, state, spring);
    }
}

/// One pulse of a spring.
fn restore(catalog: &Catalog, state: &mut State, spring: EntityId) {
    let s = state.entities.get(spring).expect("spring");
    let r = catalog
        .get(s.definition)
        .restoration
        .as_ref()
        .expect("spring");
    let reach = r.radius * r.radius;
    let tick = state.tick;
    let near: Vec<EntityId> = state
        .entities
        .iter()
        .filter(|e| {
            e.ready_tick <= tick
                && !e.fallen
                && crate::spatial::present(e)
                && e.unit.as_ref().is_some_and(|u| u.garrison.is_none())
                && footprint_distance2(catalog, s, e.position) <= reach
        })
        .map(|e| e.id)
        .collect();
    let gain = |flat: Option<u32>, permille: Option<u32>, max: u32| {
        flat.unwrap_or(0) + (u64::from(max) * u64::from(permille.unwrap_or(0)) / 1000) as u32
    };
    for id in near {
        let e = state.entities.get(id).expect("unit");
        let stats = Stats::of(catalog, e, crate::stats::research(state, e.owner));
        let health = gain(r.health, r.health_permille, stats.max_hp);
        let mana = gain(r.mana, r.mana_permille, stats.max_mana);
        let e = state.entities.get_mut(id).expect("unit");
        if let Some(hp) = &mut e.hp {
            *hp = hp.saturating_add(health).min(stats.max_hp).max(*hp);
        }
        if let Some(c) = &mut e.caster {
            c.mana = c.mana.saturating_add(mana).min(stats.max_mana).max(c.mana);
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
    let Some(range) = catalog.get(shop.definition).shop.as_ref().map(|s| s.range) else {
        return Vec::new();
    };
    let tick = state.tick;
    let mut near: Vec<(u64, EntityId)> = state
        .entities
        .iter()
        .filter(|e| {
            e.owner == owner
                && e.ready_tick <= tick
                && !e.fallen
                && crate::spatial::present(e)
                && catalog.get(e.definition).behaviors.inventory.is_some()
        })
        .filter_map(|e| {
            let radius = catalog
                .get(e.definition)
                .dimensions
                .as_ref()
                .map_or(0.0, |d| d.radius);
            let reach = range + radius;
            let d2 = footprint_distance2(catalog, shop, e.position);
            (d2 <= reach * reach).then_some(((d2 * 1000.0) as u64, e.id))
        })
        .collect();
    near.sort_unstable();
    near.into_iter().map(|(_, id)| id).collect()
}

/// Buying an item with a recipe whole (D208), as Dota's shop does: the parts a hero holds
/// go into it, and the rest is bought from the shop, a part with a recipe of its own in
/// turn. `price` and `used` are what that costs and the slots it takes the parts from.
#[derive(Debug, Clone, PartialEq)]
pub struct Whole {
    pub price: Vec<canopy_content::game::Cost>,
    pub used: Vec<usize>,
}

/// What buying `item` whole costs a hero holding `slots`, `price_of` giving a part's price
/// where it is sold; `None` when it has no recipe or a missing part is not sold.
pub fn whole(
    catalog: &Catalog,
    slots: &[Option<Def>],
    item: Def,
    price_of: &dyn Fn(Def) -> Option<Vec<canopy_content::game::Cost>>,
) -> Option<Whole> {
    fn gather(
        catalog: &Catalog,
        free: &mut [Option<Def>],
        item: Def,
        top: bool,
        price_of: &dyn Fn(Def) -> Option<Vec<canopy_content::game::Cost>>,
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
fn price_at(catalog: &Catalog, shop: &Shop, item: Def) -> Option<Vec<canopy_content::game::Cost>> {
    let id = catalog.id(item);
    shop.stalls
        .iter()
        .find(|st| &st.ware.item == id)
        .map(|st| st.ware.price.clone())
}

/// What `item` costs whole: the price `shop` lists for it, else the first shop of the
/// catalog that lists it (in id order), else the sum of its recipe's parts (D208). None: no
/// shop sells it or any of its parts.
pub fn list_price(
    catalog: &Catalog,
    shop: Option<&Shop>,
    item: Def,
) -> Option<Vec<canopy_content::game::Cost>> {
    fn of(
        catalog: &Catalog,
        shop: Option<&Shop>,
        item: Def,
        depth: u32,
    ) -> Option<Vec<canopy_content::game::Cost>> {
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
        let mut total: Vec<canopy_content::game::Cost> = Vec::new();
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
) -> Vec<canopy_content::game::Cost> {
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
    let Some(range) = catalog.get(shop.definition).shop.as_ref().map(|s| s.range) else {
        return false;
    };
    let radius = catalog
        .get(hero.definition)
        .dimensions
        .as_ref()
        .map_or(0.0, |d| d.radius);
    let reach = range + radius;
    footprint_distance2(catalog, shop, hero.position) <= reach * reach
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
    {
        let ectx = ctx.economy.ctx(state, catalog, ctx.spatial);
        let reservation =
            crate::economy::stock::reserve(ectx.state, catalog, ectx.index, owner, &price)
                .ok_or("message.insufficient-resources")?;
        crate::economy::stock::pay(ectx.state, &reservation);
        for cost in &price {
            crate::economy::stock::record(
                ectx.state,
                owner,
                FactKind::Consumed,
                crate::msg!(
                    "message.bought",
                    name = canopy_content::text::name(catalog.id(def))
                ),
                Some((&cost.item, cost.amount)),
            );
        }
    }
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
    if crate::items::effects::stack_into(catalog, e, def, None) {
        return Ok(());
    }
    let q = crate::items::equipment(e);
    let free = q.slots.iter().position(Option::is_none).expect("free slot");
    q.slots[free] = Some(def);
    if q.runtime.len() != q.slots.len() {
        q.runtime.resize(q.slots.len(), None);
    }
    q.runtime[free] = None;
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
    {
        let ectx = ctx.economy.ctx(state, catalog, ctx.spatial);
        let reservation =
            crate::economy::stock::reserve(ectx.state, catalog, ectx.index, owner, &price)
                .ok_or("message.insufficient-resources")?;
        crate::economy::stock::pay(ectx.state, &reservation);
        for cost in &price {
            crate::economy::stock::record(
                ectx.state,
                owner,
                FactKind::Consumed,
                crate::msg!(
                    "message.bought",
                    name = canopy_content::text::name(catalog.id(def))
                ),
                Some((&cost.item, cost.amount)),
            );
        }
    }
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
    {
        let ectx = ctx.economy.ctx(state, catalog, ctx.spatial);
        let reservation =
            crate::economy::stock::reserve(ectx.state, catalog, ectx.index, owner, &plan.price)
                .ok_or("message.insufficient-resources")?;
        crate::economy::stock::pay(ectx.state, &reservation);
        for cost in &plan.price {
            crate::economy::stock::record(
                ectx.state,
                owner,
                FactKind::Consumed,
                crate::msg!(
                    "message.bought",
                    name = canopy_content::text::name(catalog.id(def))
                ),
                Some((&cost.item, cost.amount)),
            );
        }
    }
    sold(state, shop, slot);
    crate::mission::record_sale(state, catalog, catalog.id(def).as_str(), hero, shop, owner);
    for &used in &plan.used {
        crate::items::inventory::set_slot(catalog, state, hero, used, None);
    }
    crate::items::inventory::set_slot(catalog, state, hero, at, Some(def));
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

/// The units of `owner` near a shop who can hire from it: any unit standing within its
/// range, nearest first (then by id).
fn hirers(catalog: &Catalog, state: &State, owner: Owner, shop: &Entity) -> Vec<EntityId> {
    let Some(range) = catalog.get(shop.definition).shop.as_ref().map(|s| s.range) else {
        return Vec::new();
    };
    let tick = state.tick;
    let mut near: Vec<(u64, EntityId)> = state
        .entities
        .iter()
        .filter(|e| {
            e.owner == owner
                && e.ready_tick <= tick
                && !e.fallen
                && e.unit.is_some()
                && crate::spatial::present(e)
        })
        .filter_map(|e| {
            let radius = catalog
                .get(e.definition)
                .dimensions
                .as_ref()
                .map_or(0.0, |d| d.radius);
            let reach = range + radius;
            let d2 = footprint_distance2(catalog, shop, e.position);
            (d2 <= reach * reach).then_some(((d2 * 1000.0) as u64, e.id))
        })
        .collect();
    near.sort_unstable();
    near.into_iter().map(|(_, id)| id).collect()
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
    price: Vec<canopy_content::game::Cost>,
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
    let reservation =
        crate::economy::stock::reserve(ectx.state, catalog, ectx.index, owner, &price)
            .ok_or("message.insufficient-resources")?;
    crate::economy::stock::pay(ectx.state, &reservation);
    for cost in &price {
        crate::economy::stock::record(
            ectx.state,
            owner,
            FactKind::Consumed,
            crate::msg!(
                "message.hired",
                name = canopy_content::text::name(catalog.id(def))
            ),
            Some((&cost.item, cost.amount)),
        );
    }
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
    pub price: Vec<canopy_content::game::Cost>,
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
