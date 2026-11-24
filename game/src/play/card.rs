//! The command card (old `presentation/commands.ts`): which commands the selection
//! offers, their costs, availability and cooldowns, the category menus and the 4 × 3
//! layout with Back in slot 9, bottom-row spells and full-width banners.
//!
//! Commands come from the focus (the first selected entity): a controlled building
//! offers only its own commands; a controlled unit offers the basic orders for every
//! eligible selected unit, its type's spells and its type's build menu. Availability
//! (reasons) is the player's best knowledge; the simulation decides, and refusals come
//! back as error facts.

use super::{
    know::Knowledge,
    orders::{Targeting, commanded},
};
use crate::settings::Chord;
use canopy_content::{
    Id,
    abilities::{Activation, TargetingKind},
    game::{ActionPlacement, Creation, Definition, Kind, Research},
};
use canopy_sim::{Action, abilities::library};
use std::collections::BTreeMap;

/// A card command's id: a verb alone (`move`, `back`) or with its target
/// (`build:<definition>`, `cast:<binding>`). It is the grammar of the content's command
/// overrides (`commands.json`) and of the player's `command.<id>` bindings, so every id is
/// built here: the card, the bindings catalogue and the controller always agree.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct CommandId(String);

/// The verbs the engine itself puts on the card; the content names the others.
pub mod verb {
    pub const BACK: &str = "back";
    pub const BUILD: &str = "build";
    pub const BUY: &str = "buy";
    pub const CAST: &str = "cast";
    pub const CATEGORY: &str = "category";
    pub const LEARN: &str = "learn";
    pub const PRODUCE: &str = "produce";
    pub const RESEARCH: &str = "research";
    pub const REVIVE: &str = "revive";
}

impl CommandId {
    /// A verb's own command (`move`, `back`).
    pub fn verb(verb: &str) -> Self {
        Self(verb.to_owned())
    }

    /// A verb aimed at one thing (`build:<definition>`).
    pub fn of(verb: &str, target: impl std::fmt::Display) -> Self {
        Self(format!("{verb}:{target}"))
    }

    /// An id as written out (a capture script's `cmd`, a test).
    pub fn parse(text: &str) -> Self {
        Self(text.to_owned())
    }

    /// The Back entry of a category menu.
    pub fn back() -> Self {
        Self::verb(verb::BACK)
    }

    /// Its verb (`build` of `build:<definition>`).
    pub fn verb_name(&self) -> &str {
        self.0.split_once(':').map_or(self.0.as_str(), |(v, _)| v)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for CommandId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// What pressing a command does.
#[derive(Debug, Clone, PartialEq)]
pub enum Activate {
    /// Sends at once; `queue` commands take Shift as append.
    Immediate { action: Action, queue: bool },
    /// Arms a targeting mode.
    Target(Targeting),
    /// Starts building placement.
    Place {
        definition: String,
        actors: Vec<u32>,
    },
    /// Opens a category (`None`: the root card).
    Menu(Option<String>),
}

/// One cost row: the icon id and the amount.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CostView {
    pub icon: Id,
    pub amount: u32,
    /// Lower first (currency `displayOrder`; supply and mana last).
    pub order: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    pub id: CommandId,
    pub name: String,
    pub description: String,
    pub icon: Id,
    /// The authored hotkey (content).
    pub hotkey: Option<String>,
    /// The key that presses it: the player's binding of `command.<id>`, else the
    /// authored hotkey (set by the controller from its keymap).
    pub chord: Option<Chord>,
    pub costs: Vec<CostView>,
    pub reason: Option<String>,
    pub priority: i64,
    pub category: Option<String>,
    pub placement: Option<ActionPlacement>,
    /// Fixed bottom-row column (1–4) of a spell.
    pub column: Option<u32>,
    /// Fixed cell (0-based) a command keeps on every page (a category's `slot`).
    pub slot: Option<usize>,
    /// The learning hero's unspent skill points (learn entries).
    pub points: Option<u32>,
    /// A number shown on the icon: a menu's unspent skill points.
    pub badge: Option<u32>,
    /// Remaining and total cooldown ticks.
    pub cooldown: Option<(u32, u32)>,
    /// Autocast state; right-click sends `alternate`.
    pub autocast: Option<bool>,
    pub alternate: Option<Action>,
    pub actors: Vec<u32>,
    pub activate: Activate,
    /// A passive ability: shown at full brightness like a ready command (its icon carries
    /// the passive frame), but pressing it does nothing.
    pub passive: bool,
}

impl Command {
    pub fn enabled(&self) -> bool {
        self.reason.is_none()
    }

    fn new(
        id: CommandId,
        name: &str,
        description: &str,
        icon: &Id,
        priority: i64,
        activate: Activate,
    ) -> Self {
        Self {
            id,
            name: name.to_owned(),
            description: description.to_owned(),
            icon: icon.clone(),
            hotkey: None,
            chord: None,
            costs: Vec::new(),
            reason: None,
            priority,
            category: None,
            placement: None,
            column: None,
            slot: None,
            points: None,
            badge: None,
            cooldown: None,
            autocast: None,
            alternate: None,
            actors: Vec::new(),
            activate,
            passive: false,
        }
    }
}

const SECONDS_PER_TICK: f64 = 0.025;

/// The cost row icon id that stands for mana (no content icon exists).
pub const MANA: &str = "mana";

fn mana_icon() -> Id {
    Id::new(MANA).expect("a valid id")
}

fn seconds(ticks: u32) -> String {
    let s = f64::from(ticks) * SECONDS_PER_TICK;
    if s.fract() == 0.0 {
        format!("{s:.0}")
    } else {
        format!("{s}")
    }
}

/// A verb's command from the content's action metadata (`actions.actions[verb]`) and
/// its override for `target` (`verb:<id>`); `None` when hidden or unknown.
fn add(
    k: &Knowledge,
    verb: &str,
    target: Option<&Definition>,
    activate: Activate,
) -> Option<Command> {
    let actions = &k.content.actions;
    let meta = actions.actions.get(verb)?;
    let id = match target {
        Some(t) => CommandId::of(verb, &t.id),
        None => CommandId::verb(verb),
    };
    let over = actions.overrides.get(id.as_str());
    if over.and_then(|o| o.hidden) == Some(true) {
        return None;
    }
    let (name, description, icon) = match target {
        Some(t) => (t.name.as_str(), t.description.as_str(), &t.icon),
        None => (meta.name.as_str(), meta.description.as_str(), &meta.icon),
    };
    let mut c = Command::new(
        id,
        name,
        description,
        icon,
        over.and_then(|o| o.priority).unwrap_or(meta.priority),
        activate,
    );
    c.hotkey = over
        .and_then(|o| o.hotkey.clone())
        .or_else(|| meta.hotkey.clone());
    c.category = match over.and_then(|o| o.category.clone()) {
        Some(None) => None,
        Some(Some(cat)) => Some(cat.to_string()),
        None => target
            .and_then(|t| t.category.as_ref())
            .or(meta.category.as_ref())
            .map(|c| c.to_string()),
    };
    c.placement = meta.placement;
    if let Some(t) = target {
        c.costs = creation_costs(k, t);
    }
    Some(c)
}

fn currency_order(k: &Knowledge, item: &str) -> i64 {
    k.content
        .definition(item)
        .and_then(|d| d.display_order)
        .unwrap_or(1000)
}

/// Items of `items` as cost rows, sorted by display order.
pub fn item_costs(k: &Knowledge, items: &[canopy_content::game::Cost]) -> Vec<CostView> {
    let mut costs: Vec<CostView> = items
        .iter()
        .filter_map(|c| {
            let d = k.content.definition(c.item.as_str())?;
            Some(CostView {
                icon: d.icon.clone(),
                amount: c.amount,
                order: currency_order(k, c.item.as_str()),
            })
        })
        .collect();
    costs.sort_by_key(|c| c.order);
    costs
}

/// What a definition costs as the portrait tooltip shows it (old `costs`): its price and
/// supply, nothing for definitions that cannot be created.
pub fn definition_costs(k: &Knowledge, d: &Definition) -> Vec<CostView> {
    if d.creation.is_none() {
        return Vec::new();
    }
    creation_costs(k, d)
}

/// The price of creating `d` plus its supply.
fn creation_costs(k: &Knowledge, d: &Definition) -> Vec<CostView> {
    let mut costs = d
        .creation
        .as_ref()
        .map(|c| item_costs(k, c.items()))
        .unwrap_or_default();
    if let Some(supply) = d.supply_cost.filter(|&s| s > 0) {
        costs.push(CostView {
            icon: k.content.rules.supply_icon.clone(),
            amount: supply,
            order: i64::MAX,
        });
    }
    costs
}

/// Completed own buildings' definitions and what they fulfil (old
/// `fulfilledPrerequisites`: a building and every building that upgrades into it).
pub fn fulfilled_buildings(k: &Knowledge) -> Vec<String> {
    let mut done: Vec<String> = Vec::new();
    for e in k.view.entities.iter() {
        if k.own(e) && k.alive(e) && k.is_building(e) && e.public.construction.is_none() {
            let mut d = k.def(e);
            done.push(d.id.to_string());
            // Upgrades fulfil what they came from: walk the chain backwards.
            let mut guard = 0;
            while let Some(from) = k
                .content
                .definitions
                .iter()
                .find(|x| x.upgrade.as_ref().is_some_and(|u| u.target == d.id))
            {
                done.push(from.id.to_string());
                d = from;
                guard += 1;
                if guard > 16 {
                    break;
                }
            }
        }
    }
    done.sort();
    done.dedup();
    done
}

/// Whether a campaign mission keeps `id` from the player (docs/campaign.md "Tech"): the
/// card leaves locked tech out, as Warcraft III's campaigns do.
fn locked(k: &Knowledge, id: &str) -> bool {
    k.colony()
        .is_some_and(|c| c.locked.iter().any(|l| l.as_str() == id))
}

/// "Requires X, Y" for missing prerequisite buildings.
pub fn prerequisite(k: &Knowledge, requires: Option<&[Id]>, done: &[String]) -> Option<String> {
    let missing: Vec<String> = requires?
        .iter()
        .filter(|id| done.binary_search(&id.to_string()).is_err())
        .map(|id| k.name_of(id.as_str()))
        .collect();
    (!missing.is_empty()).then(|| tr!("card.requires", names = &missing.join(", ")))
}

/// Whether research `id` of a building's `outputs` shows on its card: a level whose previous
/// one (`follows`) is not yet queued, under way or done stays hidden, and a level whose next
/// one already shows gives it its place.
fn chain_shows(
    id: &str,
    outputs: &[Id],
    rules: &BTreeMap<Id, Research>,
    started: &dyn Fn(&str) -> bool,
) -> bool {
    let follows = |r: &str| {
        rules
            .get(r)
            .and_then(|r| r.follows.as_ref())
            .map(Id::as_str)
    };
    if follows(id).is_some_and(|previous| !started(previous)) {
        return false;
    }
    let next = outputs.iter().find(|o| follows(o.as_str()) == Some(id));
    next.is_none_or(|_| !started(id))
}

/// The first level of the chain research `id` belongs to, among `outputs`.
fn chain_head<'a>(
    id: &'a str,
    outputs: &'a [Id],
    rules: &'a BTreeMap<Id, Research>,
) -> Option<&'a str> {
    let mut head = id;
    for _ in 0..outputs.len() {
        match rules.get(head).and_then(|r| r.follows.as_ref()) {
            Some(previous) if outputs.iter().any(|o| o == previous) => head = previous.as_str(),
            _ => return Some(head),
        }
    }
    Some(head)
}

/// Spendable amount of each good.
fn available(k: &Knowledge, item: &str) -> u32 {
    k.colony()
        .and_then(|c| c.goods.iter().find(|g| g.item.as_str() == item))
        .map_or(0, |g| g.available)
}

fn affordable(k: &Knowledge, items: &[canopy_content::game::Cost]) -> bool {
    items
        .iter()
        .all(|c| available(k, c.item.as_str()) >= c.amount)
}

/// The name of the player's cheapest supply building, for supply messages.
fn supply_hint(k: &Knowledge) -> Option<String> {
    let own: Vec<&str> = k
        .view
        .entities
        .iter()
        .filter(|e| k.own(e))
        .map(|e| k.def(e).id.as_str())
        .collect();
    let race = k
        .content
        .rules
        .races
        .values()
        .find(|r| r.roster.iter().any(|id| own.contains(&id.as_str())))?;
    race.roster
        .iter()
        .filter_map(|id| k.content.definition(id.as_str()))
        .filter(|d| {
            d.supply_provided.is_some_and(|s| s > 0)
                && matches!(d.creation, Some(Creation::Construct { .. }))
        })
        .min_by_key(|d| {
            d.creation
                .as_ref()
                .map_or(0, |c| c.items().iter().map(|i| i.amount).sum::<u32>())
        })
        .map(|d| d.id.to_string())
}

/// Why a unit costing `cost` supply cannot be queued (old `supplyAdmission`).
fn supply_admission(k: &Knowledge, cost: u32) -> Option<String> {
    let colony = k.colony()?;
    canopy_sim::economy::supply::admission(&colony.supply, cost, supply_hint(k).as_deref())
        .map(|m| crate::text::message(&m))
}

/// Why a hero cannot be trained (old `heroAdmission`).
fn hero_admission(k: &Knowledge, d: &Definition) -> Option<String> {
    if !d.is_hero() {
        return None;
    }
    let mine = k
        .view
        .entities
        .iter()
        .filter(|e| k.own(e) || k.view.battle.fallen.contains(&e.id()));
    let heroes: Vec<&Definition> = mine
        .clone()
        .map(|e| k.def(e))
        .filter(|x| x.is_hero())
        .collect();
    if heroes.iter().any(|h| h.id == d.id) {
        return Some(tr!("card.hero-in-roster"));
    }
    let capacity = mine
        .filter(|e| k.is_building(e) && e.public.construction.is_none())
        .filter_map(|e| k.def(e).hero_capacity)
        .max()
        .unwrap_or(0);
    (heroes.len() >= capacity as usize).then(|| {
        tr!(
            "card.hero-roster-full",
            count = heroes.len(),
            capacity = capacity
        )
    })
}

/// The selected buildings that act with the focus: own buildings of its type, all built or
/// all under construction, in selection order. Empty unless the focus is such a building.
pub fn building_group(k: &Knowledge, selection: &[u32]) -> Vec<u32> {
    let Some(focus) = selection.first().and_then(|&id| k.entity(id)) else {
        return Vec::new();
    };
    if k.def(focus).kind != Kind::Building || !k.controlled(focus) {
        return Vec::new();
    }
    let building = focus.public.construction.is_some();
    selection
        .iter()
        .filter_map(|&id| k.entity(id))
        .filter(|e| {
            e.definition() == focus.definition()
                && k.controlled(e)
                && e.public.construction.is_some() == building
        })
        .map(|e| e.id().0)
        .collect()
}

/// Of `group`, the building queued work goes to: one not upgrading, then the shortest
/// queue counting the `pending` orders sent to it since the last view, then the first.
pub fn next_in_queue(k: &Knowledge, group: &[u32], pending: &BTreeMap<u32, u32>) -> Option<u32> {
    group.iter().copied().min_by_key(|&id| {
        let work = k
            .entity(id)
            .and_then(|e| e.private.as_ref())
            .map(|p| &*p.economy);
        let queued = work.map_or(0, |w| {
            canopy_sim::economy::lane::items(
                w.production.as_ref(),
                w.research.as_ref(),
                w.revival.as_ref(),
            )
            .len()
        });
        let upgrading = work.is_some_and(|w| w.upgrade.is_some());
        (
            upgrading,
            queued as u32 + pending.get(&id).copied().unwrap_or(0),
        )
    })
}

/// `action` given to `actor` instead, for the building commands a group shares.
pub fn with_actor(action: &Action, actor: u32) -> Action {
    let mut a = action.clone();
    match &mut a {
        Action::Produce { actor: x, .. }
        | Action::Research { actor: x, .. }
        | Action::Revive { actor: x, .. }
        | Action::Upgrade { actor: x }
        | Action::CancelUpgrade { actor: x }
        | Action::Unload { actor: x }
        | Action::Pause { actor: x, .. }
        | Action::Cancel { actor: x, .. } => *x = actor,
        _ => {}
    }
    a
}

/// Every command the selection offers (old `commandCard`), unsorted.
pub fn commands(k: &Knowledge, selection: &[u32]) -> Vec<Command> {
    let Some(focus) = selection.first().and_then(|&id| k.entity(id)) else {
        return Vec::new();
    };
    // An away ally's colony (D107): its card, its goods.
    let acting = k.acting_for(focus.public.owner);
    let k = acting.as_ref().unwrap_or(k);
    let ended = k.view.outcome.is_some();
    if let Some(wares) = focus.shop.as_ref().filter(|_| !focus.remembered) {
        // A shop with tabbed wares sells through the shop panel (D207).
        if wares.iter().any(|w| w.tab.is_some()) {
            return Vec::new();
        }
        return finish(shop(k, focus, wares), ended);
    }
    if !k.controlled(focus) {
        return Vec::new();
    }
    let done = fulfilled_buildings(k);
    let mut out = Vec::new();
    // Several buildings of one type act as a group: the card shows the one queued work
    // would go to, and its commands carry the whole group (`Play::spread`).
    let group = building_group(k, selection);
    let focus = next_in_queue(k, &group, &BTreeMap::new())
        .and_then(|id| k.entity(id))
        .unwrap_or(focus);
    let fid = focus.id().0;
    let d = k.def(focus);
    let private = focus.private.as_ref();
    let work = private.map(|p| &*p.economy);
    if d.kind == Kind::Building {
        if focus.public.construction.is_some() {
            if let Some(mut c) = add(
                k,
                "cancel",
                None,
                Activate::Immediate {
                    action: Action::Cancel {
                        actor: fid,
                        queue: None,
                    },
                    queue: false,
                },
            ) {
                c.description = tr!(
                    "card.cancel-construction",
                    percent = k.content.rules.construction_refund_permille / 10
                );
                out.push(c);
            }
            for c in &mut out {
                c.actors = group.clone();
            }
            return finish(out, ended);
        }
        let occupied = k.view.entities.iter().any(|e| {
            e.combat
                .as_ref()
                .is_some_and(|c| c.garrison == Some(focus.id()))
        });
        if occupied
            && let Some(c) = add(
                k,
                "unload",
                None,
                Activate::Immediate {
                    action: Action::Unload { actor: fid },
                    queue: false,
                },
            )
        {
            out.push(c);
        }
        if let Some(up) = d.upgrade.as_ref().filter(|u| !locked(k, u.target.as_str())) {
            let target = k.content.definition(up.target.as_str());
            if let Some(task) = work.and_then(|w| w.upgrade.as_ref()) {
                if let Some(mut c) = add(
                    k,
                    "cancelUpgrade",
                    None,
                    Activate::Immediate {
                        action: Action::CancelUpgrade { actor: fid },
                        queue: false,
                    },
                ) {
                    let pct = (f64::from(task.progress) / f64::from(up.work_ticks.max(1)) * 100.0)
                        .floor();
                    c.description = tr!(
                        "card.cancel-upgrade",
                        name = target.map_or(up.target.as_str(), |t| t.name.as_str()),
                        percent = pct
                    );
                    out.push(c);
                }
            } else if let Some(mut c) = add(
                k,
                "upgrade",
                None,
                Activate::Immediate {
                    action: Action::Upgrade { actor: fid },
                    queue: false,
                },
            ) {
                if let Some(t) = target {
                    c.name = tr!("card.upgrade-to", name = &t.name);
                    c.icon = t.icon.clone();
                    c.description = tr!(
                        "card.upgrade-description",
                        description = &t.description,
                        seconds = &seconds(up.work_ticks)
                    );
                    c.reason = prerequisite(k, t.requires.as_deref(), &done);
                }
                c.costs = item_costs(k, &up.items);
                if c.reason.is_none() && !affordable(k, &up.items) {
                    c.reason = Some(tr!("card.insufficient-resources"));
                }
                out.push(c);
            }
        }
        if let Some(policy) = &d.behaviors.research {
            let queued: Vec<&str> = k
                .view
                .entities
                .iter()
                .filter(|e| k.own(e))
                .filter_map(|e| e.private.as_ref())
                .filter_map(|p| p.economy.research.as_ref())
                .flat_map(|q| q.queue.iter().map(|r| r.id.as_str()))
                .collect();
            let here = work
                .and_then(|w| w.research.as_ref())
                .map_or(0, |q| q.queue.len());
            let researched: Vec<&str> = k
                .colony()
                .map(|c| c.research.iter().map(|r| r.as_str()).collect())
                .unwrap_or_default();
            // Chains (`follows`) show one level at a time, in their first level's slot.
            let started = |id: &str| researched.contains(&id) || queued.contains(&id);
            let rules = &k.content.rules.research;
            for id in &policy.outputs {
                let Some(rule) = rules.get(id.as_str()) else {
                    continue;
                };
                if locked(k, id.as_str()) {
                    continue;
                }
                if !chain_shows(id.as_str(), &policy.outputs, rules, &started) {
                    continue;
                }
                let mut c = Command::new(
                    CommandId::of(verb::RESEARCH, id),
                    &rule.name,
                    &tr!(
                        "card.research-description",
                        description = &rule.description,
                        seconds = &seconds(rule.work_ticks)
                    ),
                    &rule.icon,
                    rule.priority,
                    Activate::Immediate {
                        action: Action::Research {
                            actor: fid,
                            research: id.clone(),
                        },
                        queue: false,
                    },
                );
                c.priority = chain_head(id.as_str(), &policy.outputs, rules)
                    .and_then(|head| rules.get(head))
                    .map_or(rule.priority, |head| head.priority);
                c.costs = item_costs(k, &rule.items);
                c.reason = if researched.contains(&id.as_str()) {
                    Some(tr!("card.already-researched"))
                } else if queued.contains(&id.as_str()) {
                    Some(tr!("card.research-queued"))
                } else if here >= policy.queue_capacity as usize {
                    Some(tr!("card.research-queue-full"))
                } else if let Some(r) = prerequisite(k, rule.requires.as_deref(), &done) {
                    Some(r)
                } else if !affordable(k, &rule.items) {
                    Some(tr!("card.insufficient-resources"))
                } else {
                    None
                };
                c.actors = vec![fid];
                out.push(c);
            }
        }
        if let Some(policy) = &d.behaviors.revival {
            let reviving: Vec<u32> = work
                .and_then(|w| w.revival.as_ref())
                .map(|q| q.queue.iter().map(|r| r.hero.0).collect())
                .unwrap_or_default();
            let returning: Vec<u32> = k.view.spells.returns.iter().map(|r| r.0.0).collect();
            for &hero in &k.view.battle.fallen {
                let Some(h) = k
                    .entity(hero.0)
                    .filter(|h| k.owner() == Some(h.public.owner))
                else {
                    continue;
                };
                let hd = k.def(h);
                let level = h.combat.as_ref().map_or(1, |c| c.stats.level);
                let items: Vec<canopy_content::game::Cost> = policy
                    .items
                    .iter()
                    .map(|c| {
                        let per = policy
                            .items_per_level
                            .iter()
                            .find(|p| p.item == c.item)
                            .map_or(0, |p| p.amount);
                        canopy_content::game::Cost {
                            item: c.item.clone(),
                            amount: c.amount + per * level.saturating_sub(1),
                        }
                    })
                    .collect();
                let ticks =
                    policy.work_ticks + policy.work_ticks_per_level * level.saturating_sub(1);
                let mut c = Command::new(
                    CommandId::of(verb::REVIVE, hero.0),
                    &tr!("card.revive", name = &hd.name),
                    &tr!(
                        "card.revive-description",
                        level = level,
                        seconds = &seconds(ticks)
                    ),
                    &hd.icon,
                    100,
                    Activate::Immediate {
                        action: Action::Revive {
                            actor: fid,
                            hero: hero.0,
                        },
                        queue: false,
                    },
                );
                c.costs = item_costs(k, &items);
                let supply = hd.supply_cost.unwrap_or(0);
                if supply > 0 {
                    c.costs.push(CostView {
                        icon: k.content.rules.supply_icon.clone(),
                        amount: supply,
                        order: i64::MAX,
                    });
                }
                c.reason = if returning.contains(&hero.0) {
                    Some(tr!("card.hero-returning"))
                } else if reviving.contains(&hero.0) {
                    Some(tr!("card.hero-being-revived"))
                } else if reviving.len() >= policy.queue_capacity as usize {
                    Some(tr!("card.revival-queue-full"))
                } else if let Some(r) = supply_admission(k, supply) {
                    Some(r)
                } else if !affordable(k, &items) {
                    Some(tr!("card.insufficient-resources"))
                } else {
                    None
                };
                out.push(c);
            }
        }
        if let Some(policy) = &d.behaviors.production {
            let production = work.and_then(|w| w.production.as_ref());
            let queued = production.map_or(0, |p| p.queue.len());
            // Only training takes supply: behind other work a unit waits for it.
            let behind = work.is_some_and(|w| {
                !canopy_sim::economy::lane::items(
                    w.production.as_ref(),
                    w.research.as_ref(),
                    w.revival.as_ref(),
                )
                .is_empty()
            });
            let mut units = false;
            for output in &policy.outputs {
                let Some(od) = k.content.definition(output.as_str()) else {
                    continue;
                };
                if locked(k, output.as_str()) {
                    continue;
                }
                units |= od.kind == Kind::Unit;
                if policy.mode != canopy_content::game::ProductionMode::Queued {
                    continue;
                }
                let Some(mut c) = add(
                    k,
                    "produce",
                    Some(od),
                    Activate::Immediate {
                        action: Action::Produce {
                            actor: fid,
                            definition: output.clone(),
                        },
                        queue: false,
                    },
                ) else {
                    continue;
                };
                c.reason = prerequisite(k, od.requires.as_deref(), &done)
                    .or_else(|| hero_admission(k, od))
                    .or_else(|| {
                        policy
                            .queue_capacity
                            .is_some_and(|cap| queued >= cap as usize)
                            .then(|| tr!("card.queue-full"))
                    })
                    .or_else(|| {
                        supply_admission(
                            k,
                            if behind {
                                0
                            } else {
                                od.supply_cost.unwrap_or(0)
                            },
                        )
                    })
                    .or_else(|| {
                        let items = od.creation.as_ref().map_or(&[][..], |c| c.items());
                        (!affordable(k, items)).then(|| tr!("card.insufficient-resources"))
                    });
                out.push(c);
            }
            if units
                && let Some(c) = add(
                    k,
                    "rally",
                    None,
                    Activate::Target(Targeting::Rally {
                        actors: group.clone(),
                    }),
                )
            {
                out.push(c);
            }
            if let Some(p) = production
                && let Some(mut c) = add(
                    k,
                    "pause",
                    None,
                    Activate::Immediate {
                        action: Action::Pause {
                            actor: fid,
                            paused: !p.paused,
                        },
                        queue: false,
                    },
                )
            {
                if p.paused {
                    c.name = tr!("card.resume-production");
                }
                out.push(c);
            }
        }
        for c in &mut out {
            c.actors = group.clone();
        }
        return finish(out, ended);
    }
    // A unit: basic orders for every eligible selected unit.
    let units = commanded(k, selection);
    let movers: Vec<u32> = units
        .iter()
        .copied()
        .filter(|&id| k.def_of(id).is_some_and(|d| d.behaviors.movement.is_some()))
        .collect();
    let fighters: Vec<u32> = units
        .iter()
        .copied()
        .filter(|&id| k.def_of(id).is_some_and(|d| d.behaviors.combat.is_some()))
        .collect();
    if !movers.is_empty() {
        let basic: [(&str, Activate); 5] = [
            (
                "move",
                Activate::Target(Targeting::Move {
                    actors: movers.clone(),
                }),
            ),
            (
                "stop",
                Activate::Immediate {
                    action: Action::Stop {
                        actors: movers.clone(),
                    },
                    queue: false,
                },
            ),
            (
                "hold",
                Activate::Immediate {
                    action: Action::Hold {
                        actors: movers.clone(),
                        append: None,
                    },
                    queue: true,
                },
            ),
            (
                "patrol",
                Activate::Target(Targeting::Patrol {
                    actors: movers.clone(),
                }),
            ),
            (
                "follow",
                Activate::Target(Targeting::Follow {
                    actors: movers.clone(),
                }),
            ),
        ];
        for (verb, activate) in basic {
            if let Some(mut c) = add(k, verb, None, activate) {
                c.actors = movers.clone();
                out.push(c);
            }
        }
    }
    if !fighters.is_empty()
        && let Some(mut c) = add(
            k,
            "attack",
            None,
            Activate::Target(Targeting::Attack {
                actors: fighters.clone(),
            }),
        )
    {
        c.actors = fighters;
        out.push(c);
    }
    spells(k, selection, focus, &mut out);
    // Build: the focus type's menu; actors are every selected unit that can build it.
    if let Some(w) = &d.behaviors.work {
        for building in &w.builds {
            let Some(bd) = k.content.definition(building.as_str()) else {
                continue;
            };
            if locked(k, building.as_str()) {
                continue;
            }
            let actors: Vec<u32> = units
                .iter()
                .copied()
                .filter(|&id| {
                    k.def_of(id)
                        .and_then(|d| d.behaviors.work.as_ref())
                        .is_some_and(|w| w.builds.contains(building))
                })
                .collect();
            let Some(mut c) = add(
                k,
                "build",
                Some(bd),
                Activate::Place {
                    definition: building.to_string(),
                    actors: actors.clone(),
                },
            ) else {
                continue;
            };
            c.reason = prerequisite(k, bd.requires.as_deref(), &done);
            c.actors = actors;
            out.push(c);
        }
    }
    finish(out, ended)
}

/// The skill points hero `id` could spend now: its level less the ranks it learned,
/// when some ability is ready to take one (the learn entries' rule).
pub fn unspent(k: &Knowledge, id: u32) -> u32 {
    let Some(hero) = k.entity(id).filter(|e| k.controlled(e)) else {
        return 0;
    };
    let (Some(cv), Some(policy)) = (
        hero.magic.as_ref().and_then(|m| m.caster.as_ref()),
        k.catalog.spells.caster(hero.definition()),
    ) else {
        return 0;
    };
    let level = hero.combat.as_ref().map_or(1, |c| c.stats.level);
    let rank = |i: usize| cv.ranks.get(i).copied().unwrap_or(0);
    let spent: u32 = policy
        .bindings
        .iter()
        .enumerate()
        .map(|(i, b)| u32::from(rank(i).saturating_sub(b.initial_rank)))
        .sum();
    let learnable = policy.bindings.iter().enumerate().any(|(i, b)| {
        let Some(levels) = &b.learning else {
            return false;
        };
        let ability = &k.content.abilities.abilities[usize::from(b.ability.0)];
        let r = rank(i);
        b.allows(canopy_content::abilities::Control::Player)
            && usize::from(r) < ability.ranks.len()
            && levels.get(usize::from(r)).is_some_and(|&l| level >= l)
    });
    if learnable {
        level.saturating_sub(spent)
    } else {
        0
    }
}

/// The focus type's spells: learn entries (banner menu) and cast entries (bottom row).
fn spells(
    k: &Knowledge,
    selection: &[u32],
    focus: &canopy_sim::view::EntityView,
    out: &mut Vec<Command>,
) {
    // The first controlled unit of the focus's type with abilities casts.
    let Some(caster) = selection.iter().filter_map(|&id| k.entity(id)).find(|e| {
        e.definition() == focus.definition()
            && k.controlled(e)
            && e.magic.as_ref().is_some_and(|m| m.caster.is_some())
    }) else {
        return;
    };
    let d = k.def(caster);
    let Some(authored) = d.behaviors.abilities.as_ref() else {
        return;
    };
    let Some(magic) = caster.magic.as_ref() else {
        return;
    };
    let Some(cv) = magic.caster.as_ref() else {
        return;
    };
    let Some(policy) = k.catalog.spells.caster(caster.definition()) else {
        return;
    };
    let level = caster.combat.as_ref().map_or(1, |c| c.stats.level);
    let cdr = caster
        .combat
        .as_ref()
        .map_or(0, |c| c.stats.cooldown_reduction_permille);
    let spent: u32 = policy
        .bindings
        .iter()
        .enumerate()
        .map(|(i, b)| {
            u32::from(
                cv.ranks
                    .get(i)
                    .copied()
                    .unwrap_or(0)
                    .saturating_sub(b.initial_rank),
            )
        })
        .sum();
    let casting = magic.casting.is_some();
    let actor = caster.id().0;
    for (i, binding) in policy.bindings.iter().enumerate() {
        let Some(content_binding) = authored.bindings.get(i) else {
            continue;
        };
        // A binding learned but without a command (Dota's Attribute Bonus) has a learn
        // entry only, after the ability buttons' ones; it never shows on the card.
        let command = content_binding.command.as_ref();
        if (command.is_none() && binding.learning.is_none())
            || !binding.allows(canopy_content::abilities::Control::Player)
        {
            continue;
        }
        // An upgrade casts another ability in the binding's place.
        let cast = cv.abilities.get(i).copied().unwrap_or(binding.ability);
        let ability = &k.content.abilities.abilities[usize::from(cast.0)];
        let rank = cv.ranks.get(i).copied().unwrap_or(0);
        let max = ability.ranks.len() as u8;
        // Old `commands`: the command's icon, else the spell's presentation's, else the
        // caster's.
        let icon = command
            .and_then(|c| c.icon.clone())
            .or_else(|| ability.presentation.icon.clone())
            .unwrap_or_else(|| d.icon.clone());
        if let Some(levels) = &binding.learning {
            let mut c = Command::new(
                CommandId::of(verb::LEARN, &binding.id),
                &ability.name,
                "",
                &icon,
                60,
                Activate::Immediate {
                    action: Action::LearnAbility {
                        actor,
                        ability: binding.id.clone(),
                    },
                    queue: false,
                },
            );
            let required = levels.get(usize::from(rank)).copied();
            c.description = match required {
                Some(l) if rank < max => tr!(
                    "card.learn-description",
                    description = &ability.description,
                    rank = rank + 1,
                    max = max,
                    level = l
                ),
                _ => tr!(
                    "card.learned-description",
                    description = &ability.description,
                    rank = rank,
                    max = max
                ),
            };
            c.reason = if rank >= max {
                Some(tr!("card.fully-learned"))
            } else if casting {
                Some(tr!("card.casting"))
            } else if required.is_some_and(|l| level < l) {
                Some(tr!("card.requires-level", level = required.unwrap_or(0)))
            } else if spent >= level {
                Some(tr!("card.no-skill-points"))
            } else {
                None
            };
            c.category = Some("category.hero.skills".into());
            // Points count on the menu only where one can be spent now.
            c.points = c.reason.is_none().then(|| level.saturating_sub(spent));
            // A learn-only entry takes its cell's grid key.
            c.column = command.map(|c| c.column);
            c.hotkey = command.map(|c| c.hotkey.clone());
            c.actors = vec![actor];
            out.push(c);
        }
        let Some(command) = command.filter(|_| rank > 0) else {
            continue;
        };
        let passive = ability.activation == Activation::Passive;
        let mana = library::value(ability, rank, &ability.cast.cost.amount).max(0) as u32;
        let base = library::value(ability, rank, &ability.cast.cooldown.ticks).max(0) as f64;
        let total = (base * f64::from(1000 - cdr.min(1000) as i32) / 1000.0).round() as u32;
        let ready = cv
            .cooldowns
            .iter()
            .find(|(a, _)| *a == cast)
            .map_or(0, |&(_, t)| t);
        let remaining = ready.saturating_sub(k.tick());
        let kind = ability.targeting.kind;
        let activate = match kind {
            TargetingKind::Caster => Activate::Immediate {
                action: Action::CastAbility {
                    actor,
                    binding: binding.id.clone(),
                    target: canopy_sim::action::CastTarget::Unit { entity: actor },
                },
                queue: false,
            },
            TargetingKind::Unit | TargetingKind::Point => Activate::Target(Targeting::Cast {
                actor,
                binding: binding.id.clone(),
                unit: kind == TargetingKind::Unit,
            }),
        };
        let mut c = Command::new(
            CommandId::of(verb::CAST, &binding.id),
            &ability.name,
            "",
            &icon,
            60,
            activate,
        );
        let mut description = ability.description.clone();
        if kind == TargetingKind::Point
            && let Some(radius) = &ability.targeting.radius
        {
            description.push_str(" · ");
            description.push_str(&tr!(
                "card.radius",
                radius = library::value(ability, rank, radius)
            ));
        }
        description.push('\n');
        description.push_str(&tr!(
            "card.rank-cooldown",
            rank = rank,
            max = max,
            seconds = &seconds(total)
        ));
        c.description = description;
        if mana > 0 {
            c.costs.push(CostView {
                icon: mana_icon(),
                amount: mana,
                order: i64::MAX,
            });
        }
        c.cooldown = (remaining > 0).then_some((remaining, total.max(1)));
        c.passive = passive;
        c.reason = if passive {
            Some(tr!("card.passive-ability"))
        } else if casting {
            Some(tr!("card.casting"))
        } else if remaining > 0 {
            Some(tr!(
                "card.ready-in",
                seconds = (f64::from(remaining) * SECONDS_PER_TICK).ceil()
            ))
        } else if cv.mana < mana {
            Some(tr!("card.not-enough-mana"))
        } else {
            None
        };
        c.placement = Some(ActionPlacement::BottomRow);
        c.column = Some(command.column);
        c.hotkey = Some(command.hotkey.clone());
        if ability.autocast.is_some() {
            let on = cv.autocast.get(i).copied().unwrap_or(false);
            c.autocast = Some(on);
            c.alternate = Some(Action::AbilityAutocast {
                actor,
                binding: binding.id.clone(),
                enabled: !on,
            });
        }
        c.actors = vec![actor];
        out.push(c);
    }
}

/// Whether one of the player's heroes (a unit with an inventory), or for a hire any unit
/// of theirs, stands within the shop's range of its footprint, as the simulation judges a
/// purchase.
pub fn unit_at_shop(k: &Knowledge, shop: &canopy_sim::view::EntityView, hire: bool) -> bool {
    buyer_at_shop(k, shop, hire).is_some()
}

/// The unit of the player's a purchase at `shop` goes to: the nearest one in reach, as the
/// simulation picks it.
pub fn buyer_at_shop<'k>(
    k: &'k Knowledge,
    shop: &canopy_sim::view::EntityView,
    hire: bool,
) -> Option<&'k canopy_sim::view::EntityView> {
    let d = k.def(shop);
    let range = d.shop.as_ref().map(|s| s.range)?;
    let (w, h) = d
        .footprint
        .as_ref()
        .map_or((0.0, 0.0), |f| (f64::from(f.width), f64::from(f.depth)));
    let quarter = (f64::from(shop.public.rotation) / 90_000.0).round() as i64;
    let (hx, hy) = if quarter.rem_euclid(2) == 1 {
        (h / 2.0, w / 2.0)
    } else {
        (w / 2.0, h / 2.0)
    };
    k.view
        .entities
        .iter()
        .filter_map(|e| {
            let ed = k.def(e);
            // An image buys nothing (D212).
            let image = e.magic.as_ref().is_some_and(|m| m.summoned);
            if !k.own(e) || !k.alive(e) || k.held(e.id().0) || image {
                return None;
            }
            let able = if hire {
                ed.kind == canopy_content::game::Kind::Unit
            } else {
                ed.behaviors.inventory.is_some()
            };
            if !able {
                return None;
            }
            let reach = range + ed.dimensions.as_ref().map_or(0.0, |d| d.radius);
            let dx = (f64::from(e.public.position.x - shop.public.position.x) / 1000.0).abs() - hx;
            let dy = (f64::from(e.public.position.y - shop.public.position.y) / 1000.0).abs() - hy;
            let d2 = dx.max(0.0).powi(2) + dy.max(0.0).powi(2);
            (d2 <= reach * reach).then_some((d2, e))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.id().0.cmp(&b.1.id().0)))
        .map(|(_, e)| e)
}

/// What a ware costs the player now (D208): an item with a recipe, bought whole, costs only
/// the parts `buyer` does not hold.
pub fn ware_price(
    k: &Knowledge,
    wares: &[canopy_sim::items::shop::WareView],
    ware: &canopy_sim::items::shop::WareView,
    buyer: Option<&canopy_sim::view::EntityView>,
) -> Vec<canopy_content::game::Cost> {
    // With no buyer near, a shop with a stash builds from what waits there (D214).
    let slots = match buyer {
        Some(b) => b
            .magic
            .as_ref()
            .and_then(|m| m.inventory.as_ref())
            .map(|i| i.slots.clone())
            .unwrap_or_default(),
        None => stash_items(k).iter().map(|s| Some(s.item)).collect(),
    };
    let price_of = |d| wares.iter().find(|w| w.item == d).map(|w| w.price.clone());
    canopy_sim::items::shop::whole(&k.catalog, &slots, ware.item, &price_of)
        .map_or_else(|| ware.price.clone(), |w| w.price)
}

/// What `item` costs where it is sold: the first shop of the content listing it, else
/// the sum of its recipe's parts (D208). Empty when nothing sells it.
pub fn listed_price(
    k: &Knowledge,
    item: canopy_sim::catalog::Def,
) -> Vec<canopy_content::game::Cost> {
    canopy_sim::items::shop::list_price(&k.catalog, None, item).unwrap_or_default()
}

/// What waits in the player's stash (D214).
pub fn stash_items(k: &Knowledge) -> &[canopy_sim::items::stash::Stashed] {
    k.view.colony.as_ref().map_or(&[], |c| c.stash.as_slice())
}

/// Whether the player can buy at `shop` with none of their carriers near: it has a stash
/// and the player has a unit that carries items (D214).
pub fn stash_open(k: &Knowledge, shop: &canopy_sim::view::EntityView) -> bool {
    k.def(shop).shop.as_ref().is_some_and(|s| s.stash.is_some())
        && k.view
            .entities
            .iter()
            .any(|e| k.own(e) && k.def(e).behaviors.inventory.is_some())
}

/// A shop's wares (Warcraft III's Goblin Merchant): one button per ware, its price, the
/// stock on the icon and the restock sweep while it is sold out. Buying sends `produce`
/// to the shop; the simulation picks the player's nearest hero in range (for a hire, a
/// tavern's hero, any unit of theirs, D198).
fn shop(
    k: &Knowledge,
    focus: &canopy_sim::view::EntityView,
    wares: &[canopy_sim::items::shop::WareView],
) -> Vec<Command> {
    if k.owner().is_none() {
        return Vec::new();
    }
    let buyer = buyer_at_shop(k, focus, false);
    let near_hero = buyer.is_some() || stash_open(k, focus);
    let near_unit = unit_at_shop(k, focus, true);
    wares
        .iter()
        .enumerate()
        .filter(|(_, ware)| !ware.hidden)
        .map(|(index, ware)| {
            let item = k.catalog.get(ware.item);
            let hire = item.kind == canopy_content::game::Kind::Unit;
            let near = if hire { near_unit } else { near_hero };
            let label = if hire {
                tr!("card.hire", name = &item.name)
            } else {
                tr!("card.buy", name = &item.name)
            };
            let mut c = Command::new(
                CommandId::of(verb::BUY, &item.id),
                &label,
                &tr!(
                    "card.buy-description",
                    description = &item.description,
                    stock = ware.stock,
                    most = ware.most
                ),
                &item.icon,
                -(index as i64),
                Activate::Immediate {
                    action: Action::Produce {
                        actor: focus.id().0,
                        definition: item.id.clone(),
                    },
                    queue: false,
                },
            );
            let price = ware_price(k, wares, ware, buyer);
            c.costs = item_costs(k, &price);
            c.badge = Some(ware.stock);
            if ware.stock == 0 {
                c.cooldown = ware.restock;
            }
            c.actors = vec![focus.id().0];
            c.reason = ware_reason(k, ware, &price, hire, near);
            c
        })
        .collect()
}

/// Why a ware cannot be bought now, if it cannot.
pub fn ware_reason(
    k: &Knowledge,
    ware: &canopy_sim::items::shop::WareView,
    price: &[canopy_content::game::Cost],
    hire: bool,
    near: bool,
) -> Option<String> {
    if k.view.outcome.is_some() {
        Some(tr!("card.match-ended"))
    } else if ware.stock == 0 {
        Some(tr!("card.sold-out"))
    } else if !near {
        Some(if hire {
            tr!("card.unit-near-shop")
        } else {
            tr!("card.hero-near-shop")
        })
    } else if !affordable(k, price) {
        Some(tr!("card.insufficient-resources"))
    } else {
        None
    }
}

/// Every command is unavailable once the match is decided.
fn finish(mut out: Vec<Command>, ended: bool) -> Vec<Command> {
    if ended {
        for c in &mut out {
            c.reason.get_or_insert_with(|| tr!("card.match-ended"));
        }
    }
    out
}

/// Old `commandOrder`: priority descending, learn entries by column (learn-only ones
/// last), then id.
fn order(a: &Command, b: &Command) -> std::cmp::Ordering {
    b.priority
        .cmp(&a.priority)
        .then_with(|| {
            if a.id.verb_name() == verb::LEARN && b.id.verb_name() == verb::LEARN {
                let column = |c: &Command| c.column.unwrap_or(u32::MAX);
                column(a).cmp(&column(b))
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .then_with(|| a.id.cmp(&b.id))
}

/// The entries of one menu (old `commandMenu`): commands in `category` and its
/// populated child categories, sorted, with Back first inside a submenu.
pub fn menu(k: &Knowledge, all: &[Command], category: Option<&str>) -> Vec<Command> {
    let cats = &k.content.actions.categories;
    // A category is populated if a command lies in it or in a descendant.
    let populated = |cat: &str| -> bool {
        all.iter().any(|c| {
            let mut at = c.category.clone();
            let mut guard = 0;
            while let Some(x) = at {
                if x == cat {
                    return true;
                }
                at = cats
                    .get(x.as_str())
                    .and_then(|m| m.parent.as_ref())
                    .map(|p| p.to_string());
                guard += 1;
                if guard > 8 {
                    break;
                }
            }
            false
        })
    };
    // A command in an empty or unknown category falls back to the root.
    let home = |c: &Command| -> Option<String> {
        c.category
            .clone()
            .filter(|cat| cats.contains_key(cat.as_str()) && populated(cat))
    };
    let category = category.filter(|c| populated(c));
    let mut entries: Vec<Command> = all
        .iter()
        .filter(|c| home(c).as_deref() == category)
        .cloned()
        .collect();
    for (id, meta) in cats {
        let parent = meta.parent.as_ref().map(|p| p.to_string());
        if parent.as_deref() == category && populated(id.as_str()) {
            let mut c = Command::new(
                CommandId::of(verb::CATEGORY, id),
                &meta.name,
                &meta.description,
                &meta.icon,
                meta.priority,
                Activate::Menu(Some(id.to_string())),
            );
            c.hotkey = meta.hotkey.clone();
            c.placement = meta.placement;
            c.slot = meta
                .slot
                .and_then(|s| (s as usize).checked_sub(1))
                .filter(|&s| s < SLOTS);
            c.badge = all
                .iter()
                .filter(|x| x.category.as_deref() == Some(id.as_str()))
                .filter_map(|x| x.points)
                .max()
                .filter(|&n| n > 0);
            entries.push(c);
        }
    }
    entries.sort_by(order);
    if let Some(cat) = category {
        let back = &k.content.actions.navigation.back;
        let parent = cats
            .get(cat)
            .and_then(|m| m.parent.as_ref())
            .map(|p| p.to_string());
        let mut c = Command::new(
            CommandId::back(),
            &back.name,
            &back.description,
            &back.icon,
            back.priority,
            Activate::Menu(parent),
        );
        c.hotkey = back.hotkey.clone();
        entries.insert(0, c);
    }
    entries
}

/// Grid columns and rows of the card.
pub const COLUMNS: usize = 4;
pub const ROWS: usize = 3;
pub const SLOTS: usize = COLUMNS * ROWS;
/// Back's slot (row 3, column 1).
pub const BACK_SLOT: usize = 8;

/// One page of a menu laid out (old `commandLayout`/`commandPage`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layout {
    /// Index into the menu's entries for each of the 12 cells.
    pub slots: [Option<usize>; SLOTS],
    /// Full-width banner entries below the grid.
    pub banners: Vec<usize>,
    pub page: usize,
    pub pages: usize,
}

/// The grid keys of the card's cells, row by row (the left hand's Q W E R, A S D F,
/// Z X C V).
pub const GRID: [&str; SLOTS] = [
    "KeyQ", "KeyW", "KeyE", "KeyR", "KeyA", "KeyS", "KeyD", "KeyF", "KeyZ", "KeyX", "KeyC", "KeyV",
];

/// Gives each laid-out cell without a key of its own (a build menu's buildings, a
/// building's training and research) its cell's grid key (UND-19). A key another visible
/// command holds stays with that command.
pub fn grid_keys(entries: &mut [Command], layout: &Layout) {
    let taken: Vec<Chord> = layout
        .slots
        .iter()
        .flatten()
        .chain(&layout.banners)
        .filter_map(|&i| entries[i].chord.clone())
        .collect();
    for (slot, i) in layout.slots.iter().enumerate() {
        let Some(c) = i.and_then(|i| entries.get_mut(i)) else {
            continue;
        };
        let chord = Chord::key(GRID[slot]);
        if c.chord.is_none() && !c.passive && !taken.contains(&chord) {
            c.chord = Some(chord);
        }
    }
}

pub fn layout(entries: &[Command], page: usize) -> Layout {
    let back = entries.iter().position(|c| c.id == CommandId::back());
    let banners: Vec<usize> = (0..entries.len())
        .filter(|&i| entries[i].placement == Some(ActionPlacement::Banner))
        .collect();
    let bottom: Vec<usize> = (0..entries.len())
        .filter(|&i| entries[i].placement == Some(ActionPlacement::BottomRow))
        .collect();
    // Commands that keep a fixed cell, on every page (the first to claim a cell wins).
    let mut fixed: Vec<(usize, usize)> = Vec::new();
    for (i, entry) in entries.iter().enumerate() {
        if let Some(s) = entry.slot.filter(|&s| s < SLOTS)
            && Some(i) != back
            && !banners.contains(&i)
            && !bottom.contains(&i)
            && !(back.is_some() && s == BACK_SLOT)
            && !fixed.iter().any(|&(_, t)| t == s)
        {
            fixed.push((i, s));
        }
    }
    let ordinary: Vec<usize> = (0..entries.len())
        .filter(|&i| {
            Some(i) != back
                && !banners.contains(&i)
                && !bottom.contains(&i)
                && !fixed.iter().any(|&(f, _)| f == i)
        })
        .collect();
    // The cells ordinary commands flow into: all but Back's, the spells' bottom row and
    // the fixed ones.
    let free: Vec<usize> = (0..SLOTS)
        .filter(|&s| {
            !(back.is_some() && s == BACK_SLOT)
                && !(!bottom.is_empty() && s >= 2 * COLUMNS)
                && !fixed.iter().any(|&(_, t)| t == s)
        })
        .collect();
    let size = free.len().max(1);
    let bottom_size = if back.is_some() { 3 } else { 4 };
    let pages = 1
        .max(ordinary.len().div_ceil(size))
        .max(bottom.len().div_ceil(bottom_size));
    let page = page.min(pages - 1);
    let mut out = Layout {
        banners,
        page,
        pages,
        ..Layout::default()
    };
    if let Some(b) = back {
        out.slots[BACK_SLOT] = Some(b);
    }
    for &(i, s) in &fixed {
        out.slots[s] = Some(i);
    }
    for (&i, &slot) in ordinary.iter().skip(page * size).take(size).zip(&free) {
        out.slots[slot] = Some(i);
    }
    for (n, &i) in bottom
        .iter()
        .skip(page * bottom_size)
        .take(bottom_size)
        .enumerate()
    {
        let column = entries[i]
            .column
            .map_or(1 + usize::from(back.is_some()) + n, |c| c as usize);
        let slot = 2 * COLUMNS + column.clamp(1, COLUMNS) - 1;
        if out.slots[slot].is_none() {
            out.slots[slot] = Some(i);
        }
    }
    out
}

/// The command a key chord selects (old `commandShortcut`): an exact match among the
/// page's entries and the always-available basic orders first; otherwise, with Shift,
/// the unshifted chord (Shift queues). Returns the entry and whether Shift queues.
/// Matches each command's [`Command::chord`].
pub fn shortcut<'a>(
    visible: &'a [Command],
    all: &'a [Command],
    pressed: &Chord,
) -> Option<(&'a Command, bool)> {
    const ALWAYS: [&str; 5] = ["move", "attack", "stop", "hold", "patrol"];
    let candidates = || {
        visible
            .iter()
            .chain(all.iter().filter(|c| ALWAYS.contains(&c.id.as_str())))
    };
    if let Some(c) = candidates().find(|c| c.chord.as_ref() == Some(pressed)) {
        return Some((c, false));
    }
    if pressed.shift {
        let plain = Chord {
            shift: false,
            ..pressed.clone()
        };
        return candidates()
            .find(|c| c.chord.as_ref() == Some(&plain))
            .map(|c| (c, true));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_without_a_key_take_their_grid_key_unless_another_command_holds_it() {
        let icon = Id::new("asset.icon").unwrap();
        let entry = |id: &str, key: Option<&str>| {
            let mut c = Command::new(CommandId::parse(id), id, "", &icon, 0, Activate::Menu(None));
            c.chord = key.map(Chord::key);
            c
        };
        // A submenu: Back, three buildings without keys, one already holding W.
        let mut entries = vec![
            entry("back", Some("Escape")),
            entry("build:a", None),
            entry("build:b", None),
            entry("build:c", Some("KeyW")),
            entry("build:d", None),
        ];
        let mut layout = Layout::default();
        layout.slots[0] = Some(1);
        layout.slots[1] = Some(2);
        layout.slots[2] = Some(3);
        layout.slots[3] = Some(4);
        layout.slots[BACK_SLOT] = Some(0);
        grid_keys(&mut entries, &layout);
        let keys: Vec<Option<String>> = entries
            .iter()
            .map(|c| c.chord.as_ref().map(|k| k.code.clone()))
            .collect();
        let key = |k: &str| Some(k.to_string());
        assert_eq!(
            keys,
            [key("Escape"), key("KeyQ"), None, key("KeyW"), key("KeyR")],
            "the second cell's W stays with the command that holds it"
        );
    }

    #[test]
    fn a_research_chain_shows_one_level_at_a_time() {
        let level = |follows: Option<&str>| Research {
            name: String::new(),
            description: String::new(),
            icon: Id::new("asset.icon").unwrap(),
            priority: 0,
            requires: None,
            follows: follows.map(|f| Id::new(f).unwrap()),
            items: Vec::new(),
            work_ticks: 1,
            effects: Vec::new(),
        };
        let ids = ["research.a-1", "research.a-2", "research.a-3", "research.b"];
        let rules: BTreeMap<Id, Research> = [
            (ids[0], level(None)),
            (ids[1], level(Some(ids[0]))),
            (ids[2], level(Some(ids[1]))),
            (ids[3], level(None)),
        ]
        .into_iter()
        .map(|(id, r)| (Id::new(id).unwrap(), r))
        .collect();
        let outputs: Vec<Id> = ids.iter().map(|id| Id::new(*id).unwrap()).collect();
        let shown = |started: &[&str]| -> Vec<&str> {
            let started = |id: &str| started.contains(&id);
            ids.into_iter()
                .filter(|id| chain_shows(id, &outputs, &rules, &started))
                .collect()
        };
        assert_eq!(shown(&[]), ["research.a-1", "research.b"]);
        // Level I queued or under way: level II takes its place.
        assert_eq!(shown(&["research.a-1"]), ["research.a-2", "research.b"]);
        assert_eq!(
            shown(&["research.a-1", "research.a-2"]),
            ["research.a-3", "research.b"]
        );
        // The last level stays, done.
        let all = ["research.a-1", "research.a-2", "research.a-3", "research.b"];
        assert_eq!(shown(&all), ["research.a-3", "research.b"]);
        assert_eq!(
            chain_head("research.a-3", &outputs, &rules),
            Some("research.a-1")
        );
    }

    fn cmd(
        id: &str,
        priority: i64,
        placement: Option<ActionPlacement>,
        column: Option<u32>,
    ) -> Command {
        let mut c = Command::new(
            CommandId::parse(id),
            id,
            "",
            &Id::new("icon").unwrap(),
            priority,
            Activate::Menu(None),
        );
        c.placement = placement;
        c.column = column;
        c
    }

    #[test]
    fn the_layout_fills_rows_reserves_back_and_keeps_spell_columns() {
        let entries: Vec<Command> = (0..5)
            .map(|i| cmd(&format!("c{i}"), 0, None, None))
            .collect();
        let l = layout(&entries, 0);
        assert_eq!(
            &l.slots[..6],
            &[Some(0), Some(1), Some(2), Some(3), Some(4), None]
        );
        assert_eq!(l.pages, 1);

        // Back in slot 9 pushes the ninth ordinary entry past it.
        let mut with_back = vec![cmd("back", 0, None, None)];
        with_back.extend((0..10).map(|i| cmd(&format!("c{i}"), 0, None, None)));
        let l = layout(&with_back, 0);
        assert_eq!(l.slots[BACK_SLOT], Some(0));
        assert_eq!(l.slots[7], Some(8));
        assert_eq!(l.slots[9], Some(9));
        assert_eq!(l.slots[10], Some(10));

        // Bottom-row spells keep their authored columns; ordinary pages hold 8.
        let mut spells: Vec<Command> = (0..9)
            .map(|i| cmd(&format!("o{i}"), 0, None, None))
            .collect();
        spells.push(cmd("cast:a", 0, Some(ActionPlacement::BottomRow), Some(1)));
        spells.push(cmd("cast:b", 0, Some(ActionPlacement::BottomRow), Some(4)));
        spells.push(cmd("banner", 0, Some(ActionPlacement::Banner), None));
        let l = layout(&spells, 0);
        assert_eq!(l.slots[8], Some(9));
        assert_eq!(l.slots[9], None);
        assert_eq!(l.slots[11], Some(10));
        assert_eq!(l.banners, [11]);
        assert_eq!(l.pages, 2);
        let second = layout(&spells, 1);
        assert_eq!(second.slots[0], Some(8));
        assert_eq!(layout(&spells, 9).page, 1);
    }

    #[test]
    fn a_fixed_slot_keeps_its_cell_on_every_page() {
        // Eight ordinary commands, spells in the bottom row and a menu fixed in cell 8:
        // seven ordinary commands flow around it, the eighth goes to the next page.
        let mut entries: Vec<Command> = (0..8)
            .map(|i| cmd(&format!("o{i}"), 0, None, None))
            .collect();
        entries.push(cmd("cast:a", 0, Some(ActionPlacement::BottomRow), Some(1)));
        let mut skills = cmd("category:skills", 0, None, None);
        skills.slot = Some(7);
        entries.push(skills);
        let l = layout(&entries, 0);
        assert_eq!(l.slots[7], Some(9));
        assert_eq!(l.slots[6], Some(6));
        assert_eq!(l.slots[8], Some(8));
        assert_eq!(l.pages, 2);
        let second = layout(&entries, 1);
        assert_eq!(second.slots[0], Some(7));
        assert_eq!(second.slots[7], Some(9));
    }

    #[test]
    fn shortcuts_match_exactly_then_queue_with_shift() {
        let key = |t: &str| Chord::parse(t).unwrap();
        let mut attack = cmd("attack", 190, None, None);
        attack.chord = Some(key("KeyA"));
        let mut hold = cmd("hold", 170, None, None);
        hold.chord = Some(key("Shift+KeyA"));
        let mut build = cmd("category:build", 60, None, None);
        build.chord = Some(key("KeyB"));
        let all = vec![attack.clone(), hold.clone(), build.clone()];
        // Inside a submenu only Back and the basic orders are reachable.
        let visible = vec![cmd("back", 0, None, None)];
        assert_eq!(
            shortcut(&visible, &all, &key("KeyA")).map(|(c, q)| (c.id.as_str(), q)),
            Some(("attack", false))
        );
        assert_eq!(
            shortcut(&visible, &all, &key("Shift+KeyA")).map(|(c, q)| (c.id.as_str(), q)),
            Some(("hold", false))
        );
        assert!(shortcut(&visible, &all, &key("KeyB")).is_none());
        let root = vec![attack, build];
        assert_eq!(
            shortcut(&root, &all, &key("Shift+KeyB")).map(|(c, q)| (c.id.as_str(), q)),
            Some(("category:build", true))
        );
    }
}
