//! What a successful run changes outside the mission state. Effects are queued during the
//! run and applied in call order only after the whole run succeeded ([`apply`]); those
//! that need the abilities', economy's or spatial model's context then follow ([`settle`]).

use super::{Script, entity_by_placement, entity_by_placement_mut, systems::Systems};
use crate::{
    catalog::{Catalog, Def},
    entity::{EntityId, Milli, Place, Unit},
    orders::{self, Order},
    spawn,
    state::State,
};
use canopy_content::{
    Id,
    placement::{Owner, Placement},
};

/// Entities are named by placement id and resolved when the effect applies, so a unit
/// spawned earlier in the same run can be ordered.
#[derive(Debug, Clone, PartialEq)]
pub enum MissionEffect {
    /// Create a script-activated placement, joining its camp.
    Spawn {
        placement: String,
        camp: Option<String>,
    },
    /// Order a unit to a cell.
    Move {
        placement: String,
        destination: Milli,
        attack_move: bool,
    },
    /// Order a unit to escort another.
    Follow { placement: String, target: String },
    /// Order a forced attack.
    Attack { placement: String, target: String },
    /// Interrupt a unit's work so it can turn; the turn itself is mission state.
    Face { placement: String },
    /// Spell damage from nobody, resolved by the next tick's combat.
    Damage {
        target: EntityId,
        source: Option<EntityId>,
        amount: u32,
    },
    /// Restore a living unit's health and mana.
    Restore { placement: String },
    /// Health restored to a living unit, from what it has then (within 1 and its most).
    Heal { target: EntityId, amount: u32 },
    /// A death by the script's authority, past shields and immunity; settled after the run.
    Kill { target: EntityId },
    /// Set a living unit's health (within 1 and its most) or mana (within its pool).
    Pools {
        target: EntityId,
        hp: Option<u32>,
        mana: Option<u32>,
    },
    /// A unit faces a heading at once, millidegrees clockwise from north
    /// (`Unit.SetFacing`).
    Rotate { placement: String, rotation: i32 },
    /// Experience for a hero, up to its cap (`Unit.AddExperience`).
    Experience { target: EntityId, amount: u32 },
    /// A unit stops what it does (`Unit.IssueStop`).
    Stop { placement: String },
    /// Give a unit to another owner, interrupting its work.
    Transfer { placement: String, owner: Owner },
    /// Turn a unit into another definition, keeping its identity and health fraction.
    Transform {
        placement: String,
        definition: Def,
        owner: Owner,
        camp: Option<String>,
    },
    /// Set a hero item slot; taking an item clamps health and mana.
    Equip {
        entity: EntityId,
        slot: usize,
        item: Option<Id>,
    },
    /// A script's order to a computer player of the mission (zero-based player).
    Ai {
        player: u8,
        order: crate::ai::campaign::Order,
    },
    /// A campaign variable or the campaign player's tech changes (`crate::campaign`).
    Campaign(crate::campaign::Change),
    /// Put a unit at a cell at once, ending what it does (a skipped scene's walk);
    /// `walking`: only while it still has an order.
    Place {
        placement: String,
        destination: Milli,
        walking: bool,
    },
    /// Turn a unit to face a point at once (a skipped scene's turn).
    Turn { placement: String, target: Milli },
    /// A player's stock of a currency changes, from what it holds then.
    Stock {
        owner: Owner,
        item: Id,
        change: StockChange,
    },
    /// A unit, building or item a script created (`Unit.Create`), a unit perhaps joining a
    /// camp.
    Create {
        placement: Box<Placement>,
        camp: Option<String>,
    },
    /// An entity leaves the match without dying (`Unit.Remove`); settled after the run.
    Remove { placement: String },
    /// A fallen hero stands again at a cell (`Unit.Revive`).
    Revive {
        placement: String,
        destination: Milli,
    },
    /// A unit casts one of its abilities (`Unit.IssueCast`): an order, as a player's, that
    /// waits until it is in range.
    Cast {
        target: EntityId,
        binding: String,
        aim: crate::action::CastTarget,
        control: canopy_content::abilities::Control,
    },
    /// A player's command the script gives for its unit (`Unit.IssueBuy` and its kin),
    /// checked by the command's own rules once the run settles.
    Command {
        owner: Owner,
        control: canopy_content::abilities::Control,
        action: crate::action::Action,
    },
    /// A unit's ability is ready again, or all of them (`Unit.ResetCooldown`).
    Cooldown {
        target: EntityId,
        ability: Option<crate::abilities::AbilityId>,
    },
    /// A binding's learned rank (`Unit.SetAbilityRank`).
    Rank {
        target: EntityId,
        binding: usize,
        rank: u8,
    },
    /// A status from an ability's templates on a unit, by the script's authority
    /// (`Unit.AddStatus`); settled after the run.
    Status {
        target: EntityId,
        source: Option<EntityId>,
        ability: crate::abilities::AbilityId,
        status: String,
        rank: u8,
        ticks: Option<u32>,
    },
    /// A unit loses an ability's status, or all of its statuses (`Unit.RemoveStatus`);
    /// settled after the run.
    Unstatus {
        target: EntityId,
        ability: crate::abilities::AbilityId,
        status: Option<String>,
    },
    /// A player gains or loses a research by the script's authority (`Player.AddResearch`,
    /// `Player.RemoveResearch`).
    Research {
        owner: Owner,
        research: Id,
        add: bool,
    },
    /// How much kill bounties and experience pay (`Match.SetRewardRates`, D206).
    RewardRates(crate::state::RewardRates),
    /// A unit's script bonuses, replacing its earlier ones (`Unit.SetBonus`, D206).
    Bonus {
        target: EntityId,
        bonus: super::unit::ScriptBonus,
    },
    /// One of the map's stats shown for a unit (`Unit.SetStat`, D206); `None` clears it.
    Stat {
        target: EntityId,
        stat: String,
        value: Option<(i32, i32)>,
    },
    /// The charges an item in a hero's slot shows (`Unit.SetItemCharges`); `None` clears them.
    ItemCharges {
        hero: EntityId,
        slot: usize,
        charges: Option<u32>,
    },
    /// A shop's stock of one ware (`Unit.SetWareStock`), by stall index.
    WareStock {
        shop: EntityId,
        stall: usize,
        count: u32,
    },
    /// Two players become allies or enemies whatever their teams, or (`allied` none) go
    /// back to the lobby's (`Player.SetAlliance`); the world realigns its teams after the run.
    Alliance { a: u8, b: u8, allied: Option<bool> },
    /// A player shares its vision with another, or stops (`Player.SetSharedVision`).
    ShareVision { giver: u8, receiver: u8, on: bool },
    /// A scenery object shows or hides (`Doodad.SetVisible`); its ground opens or closes
    /// when the run is settled.
    Doodad { id: String, visible: bool },
    /// An area shows to players for a while (`Vision.Reveal`): one revealer each.
    Reveal {
        players: Vec<u8>,
        point: Milli,
        /// Milli-cells.
        radius: u32,
        ticks: u32,
        detect: bool,
        ignore_terrain: bool,
    },
    /// The player's team wins.
    Win(Owner),
    /// The player's team loses.
    Lose(Owner),
}

/// How a script changes a player's stock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StockChange {
    /// Adds (takes, when negative, never below nothing).
    Add(i32),
    /// Sets the amount.
    Set(u32),
}

pub(super) fn apply(
    effect: &MissionEffect,
    state: &mut State,
    catalog: &Catalog,
    script: &Script,
    systems: &dyn Systems,
) {
    match effect {
        MissionEffect::Spawn { placement, camp } => {
            let Some(placement) = script.placement(placement) else {
                return;
            };
            // The definition was checked when the script asked, so creation cannot fail.
            if let Ok(id) = spawn::create(state, catalog, placement) {
                let tick = state.tick;
                if let Some(entity) = state.entities.get_mut(id) {
                    // Created mid-tick: it takes part from the next tick.
                    entity.ready_tick = tick + 1;
                    join_camp(entity, camp.as_deref());
                }
            }
        }
        MissionEffect::Move {
            placement,
            destination,
            attack_move,
        } => {
            if let Some(id) = living_unit(state, placement) {
                let order = Order::Move {
                    destination: Place::new(
                        destination.x / Milli::CELL,
                        destination.y / Milli::CELL,
                    ),
                    attack_move: *attack_move,
                };
                orders::issue(state, id, order, false);
            }
        }
        MissionEffect::Follow { placement, target } => {
            let target = super::entity_by_placement(state, target)
                .filter(|t| super::alive(t))
                .map(|t| t.id);
            if let Some(target) = target
                && let Some(id) = living_unit(state, placement)
            {
                orders::issue(
                    state,
                    id,
                    Order::Follow {
                        target,
                        escort: true,
                    },
                    false,
                );
            }
        }
        MissionEffect::Attack { placement, target } => {
            let target = super::entity_by_placement(state, target)
                .filter(|t| super::alive(t))
                .map(|t| t.id);
            if let Some(target) = target
                && let Some(id) = living_unit(state, placement)
            {
                orders::issue(
                    state,
                    id,
                    Order::Attack {
                        target,
                        force: true,
                    },
                    false,
                );
            }
        }
        MissionEffect::Face { placement } => {
            if let Some(id) = living_unit(state, placement) {
                crate::economy::interrupt(state, id, None);
            }
        }
        MissionEffect::Damage {
            target,
            source,
            amount,
        } => {
            state.combat.scripted.push(crate::combat::ScriptedHit {
                target: *target,
                source: *source,
                amount: *amount,
            });
        }
        MissionEffect::Restore { placement } => {
            let research = entity_by_placement(state, placement)
                .map(|e| crate::stats::research(state, e.owner).to_vec())
                .unwrap_or_default();
            if let Some(entity) = entity_by_placement_mut(state, placement)
                && entity.unit.is_some()
                && super::alive(entity)
                && !systems.fallen(entity)
            {
                let stats = crate::stats::Stats::of(catalog, entity, &research);
                entity.hp = Some(stats.max_hp);
                if let Some(c) = &mut entity.caster {
                    c.mana = stats.max_mana;
                }
            }
        }
        MissionEffect::Heal { target, amount } => {
            let Some(e) = state.entities.get(*target).filter(|e| super::alive(e)) else {
                return;
            };
            let stats = crate::stats::Stats::of(catalog, e, crate::stats::research(state, e.owner));
            if let Some(hp) = &mut state.entities.get_mut(*target).expect("living").hp {
                *hp = hp.saturating_add(*amount).clamp(1, stats.max_hp.max(1));
            }
        }
        MissionEffect::Pools { target, hp, mana } => {
            let Some(e) = state.entities.get(*target).filter(|e| super::alive(e)) else {
                return;
            };
            let stats = crate::stats::Stats::of(catalog, e, crate::stats::research(state, e.owner));
            let e = state.entities.get_mut(*target).expect("living");
            if let (Some(want), Some(now)) = (hp, &mut e.hp) {
                *now = (*want).clamp(1, stats.max_hp.max(1));
            }
            if let (Some(want), Some(c)) = (mana, &mut e.caster) {
                c.mana = (*want).min(stats.max_mana);
            }
        }
        MissionEffect::Experience { target, amount } => {
            let Some(e) = state.entities.get(*target).filter(|e| super::alive(e)) else {
                return;
            };
            let cap = crate::heroes::experience_cap(state, catalog, e);
            crate::heroes::gain(state, catalog, *target, u64::from(*amount), cap);
        }
        MissionEffect::Cast {
            target,
            binding,
            aim,
            control,
        } => {
            let Some(e) = state.entities.get(*target).filter(|e| super::alive(e)) else {
                return;
            };
            let order = crate::orders::Order::CastAbility {
                binding: binding.clone(),
                target: aim.clone(),
                owner: e.owner,
                control: *control,
            };
            crate::orders::issue(state, *target, order, false);
        }
        MissionEffect::Cooldown { target, ability } => {
            let tick = state.tick;
            if let Some(c) = state
                .entities
                .get_mut(*target)
                .and_then(|e| e.caster.as_mut())
            {
                match ability {
                    Some(a) => {
                        c.cooldowns.remove(a);
                    }
                    None => c.cooldowns.retain(|_, ready| *ready <= tick),
                }
            }
        }
        MissionEffect::Rank {
            target,
            binding,
            rank,
        } => {
            if let Some(slot) = state
                .entities
                .get_mut(*target)
                .and_then(|e| e.caster.as_mut())
                .and_then(|c| c.ranks.get_mut(*binding))
            {
                *slot = *rank;
            }
        }
        MissionEffect::RewardRates(rates) => state.reward_rates = *rates,
        MissionEffect::Bonus { target, bonus } => {
            let Some(e) = state.entities.get(*target) else {
                return;
            };
            let research = state.economy.researched(e.owner).to_vec();
            let before = crate::stats::Stats::pools(catalog, e, &research);
            let Some(e) = state.entities.get_mut(*target) else {
                return;
            };
            let scripted = e.scripted.get_or_insert_with(Default::default);
            scripted.bonus = *bonus;
            if scripted.is_empty() {
                e.scripted = None;
            }
            // Health and mana keep their share of the new most, as when a hero levels.
            let after = crate::stats::Stats::pools(catalog, e, &research);
            if let Some(hp) = e.hp.as_mut()
                && *hp > 0
                && after.max_hp != before.max_hp
            {
                let scaled =
                    u64::from(*hp) * u64::from(after.max_hp) / u64::from(before.max_hp.max(1));
                *hp = (scaled as u32).clamp(1, after.max_hp.max(1));
            }
            if let Some(c) = e.caster.as_mut()
                && after.max_mana != before.max_mana
            {
                let scaled = u64::from(c.mana) * u64::from(after.max_mana)
                    / u64::from(before.max_mana.max(1));
                c.mana = (scaled as u32).min(after.max_mana);
            }
        }
        MissionEffect::Stat {
            target,
            stat,
            value,
        } => {
            if let Some(e) = state.entities.get_mut(*target) {
                let scripted = e.scripted.get_or_insert_with(Default::default);
                match value {
                    Some(v) => {
                        scripted.stats.insert(stat.clone(), *v);
                    }
                    None => {
                        scripted.stats.remove(stat);
                    }
                }
                if scripted.is_empty() {
                    e.scripted = None;
                }
            }
        }
        MissionEffect::ItemCharges {
            hero,
            slot,
            charges,
        } => {
            if let Some(q) = state
                .entities
                .get_mut(*hero)
                .and_then(|e| e.equipment.as_mut())
                && *slot < q.slots.len()
                && q.slots[*slot].is_some()
            {
                if q.runtime.len() < q.slots.len() {
                    q.runtime.resize(q.slots.len(), None);
                }
                q.runtime[*slot]
                    .get_or_insert_with(Default::default)
                    .charges = *charges;
            }
        }
        MissionEffect::WareStock { shop, stall, count } => {
            let tick = state.tick;
            if let Some(s) = state
                .entities
                .get_mut(*shop)
                .and_then(|e| e.shop.as_mut())
                .and_then(|s| s.stalls.get_mut(*stall))
            {
                s.stock = *count;
                s.restock_at = (s.stock < s.ware.stock && s.ware.restock_ticks > 0)
                    .then(|| s.restock_at.unwrap_or(tick + s.ware.restock_ticks));
            }
        }
        MissionEffect::Research {
            owner,
            research,
            add,
        } => {
            if *add {
                crate::economy::research::grant(state, catalog, *owner, research);
            } else {
                crate::economy::research::revoke(state, catalog, *owner, research);
            }
        }
        MissionEffect::Alliance { a, b, allied } => {
            let (a, b) = ((*a).min(*b), (*a).max(*b));
            state.alliances.retain(|x| (x.a, x.b) != (a, b));
            if let Some(allied) = allied {
                state.alliances.push(crate::teams::Alliance {
                    a,
                    b,
                    allied: *allied,
                });
                state.alliances.sort_unstable();
            }
        }
        MissionEffect::ShareVision {
            giver,
            receiver,
            on,
        } => {
            let pair = (*giver, *receiver);
            state.shared_vision.retain(|p| *p != pair);
            if *on && giver != receiver {
                state.shared_vision.push(pair);
                state.shared_vision.sort_unstable();
            }
        }
        MissionEffect::Doodad { id, visible } => {
            if *visible {
                state.hidden_doodads.remove(id);
            } else {
                state.hidden_doodads.insert(id.clone());
            }
        }
        MissionEffect::Reveal {
            players,
            point,
            radius,
            ticks,
            detect,
            ignore_terrain,
        } => {
            for &p in players {
                let vision = crate::vision::SpellVision {
                    id: 0,
                    owner: Owner::Player(p),
                    point: *point,
                    surface: None,
                    elevation: 0,
                    radius: *radius,
                    ignore_terrain: *ignore_terrain,
                    detect_invisible: *detect,
                    expires: state.tick + ticks,
                    caster: None,
                };
                crate::vision::add_spell_vision(state, vision);
            }
        }
        MissionEffect::Status { .. }
        | MissionEffect::Unstatus { .. }
        | MissionEffect::Kill { .. }
        | MissionEffect::Remove { .. }
        | MissionEffect::Command { .. } => {}
        MissionEffect::Stop { placement } => {
            if let Some(id) = living_unit(state, placement) {
                crate::economy::interrupt(state, id, None);
                super::released(state, id);
            }
        }
        MissionEffect::Transfer { placement, owner } => {
            if let Some(id) = living_unit(state, placement) {
                crate::economy::interrupt(state, id, None);
                state.entities.get_mut(id).expect("unit").owner = *owner;
            }
        }
        MissionEffect::Transform {
            placement,
            definition,
            owner,
            camp,
        } => {
            let Some(id) = entity_by_placement_mut(state, placement).map(|e| e.id) else {
                return;
            };
            crate::economy::interrupt(state, id, None);
            let entity = state.entities.get_mut(id).expect("entity");
            let before = systems.max_hp(catalog, entity);
            entity.definition = *definition;
            entity.owner = *owner;
            // A fresh unit: orders and transient state end; position is kept.
            entity.unit = Some(Box::<Unit>::default());
            // Item statuses end with the old body; spell statuses carry over (old game).
            if let Some(equipment) = &mut entity.equipment {
                equipment.statuses.clear();
            }
            crate::items::tidy(entity);
            join_camp(entity, camp.as_deref());
            let after = systems.max_hp(catalog, entity);
            let hp = u64::from(entity.hp.unwrap_or(before));
            entity.hp = Some(if before == 0 {
                after.max(1)
            } else {
                // Round half up, as the old game did, in exact integers.
                let scaled =
                    (2 * u64::from(after) * hp + u64::from(before)) / (2 * u64::from(before));
                u32::try_from(scaled).unwrap_or(u32::MAX).max(1)
            });
        }
        MissionEffect::Ai { player, order } => {
            crate::ai::campaign::command(state, *player, order);
        }
        MissionEffect::Place {
            placement,
            destination,
            walking,
        } => {
            let Some(id) = living_unit(state, placement) else {
                return;
            };
            if *walking && !state.entities.get(id).is_some_and(|e| systems.has_order(e)) {
                return;
            }
            if !crate::economy::interrupt(state, id, None) {
                return;
            }
            let entity = state.entities.get_mut(id).expect("unit");
            if let Some(u) = entity.unit.as_mut() {
                crate::orders::discard_navigation(u);
                u.order = None;
            }
            entity.position = *destination;
        }
        MissionEffect::Rotate {
            placement,
            rotation,
        } => {
            if let Some(entity) = entity_by_placement_mut(state, placement)
                && entity.unit.is_some()
                && super::alive(entity)
            {
                entity.rotation = rotation.rem_euclid(360_000);
            }
        }
        MissionEffect::Turn { placement, target } => {
            if let Some(entity) = entity_by_placement_mut(state, placement)
                && entity.unit.is_some()
                && super::alive(entity)
            {
                let rotation = i64::from(entity.rotation);
                entity.rotation =
                    super::systems::heading(entity.position, rotation, *target) as i32;
            }
        }
        MissionEffect::Stock {
            owner,
            item,
            change,
        } => {
            use crate::{economy::stock, state::FactKind};
            let wallet = state.wallets.entry(*owner).or_default();
            let amount = match *change {
                StockChange::Add(amount) => i64::from(amount),
                StockChange::Set(want) => {
                    i64::from(want) - i64::from(stock::quantity(wallet, item.as_str()))
                }
            };
            let change = u32::try_from(amount.unsigned_abs()).unwrap_or(u32::MAX);
            if amount >= 0 {
                stock::add(wallet, item, change);
                stock::record(
                    state,
                    *owner,
                    FactKind::Produced,
                    "Mission",
                    Some((item, change)),
                );
            } else {
                let taken = change.min(stock::quantity(wallet, item.as_str()));
                stock::take(wallet, item.as_str(), taken);
                stock::record(
                    state,
                    *owner,
                    FactKind::Consumed,
                    "Mission",
                    Some((item, taken)),
                );
            }
        }
        MissionEffect::Create { placement, camp } => {
            // The definition was checked when the script asked.
            if let Ok(id) = spawn::create(state, catalog, placement) {
                let tick = state.tick;
                if let Some(entity) = state.entities.get_mut(id) {
                    entity.ready_tick = tick + 1;
                    join_camp(entity, camp.as_deref());
                }
            }
        }
        MissionEffect::Revive {
            placement,
            destination,
        } => {
            let tick = state.tick;
            let Some(e) = entity_by_placement_mut(state, placement) else {
                return;
            };
            if !systems.fallen(e) {
                return;
            }
            let id = e.id;
            e.position = *destination;
            e.surface = None;
            e.unit = Some(Box::<Unit>::default());
            e.fallen = false;
            e.ready_tick = tick + 1;
            crate::abilities::world_ops::restore_pools(catalog, state, id, 1000, 1000);
        }
        MissionEffect::Win(owner) | MissionEffect::Lose(owner) => {
            if let Some(m) = state.mission.as_mut() {
                m.verdicts.push(crate::victory::Verdict {
                    owner: *owner,
                    won: matches!(effect, MissionEffect::Win(_)),
                });
            }
        }
        MissionEffect::Campaign(change) => crate::campaign::apply(state, change),
        MissionEffect::Equip { entity, slot, item } => {
            let item = item.as_ref().and_then(|id| catalog.find(id.as_str()));
            crate::items::inventory::set_slot(catalog, state, *entity, *slot, item);
        }
    }
}

/// Settles what a run's effects left for the world's context: hidden or shown doodads open
/// or close their ground (D204), statuses and kills go through the abilities and the
/// deaths path, and removed entities leave as a defeated player's do (D198).
pub(super) fn settle(
    effects: &[MissionEffect],
    ctx: &mut crate::abilities::Ctx,
    state: &mut State,
) {
    if effects
        .iter()
        .any(|e| matches!(e, MissionEffect::Doodad { .. }))
    {
        ctx.spatial.hide_doodads(&state.hidden_doodads);
    }
    for effect in effects {
        match effect {
            MissionEffect::Status {
                target,
                source,
                ability,
                status,
                rank,
                ticks,
            } => {
                crate::abilities::program::script_status(
                    ctx, state, *source, *target, *ability, *rank, status, *ticks,
                );
            }
            MissionEffect::Unstatus {
                target,
                ability,
                status,
            } => crate::abilities::program::script_unstatus(
                ctx,
                state,
                *target,
                *ability,
                status.as_deref(),
            ),
            MissionEffect::Kill { target } => {
                let Some(e) = state
                    .entities
                    .get_mut(*target)
                    .filter(|e| super::alive(e) && e.hp.is_some())
                else {
                    continue;
                };
                e.hp = Some(0);
                let dead = crate::combat::deaths::Dead {
                    id: *target,
                    lethal: None,
                };
                crate::combat::deaths::process(ctx, state, &[dead]);
            }
            // A refused command does nothing, as a player's would.
            MissionEffect::Command {
                owner,
                control,
                action,
            } => {
                let _ = crate::dispatch::apply(
                    ctx,
                    state,
                    *owner,
                    *control,
                    action,
                    crate::dispatch::Origin::Queue,
                );
            }
            _ => {}
        }
    }
    let removed: Vec<&str> = effects
        .iter()
        .filter_map(|e| match e {
            MissionEffect::Remove { placement } => Some(placement.as_str()),
            _ => None,
        })
        .collect();
    if !removed.is_empty() {
        let mut economy = ctx.economy.ctx(state, ctx.senses.catalog, ctx.spatial);
        for name in removed {
            if let Some(id) = entity_by_placement(economy.state, name).map(|e| e.id) {
                crate::economy::work::remove(&mut economy, id, false);
            }
        }
    }
}

/// The living unit placed as `placement`.
fn living_unit(state: &State, placement: &str) -> Option<crate::entity::EntityId> {
    super::entity_by_placement(state, placement)
        .filter(|e| e.unit.is_some() && super::alive(e))
        .map(|e| e.id)
}

/// Makes a unit a member of a camp.
fn join_camp(entity: &mut crate::entity::Entity, camp: Option<&str>) {
    if let (Some(u), Some(camp)) = (entity.unit.as_mut(), camp) {
        u.camp = Some(crate::camps::Member {
            id: camp.to_string(),
            returning: false,
            alarm: None,
        });
    }
}
