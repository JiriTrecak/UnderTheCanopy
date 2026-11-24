//! Triggers (old `reactions.ts`, `invoke`, `invokeLifecycle`): hit and damage reactions run
//! at the next reaction pass and cannot proc one another; lifecycle reactions (interval,
//! death, kill, weapon release) go through a saved FIFO, at most 128 per tick and 512
//! waiting.

use super::{
    Ctx, Extra, Mark,
    actor::{self, Actor, Side},
    cast,
    events::{EventKind, EventPoint},
    library::{self, AbilityId},
    program::{self, Aim, Ops, Run},
    state::{
        CombatEvent, LifecycleEvent, MAX_COMBAT_EVENTS, MAX_REACTIONS, MAX_TRIGGER_RECORDS,
        REACTIONS_PER_TICK, Reaction, Source, Timer, TriggerCooldown, TriggerKey, WeaponKind,
        entry as list_entry, lookup,
    },
    statuses,
};
use crate::{entity::EntityId, state::State};
use canopy_content::{
    abilities::{Activation, Trigger, TriggerEvent, TriggerWeapon},
    placement::Owner,
};

/// Records damage for hit and damage triggers (old `spellEvent`).
pub fn combat_event(
    ctx: &Ctx,
    state: &mut State,
    source: EntityId,
    target: EntityId,
    damage: u32,
    weapon: bool,
    melee: bool,
) {
    if damage > 0 && ctx.suppress == 0 {
        crate::mission::record_damage(
            state,
            ctx.senses.catalog,
            Some(source),
            target,
            damage,
            weapon,
        );
    }
    if damage > 0 && !weapon {
        spell_lifesteal(ctx, state, source, damage);
    }
    // Remembered for `damageTaken` scales (D215).
    state.abilities.remember(state.tick, target, damage);
    if damage > 0 && ctx.suppress == 0 && state.abilities.combat_events.len() < MAX_COMBAT_EVENTS {
        state.abilities.combat_events.push(CombatEvent {
            source,
            target,
            damage,
            weapon,
            melee,
        });
    }
}

/// Damage dealt other than by attacks heals its living source by its spell lifesteal (D209).
fn spell_lifesteal(ctx: &Ctx, state: &mut State, source: EntityId, damage: u32) {
    let Some(e) = state.entities.get(source) else {
        return;
    };
    if e.fallen || e.hp.is_none_or(|hp| hp == 0) {
        return;
    }
    let stats = crate::stats::Stats::of(ctx.catalog(), e, crate::stats::research(state, e.owner));
    let heal = u64::from(damage) * u64::from(stats.spell_lifesteal_permille) / 1000;
    if heal == 0 {
        return;
    }
    let e = state.entities.get_mut(source).expect("source");
    crate::pools::heal(e, heal, stats.max_hp);
}

/// What a damaging weapon blow sets off (old `onHit`): the target's melee reflection,
/// returned as a hit, and the striker's lifesteal.
pub fn weapon_hit(
    ctx: &mut Ctx,
    state: &mut State,
    source: EntityId,
    target: EntityId,
    damage: u32,
) -> Vec<crate::combat::resolve::Hit> {
    let mut hits = Vec::new();
    let catalog = ctx.catalog();
    let (Some(s), Some(t)) = (state.entities.get(source), state.entities.get(target)) else {
        return hits;
    };
    if damage == 0 || ctx.senses.allied(s.owner, t.owner) {
        return hits;
    }
    let stats = crate::stats::Stats::of(catalog, s, crate::stats::research(state, s.owner));
    let profile = super::forms::weapon_def(catalog, s);
    let melee = catalog
        .get(profile)
        .behaviors
        .combat
        .as_ref()
        .is_some_and(|c| c.projectile.is_none() && c.shell.is_none());
    if melee {
        let reflection =
            crate::stats::Stats::of(catalog, t, crate::stats::research(state, t.owner))
                .melee_reflection_permille;
        let reflected = u64::from(damage) * u64::from(reflection) / 1000;
        if reflected > 0 {
            hits.push(crate::combat::resolve::Hit {
                source: target,
                owner: t.owner,
                target: source,
                damage_milli: reflected * 1000,
                damage_type: ctx.senses.combat.spell,
                weapon: false,
                ..crate::combat::resolve::Hit::default()
            });
        }
    }
    let healed =
        u64::from(t.hp.unwrap_or(0).min(damage)) * u64::from(stats.lifesteal_permille) / 1000;
    let s = state.entities.get_mut(source).expect("source");
    crate::pools::heal(s, healed, stats.max_hp);
    hits
}

/// A holder's source of triggers: a learned passive or a status.
#[derive(Debug, Clone)]
struct Entry {
    ability: AbilityId,
    rank: u8,
    status: Option<String>,
    started: Option<u32>,
    grant: Option<u32>,
    source: Option<Source>,
}

/// Learned passives and current statuses, by ability id then status (old `entries`).
fn entries(ctx: &Ctx, state: &State, holder: EntityId) -> Vec<Entry> {
    let Some(e) = state.entities.get(holder) else {
        return Vec::new();
    };
    let catalog = ctx.catalog();
    let mut out: Vec<Entry> = Vec::new();
    {
        for b in super::bound::all(catalog, e) {
            let rank = b.rank;
            if ctx.ability(b.decl.ability).activation != Activation::Passive || rank == 0 {
                continue;
            }
            match out
                .iter_mut()
                .find(|x| x.ability == b.decl.ability && x.status.is_none())
            {
                Some(x) => x.rank = x.rank.max(rank),
                None => out.push(Entry {
                    ability: b.decl.ability,
                    rank,
                    status: None,
                    started: None,
                    grant: None,
                    source: None,
                }),
            }
        }
    }
    for s in &e.statuses {
        if s.expires <= state.tick {
            continue;
        }
        out.push(Entry {
            ability: s.key.ability,
            rank: s.rank,
            status: Some(catalog.spells.status(s.key).name.clone()),
            started: Some(s.started),
            grant: Some(s.cast),
            source: s.source_context.as_deref().cloned(),
        });
    }
    out.sort_by(|a, b| {
        ctx.ability(a.ability)
            .id
            .cmp(&ctx.ability(b.ability).id)
            .then(
                a.status
                    .as_deref()
                    .unwrap_or("")
                    .cmp(b.status.as_deref().unwrap_or("")),
            )
    });
    out
}

/// Whether any ability [`entries`] would list for `holder` has a trigger for `event`.
fn answers(ctx: &Ctx, state: &State, holder: EntityId, event: TriggerEvent) -> bool {
    let Some(e) = state.entities.get(holder) else {
        return false;
    };
    let catalog = ctx.catalog();
    let has = |ability| {
        ctx.ability(ability)
            .triggers
            .iter()
            .flatten()
            .any(|t| t.event == event)
    };
    if super::bound::all(catalog, e).iter().any(|b| {
        b.rank != 0
            && ctx.ability(b.decl.ability).activation == Activation::Passive
            && has(b.decl.ability)
    }) {
        return true;
    }
    e.statuses
        .iter()
        .any(|s| s.expires > state.tick && has(s.key.ability))
}

fn triggers<'a>(ctx: &Ctx<'a>, entry: &Entry, event: TriggerEvent) -> Vec<(u8, &'a Trigger)> {
    ctx.ability(entry.ability)
        .triggers
        .iter()
        .flatten()
        .enumerate()
        .filter(|(_, t)| t.event == event && t.while_status.as_deref() == entry.status.as_deref())
        .map(|(i, t)| (i as u8, t))
        .collect()
}

/// Cooldown, every-N counter, chance and mana, in that order (old `qualifies`).
fn qualifies(
    ctx: &Ctx,
    state: &mut State,
    holder: EntityId,
    entry: &Entry,
    index: u8,
    trigger: &Trigger,
) -> bool {
    let tick = state.tick;
    let key: TriggerKey = (entry.ability, index);
    let spell = ctx.ability(entry.ability);
    let Some(e) = state.entities.get(holder) else {
        return false;
    };
    let links = e.links.as_deref();
    let cooldowns = links.map_or(&[][..], |l| &l.trigger_cooldowns[..]);
    if lookup(cooldowns, key).is_some_and(|c| c.expires > tick) {
        return false;
    }
    if trigger.cooldown_ticks.is_some()
        && lookup(cooldowns, key).is_none()
        && cooldowns.len() >= MAX_TRIGGER_RECORDS
    {
        return false;
    }
    let counters = links.map_or(&[][..], |l| &l.counters[..]);
    if lookup(counters, key).is_none() && counters.len() >= MAX_TRIGGER_RECORDS {
        return false;
    }
    let e = state.entities.get_mut(holder).expect("holder");
    let counter = entry_mut(&mut super::links(e).counters, key);
    *counter = (*counter + 1) % trigger.every.max(1);
    if *counter != 0 {
        return false;
    }
    if trigger.chance_permille < 1000 && state.random_below(1000) >= trigger.chance_permille {
        return false;
    }
    let cost = library::value(spell, entry.rank, &trigger.mana_cost).max(0) as u32;
    let catalog = ctx.catalog();
    let e = state.entities.get_mut(holder).expect("holder");
    let mana = e.caster.as_ref().map_or(0, |c| c.mana);
    if mana < cost {
        return false;
    }
    // A trigger that spends its item's charges needs them (D213).
    let item = match trigger.item_charges {
        Some(charges) => {
            let slot = crate::items::effects::slot_giving(catalog, e, entry.ability);
            match slot.filter(|&slot| {
                crate::items::effects::charges(catalog, e, slot).unwrap_or(0) >= charges
            }) {
                Some(slot) => Some((slot, charges)),
                None => return false,
            }
        }
        None => None,
    };
    if cost > 0
        && let Some(c) = &mut e.caster
    {
        c.mana -= cost;
    }
    if let Some(duration) = &trigger.cooldown_ticks {
        let duration = library::value(spell, entry.rank, duration).max(0) as u32;
        if duration > 0 {
            *list_entry(&mut super::links(e).trigger_cooldowns, key, || {
                TriggerCooldown {
                    rank: entry.rank,
                    started: tick,
                    expires: tick,
                }
            }) = TriggerCooldown {
                rank: entry.rank,
                started: tick,
                expires: tick + duration,
            };
        }
    }
    if let Some((slot, charges)) = item {
        crate::items::effects::take_charges(catalog, state, holder, slot, Some(charges));
    }
    true
}

/// Whether a trigger's condition holds now, `holder` as caster and `other` as target, its
/// ranked values at `entry`'s rank.
fn holds(
    ctx: &Ctx,
    state: &State,
    holder: EntityId,
    other: EntityId,
    entry: &Entry,
    trigger: &Trigger,
) -> bool {
    let Some(condition) = &trigger.condition else {
        return true;
    };
    let (Some(h), Some(o)) = (
        actor::get(&ctx.senses, state, holder),
        actor::get(&ctx.senses, state, other),
    ) else {
        return false;
    };
    let side = actor::relation(&ctx.senses, &h, &o);
    let judge = actor::Judge::ranked(library::parameters(ctx.ability(entry.ability), entry.rank));
    actor::condition_with(condition, side, &h, &o, &judge)
}

fn entry_mut(list: &mut Vec<(TriggerKey, u32)>, key: TriggerKey) -> &mut u32 {
    list_entry(list, key, || 0)
}

/// Runs queued and immediate reactions (old `SpellReactions.resolve`).
pub fn resolve(ctx: &mut Ctx, state: &mut State) {
    let events = std::mem::take(&mut state.abilities.combat_events);
    for ev in events {
        if ev.damage == 0 {
            continue;
        }
        crate::camps::provoke(&ctx.senses, state, ev.target, ev.source);
        crate::camps::answer(&ctx.senses, state, ev.source, ev.target);
        if ev.weapon
            && state
                .entities
                .get(ev.source)
                .is_some_and(crate::entity::Entity::alive)
        {
            run(
                ctx,
                state,
                ev.source,
                ev.target,
                TriggerEvent::WeaponHit,
                ev.damage,
            );
        }
        if state
            .entities
            .get(ev.target)
            .is_some_and(crate::entity::Entity::alive)
        {
            run(
                ctx,
                state,
                ev.target,
                ev.source,
                TriggerEvent::Damaged,
                ev.damage,
            );
            if ev.weapon && ev.melee {
                run(
                    ctx,
                    state,
                    ev.target,
                    ev.source,
                    TriggerEvent::MeleeDamaged,
                    ev.damage,
                );
            }
            if ev.weapon {
                run(
                    ctx,
                    state,
                    ev.target,
                    ev.source,
                    TriggerEvent::WeaponDamaged,
                    ev.damage,
                );
            }
        }
    }
    intervals(ctx, state);
    // New deaths may queue more; the remainder waits for the next tick.
    for _ in 0..REACTIONS_PER_TICK {
        if state.abilities.reactions.is_empty() {
            break;
        }
        let record = state.abilities.reactions.remove(0);
        let spell = ctx.ability(record.ability);
        let Some(trigger) = spell
            .triggers
            .as_ref()
            .and_then(|t| t.get(usize::from(record.trigger)))
        else {
            continue;
        };
        if record.event == LifecycleEvent::Interval && !interval_valid(ctx, state, &record, trigger)
        {
            continue;
        }
        let caster = actor::restore(ctx.catalog(), &record.source);
        ctx.suppress += 1;
        invoke_lifecycle(ctx, state, &caster, &record, &trigger.operations);
        ctx.suppress -= 1;
    }
}

fn interval_valid(ctx: &Ctx, state: &State, record: &Reaction, trigger: &Trigger) -> bool {
    let Some(holder) = state.entities.get(record.subject) else {
        return false;
    };
    let held = holder
        .unit
        .as_ref()
        .is_some_and(|u| u.contained.is_some() || u.garrison.is_some() || u.release.is_some());
    let timer = holder
        .links
        .as_ref()
        .and_then(|l| lookup(&l.timers, (record.ability, record.trigger)));
    holder.alive()
        && holder.owner == record.source.owner
        && timer.map(|t| t.started) == record.timer_started
        && !held
        && entries(ctx, state, holder.id).iter().any(|e| {
            e.ability == record.ability
                && e.rank == record.rank
                && e.status.as_deref() == trigger.while_status.as_deref()
                && e.grant == record.timer_grant
        })
}

/// Interval timers: fixed cadence, no catch-up; held or silenced holders skip pulses
/// (old `intervals`).
fn intervals(ctx: &mut Ctx, state: &mut State) {
    let tick = state.tick;
    let holders: Vec<EntityId> = state
        .entities
        .iter()
        .filter(|e| {
            e.caster.is_some()
                || !e.statuses.is_empty()
                || e.links.as_ref().is_some_and(|l| !l.timers.is_empty())
        })
        .map(|e| e.id)
        .collect();
    for holder in holders {
        let e = state.entities.get(holder).expect("holder");
        let owner = e.owner;
        // Without an interval trigger the list would bring nothing: its timers go.
        let list = if e.alive() && answers(ctx, state, holder, TriggerEvent::Interval) {
            entries(ctx, state, holder)
        } else {
            Vec::new()
        };
        let mut wanted: Vec<TriggerKey> = Vec::new();
        for entry in &list {
            for (index, trigger) in triggers(ctx, entry, TriggerEvent::Interval) {
                let key = (entry.ability, index);
                let spell = ctx.ability(entry.ability);
                let period = trigger
                    .interval_ticks
                    .as_ref()
                    .map_or(1, |i| library::value(spell, entry.rank, i).max(1) as u32);
                wanted.push(key);
                let e = state.entities.get_mut(holder).expect("holder");
                let timers = e.links.as_ref().map_or(&[][..], |l| &l.timers[..]);
                let existing = lookup(timers, key).cloned();
                let stale = existing.as_ref().is_none_or(|t| {
                    t.rank != entry.rank
                        || t.grant != entry.grant
                        || t.owner != owner
                        || entry.started.is_some_and(|s| t.started != s)
                });
                if stale {
                    if existing.is_none() && timers.len() >= MAX_TRIGGER_RECORDS {
                        continue;
                    }
                    let started = entry.started.unwrap_or(tick);
                    *entry_timer(e, key) = Timer {
                        rank: entry.rank,
                        owner,
                        started,
                        next_tick: started + period,
                        grant: entry.grant,
                    };
                }
                let timer = entry_timer(e, key);
                if timer.next_tick > tick {
                    continue;
                }
                timer.next_tick += ((tick - timer.next_tick) / period + 1) * period;
                let started = timer.started;
                let e = state.entities.get(holder).expect("holder");
                let held = e.unit.as_ref().is_some_and(|u| {
                    u.contained.is_some() || u.garrison.is_some() || u.release.is_some()
                });
                if held
                    || (trigger.blocked_by_silence == Some(true)
                        && statuses::silenced(ctx.catalog(), e))
                    || state.abilities.reactions.len() >= MAX_REACTIONS
                    || !qualifies(ctx, state, holder, entry, index, trigger)
                {
                    continue;
                }
                enqueue(
                    ctx,
                    state,
                    holder,
                    holder,
                    entry,
                    index,
                    LifecycleEvent::Interval,
                    None,
                    None,
                    Some(started),
                );
            }
        }
        let e = state.entities.get_mut(holder).expect("holder");
        if let Some(l) = &mut e.links {
            l.timers.retain(|(k, _)| wanted.contains(k));
        }
        super::tidy(e);
    }
}

fn entry_timer(e: &mut crate::entity::Entity, key: TriggerKey) -> &mut Timer {
    list_entry(&mut super::links(e).timers, key, || Timer {
        rank: 1,
        owner: Owner::Nobody,
        started: 0,
        next_tick: 0,
        grant: None,
    })
}

/// Queues death triggers before the holder's statuses are cleared (old `death`).
pub fn death(ctx: &mut Ctx, state: &mut State, holder: EntityId) {
    let list = entries(ctx, state, holder);
    for entry in &list {
        for (index, trigger) in triggers(ctx, entry, TriggerEvent::Death) {
            if state.abilities.reactions.len() >= MAX_REACTIONS
                || !qualifies(ctx, state, holder, entry, index, trigger)
            {
                continue;
            }
            let source = if trigger.executor.is_some() {
                let Some(s) = &entry.source else {
                    continue;
                };
                Some(match state.entities.get(s.source) {
                    Some(live) if live.owner == s.owner => actor::source(&ctx.senses, state, live),
                    _ => s.clone(),
                })
            } else {
                None
            };
            enqueue(
                ctx,
                state,
                holder,
                holder,
                entry,
                index,
                LifecycleEvent::Death,
                source,
                None,
                None,
            );
        }
    }
}

/// Queues kill triggers of the unit that landed a lethal hit (old `kill`).
pub fn kill(
    ctx: &mut Ctx,
    state: &mut State,
    source: EntityId,
    subject: EntityId,
    owner: Option<Owner>,
) {
    let (Some(holder), Some(victim)) = (state.entities.get(source), state.entities.get(subject))
    else {
        return;
    };
    let mut alive_victim = victim.clone();
    alive_victim.hp = Some(1);
    if !holder.alive()
        || owner.is_some_and(|o| o != holder.owner)
        || !ctx.senses.hostile(holder, &alive_victim)
    {
        return;
    }
    let traits = actor::plain(ctx.catalog(), victim);
    let unit = victim.unit.is_some();
    for entry in &entries(ctx, state, source) {
        for (index, trigger) in triggers(ctx, entry, TriggerEvent::Kill) {
            if (!unit && trigger.include_buildings != Some(true))
                || !actor::matches(&traits, trigger.filter.as_ref())
                || state.abilities.reactions.len() >= MAX_REACTIONS
                || !qualifies(ctx, state, source, entry, index, trigger)
            {
                continue;
            }
            enqueue(
                ctx,
                state,
                source,
                subject,
                entry,
                index,
                LifecycleEvent::Kill,
                None,
                None,
                None,
            );
        }
    }
}

/// Queues weapon release triggers when a unit commits a weapon attack (old
/// `weaponRelease`).
pub fn weapon_release(
    ctx: &mut Ctx,
    state: &mut State,
    holder: EntityId,
    subject: EntityId,
    weapon: WeaponKind,
) {
    let (Some(h), Some(s)) = (state.entities.get(holder), state.entities.get(subject)) else {
        return;
    };
    if ctx.suppress > 0 || !h.alive() || !ctx.senses.hostile(h, s) {
        return;
    }
    let traits = actor::plain(ctx.catalog(), s);
    let unit = s.unit.is_some();
    let silenced = statuses::silenced(ctx.catalog(), h);
    for entry in &entries(ctx, state, holder) {
        for (index, trigger) in triggers(ctx, entry, TriggerEvent::WeaponRelease) {
            let kind = trigger.weapon.map(|w| match w {
                TriggerWeapon::Melee => WeaponKind::Melee,
                TriggerWeapon::Projectile => WeaponKind::Projectile,
                TriggerWeapon::Siege => WeaponKind::Siege,
            });
            if kind.is_some_and(|k| k != weapon)
                || (!unit && trigger.include_buildings != Some(true))
                || !actor::matches(&traits, trigger.filter.as_ref())
                || (trigger.blocked_by_silence == Some(true) && silenced)
                || state.abilities.reactions.len() >= MAX_REACTIONS
                || !qualifies(ctx, state, holder, entry, index, trigger)
            {
                continue;
            }
            enqueue(
                ctx,
                state,
                holder,
                subject,
                entry,
                index,
                LifecycleEvent::WeaponRelease,
                None,
                Some(weapon),
                None,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn enqueue(
    ctx: &mut Ctx,
    state: &mut State,
    holder: EntityId,
    subject: EntityId,
    entry: &Entry,
    index: u8,
    event: LifecycleEvent,
    source: Option<Source>,
    weapon: Option<WeaponKind>,
    timer_started: Option<u32>,
) {
    let (Some(h), Some(s)) = (state.entities.get(holder), state.entities.get(subject)) else {
        return;
    };
    let sight = ctx.senses.sight(state);
    let viewers: Vec<Owner> = super::owners(ctx)
        .iter()
        .copied()
        .filter(|&o| sight.visible(o, s) && (source.is_some() || sight.visible(o, h)))
        .collect();
    let explicit = source.is_some();
    let source = source.unwrap_or_else(|| actor::source(&ctx.senses, state, h));
    let subject_at = s.position;
    let cast = cast::next_cast(state);
    let _ = explicit;
    state.abilities.reactions.push(Reaction {
        event,
        source,
        timer_grant: if event == LifecycleEvent::Interval {
            entry.grant
        } else {
            None
        },
        timer_started: if event == LifecycleEvent::Interval {
            timer_started
        } else {
            None
        },
        weapon,
        subject,
        subject_at,
        cast,
        ability: entry.ability,
        rank: entry.rank,
        trigger: index,
        tick: state.tick,
        viewers,
    });
}

/// Hit and damage triggers run at once (old `run`); `damage` is what the event dealt, for
/// damage thresholds.
fn run(
    ctx: &mut Ctx,
    state: &mut State,
    holder: EntityId,
    other: EntityId,
    event: TriggerEvent,
    damage: u32,
) {
    // Most holders have nothing that answers the event: leave before listing entries.
    if !answers(ctx, state, holder, event) {
        return;
    }
    for entry in &entries(ctx, state, holder) {
        for (index, trigger) in triggers(ctx, entry, event) {
            if !near(state, holder, other, trigger)
                || !holds(ctx, state, holder, other, entry, trigger)
                || !reaches(ctx, state, holder, entry, index, trigger, damage)
                || !qualifies(ctx, state, holder, entry, index, trigger)
            {
                continue;
            }
            ctx.suppress += 1;
            invoke(
                ctx,
                state,
                holder,
                other,
                entry.ability,
                entry.rank,
                &trigger.operations,
            );
            ctx.suppress -= 1;
        }
    }
}

/// Damage would kill `holder`: its first `lethal` trigger that qualifies saves it. It lives
/// on at 1 health, and the trigger's operations run on it at once, before any later blow
/// of the step. Whether one did.
pub fn lethal(ctx: &mut Ctx, state: &mut State, holder: EntityId) -> bool {
    if !answers(ctx, state, holder, TriggerEvent::Lethal) {
        return false;
    }
    for entry in &entries(ctx, state, holder) {
        for (index, trigger) in triggers(ctx, entry, TriggerEvent::Lethal) {
            if !qualifies(ctx, state, holder, entry, index, trigger) {
                continue;
            }
            state.entities.get_mut(holder).expect("holder").hp = Some(1);
            ctx.suppress += 1;
            invoke(
                ctx,
                state,
                holder,
                holder,
                entry.ability,
                entry.rank,
                &trigger.operations,
            );
            ctx.suppress -= 1;
            return true;
        }
    }
    false
}

/// Whether `other` is within a nearby trigger's radius of `holder` (other triggers: always).
fn near(state: &State, holder: EntityId, other: EntityId, trigger: &Trigger) -> bool {
    let Some(radius) = trigger.radius else {
        return true;
    };
    match (state.entities.get(holder), state.entities.get(other)) {
        (Some(h), Some(o)) => actor::within(h.position, o.position, (radius * 1000.0) as i64),
        _ => false,
    }
}

/// An enemy hero cast a spell or died (`source`): the nearby triggers of its enemies within
/// their radius run, the hero as their target (D213).
pub fn nearby(ctx: &mut Ctx, state: &mut State, source: EntityId, event: TriggerEvent) {
    let Some(s) = state.entities.get(source) else {
        return;
    };
    if !ctx.catalog().get(s.definition).is_hero() || actor::illusion(s).is_some() {
        return;
    }
    let (owner, camp, at) = (s.owner, actor::camp(s).map(str::to_string), s.position);
    let holders: Vec<EntityId> = state
        .entities
        .iter()
        .filter(|e| e.id != source && e.unit.is_some() && e.alive())
        .filter(|e| actor::within(e.position, at, MAX_NEARBY))
        .filter(|e| {
            ctx.senses
                .opponents(e.owner, actor::camp(e), owner, camp.as_deref())
        })
        .map(|e| e.id)
        .collect();
    for holder in holders {
        run(ctx, state, holder, source, event, 0);
    }
}

/// The widest a nearby trigger reaches, milli-cells (`rules.rs` bounds the radius at 64).
const MAX_NEARBY: i64 = 64_000;

/// The holder released a spell aimed at the enemy `target`: its cast triggers run on it.
pub fn spell_cast(ctx: &mut Ctx, state: &mut State, holder: EntityId, target: EntityId) {
    run(ctx, state, holder, target, TriggerEvent::Cast, 0);
}

/// The holder released a spell of its own (D215): its released triggers run on the aimed
/// unit, or on itself.
pub fn released(ctx: &mut Ctx, state: &mut State, holder: EntityId, target: Option<EntityId>) {
    let other = target
        .filter(|&t| state.entities.get(t).is_some())
        .unwrap_or(holder);
    run(ctx, state, holder, other, TriggerEvent::Released, 0);
}

/// Counts `damage` toward a trigger's threshold (D215): whether it is reached now (then
/// the count starts over). Triggers without one always pass.
fn reaches(
    ctx: &Ctx,
    state: &mut State,
    holder: EntityId,
    entry: &Entry,
    index: u8,
    trigger: &Trigger,
    damage: u32,
) -> bool {
    let Some(threshold) = &trigger.threshold else {
        return true;
    };
    let need = library::value(ctx.ability(entry.ability), entry.rank, threshold).max(1) as u32;
    let Some(e) = state.entities.get_mut(holder) else {
        return false;
    };
    let key: TriggerKey = (entry.ability, index);
    let links = super::links(e);
    if lookup(&links.thresholds, key).is_none() && links.thresholds.len() >= MAX_TRIGGER_RECORDS {
        return false;
    }
    let sum = list_entry(&mut links.thresholds, key, || 0);
    *sum = sum.saturating_add(damage);
    if *sum < need {
        return false;
    }
    *sum = 0;
    true
}

/// A status with `expired` triggers runs out on `holder` (D215): they are queued like
/// death triggers, at the holder.
pub fn expired(ctx: &mut Ctx, state: &mut State, holder: EntityId, s: &super::Status) {
    let catalog = ctx.catalog();
    let entry = Entry {
        ability: s.key.ability,
        rank: s.rank,
        status: Some(catalog.spells.status(s.key).name.clone()),
        started: Some(s.started),
        grant: Some(s.cast),
        source: s.source_context.as_deref().cloned(),
    };
    for (index, trigger) in triggers(ctx, &entry, TriggerEvent::Expired) {
        if state.abilities.reactions.len() >= MAX_REACTIONS
            || !qualifies(ctx, state, holder, &entry, index, trigger)
        {
            continue;
        }
        let source = if trigger.executor.is_some() {
            let Some(src) = &entry.source else {
                continue;
            };
            Some(match state.entities.get(src.source) {
                Some(live) if live.owner == src.owner => actor::source(&ctx.senses, state, live),
                _ => src.clone(),
            })
        } else {
            None
        };
        enqueue(
            ctx,
            state,
            holder,
            holder,
            &entry,
            index,
            LifecycleEvent::Expired,
            source,
            None,
            None,
        );
    }
}

/// An enemy's spell aimed at `target` meets its targeted triggers before it acts (D212):
/// each that qualifies runs its operations on the spell's caster, a reflecting one casts
/// the spell back at it, and a blocking one stops it. Returns whether the spell lands.
pub fn spell_lands(
    ctx: &mut Ctx,
    state: &mut State,
    caster: &Actor,
    target: EntityId,
    ability: AbilityId,
    rank: u8,
) -> bool {
    let spell = ctx.ability(ability);
    if spell.targeting.kind != canopy_content::abilities::TargetingKind::Unit
        || target == caster.id
        || !answers(ctx, state, target, TriggerEvent::Targeted)
    {
        return true;
    }
    let Some(holder) = actor::get(&ctx.senses, state, target) else {
        return true;
    };
    if actor::relation(&ctx.senses, caster, &holder) != Side::Enemy {
        return true;
    }
    let (mut block, mut reflect) = (false, false);
    for entry in &entries(ctx, state, target) {
        for (index, trigger) in triggers(ctx, entry, TriggerEvent::Targeted) {
            if !holds(ctx, state, target, caster.id, entry, trigger)
                || !qualifies(ctx, state, target, entry, index, trigger)
            {
                continue;
            }
            block |= trigger.block == Some(true);
            reflect |= trigger.reflect == Some(true);
            ctx.suppress += 1;
            invoke(
                ctx,
                state,
                target,
                caster.id,
                entry.ability,
                entry.rank,
                &trigger.operations,
            );
            ctx.suppress -= 1;
        }
    }
    if reflect
        && let (Some(back), Some(mirror)) = (
            actor::get(&ctx.senses, state, caster.id).filter(|c| c.alive),
            actor::get(&ctx.senses, state, target).filter(|t| t.alive),
        )
    {
        let cast = cast::next_cast(state);
        let spell = ctx.ability(ability);
        program::run(
            ctx,
            state,
            Run {
                caster: mirror,
                aim: Aim::Unit(Box::new(back)),
                cast,
                ability,
                rank,
                power: 1000,
                aura: false,
                area_defaults: false,
                operations: Ops::Program(&spell.on_release),
                origin_viewers: None,
                visual_origin: None,
                creation_grant: false,
                item_charges: None,
                origin: None,
                carry: None,
                live: None,
            },
        );
    }
    !block
}

/// An engine event's program (old `invoke`).
fn invoke(
    ctx: &mut Ctx,
    state: &mut State,
    source: EntityId,
    target: EntityId,
    ability: AbilityId,
    rank: u8,
    operations: &[canopy_content::abilities::Operation],
) {
    let (Some(caster), Some(aim)) = (
        actor::get(&ctx.senses, state, source),
        actor::get(&ctx.senses, state, target),
    ) else {
        return;
    };
    if !caster.alive {
        return;
    }
    let cast = cast::next_cast(state);
    program::run(
        ctx,
        state,
        Run {
            caster,
            aim: Aim::Unit(Box::new(aim)),
            cast,
            ability,
            rank,
            power: 1000,
            aura: false,
            area_defaults: false,
            operations: Ops::Program(operations),
            origin_viewers: None,
            visual_origin: None,
            creation_grant: false,
            item_charges: None,
            origin: None,
            carry: None,
            live: None,
        },
    );
}

/// A queued lifecycle program (old `invokeLifecycle`).
fn invoke_lifecycle(
    ctx: &mut Ctx,
    state: &mut State,
    caster: &Actor,
    record: &Reaction,
    operations: &[canopy_content::abilities::Operation],
) {
    let current = actor::get(&ctx.senses, state, caster.id);
    // A queued reward cannot follow a converted unit to its new owner.
    if record.event != LifecycleEvent::Death
        && current.as_ref().is_some_and(|c| c.owner != caster.owner)
    {
        return;
    }
    let point = Mark::point(record.subject_at);
    let visual =
        (record.event == LifecycleEvent::Death && record.subject != caster.id).then(|| {
            EventPoint {
                x: record.subject_at.x,
                y: record.subject_at.y,
                height: super::ground_height(ctx, record.subject_at, None),
            }
        });
    let kind = match record.event {
        LifecycleEvent::Interval => EventKind::Interval,
        LifecycleEvent::Death | LifecycleEvent::Expired => EventKind::Death,
        LifecycleEvent::Kill => EventKind::Kill,
        LifecycleEvent::WeaponRelease => EventKind::WeaponRelease,
    };
    let subject_mark = Mark {
        id: Some(record.subject),
        position: record.subject_at,
        surface: None,
        height: None,
    };
    let target = match record.event {
        LifecycleEvent::WeaponRelease | LifecycleEvent::Interval => subject_mark,
        _ => point.clone(),
    };
    let extra = Extra {
        origin: visual,
        ..Extra::default()
    };
    super::emit(
        ctx,
        state,
        caster,
        &target,
        record.cast,
        record.ability,
        kind,
        extra,
        Some(record.viewers.clone()),
    );
    let aim = match record.event {
        LifecycleEvent::Interval => match current {
            Some(c) => Aim::Unit(Box::new(c)),
            None => Aim::Point(record.subject_at),
        },
        LifecycleEvent::WeaponRelease => match actor::get(&ctx.senses, state, record.subject) {
            Some(v)
                if v.alive
                    && v.targetable
                    && actor::relation(&ctx.senses, caster, &v) == Side::Enemy =>
            {
                Aim::Unit(Box::new(v))
            }
            _ => Aim::Point(record.subject_at),
        },
        _ => Aim::Point(record.subject_at),
    };
    program::run(
        ctx,
        state,
        Run {
            caster: caster.clone(),
            aim,
            cast: record.cast,
            ability: record.ability,
            rank: record.rank,
            power: 1000,
            aura: false,
            area_defaults: false,
            operations: Ops::Program(operations),
            origin_viewers: Some(record.viewers.clone()),
            visual_origin: visual,
            creation_grant: false,
            item_charges: None,
            origin: None,
            carry: None,
            live: None,
        },
    );
}
