//! Unit orders (old `UnitOrders`, `src/sim/game/unitOrders.ts`, the order schema of
//! `state.ts`, `combatIntent.ts`, and the navigation half of `Combat.planUnits`):
//! issuing and queueing, advancing the queue, and turning move, patrol, follow and hold
//! orders into routes each tick.

pub mod command;
pub mod plan;

use crate::{
    action::{Action, CellPoint},
    entity::{Entity, EntityId, Place, Unit},
};
use serde::{Deserialize, Serialize};

/// Most orders a unit queues behind its current one.
pub const MAX_QUEUED_ORDERS: usize = 16;

/// What a unit was told to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Order {
    /// Walk to a cell; an attack-move engages enemies met on the way (combat).
    #[serde(rename_all = "camelCase")]
    Move {
        destination: Place,
        attack_move: bool,
    },
    /// Stay put and only fight what comes within reach.
    Hold,
    /// Walk back and forth between `origin` (set on the first plan) and `destination`.
    Patrol {
        destination: Place,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin: Option<Place>,
    },
    /// Keep close to a friendly unit; escorts may follow units they do not own.
    Follow {
        target: EntityId,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        escort: bool,
    },
    /// Engage one entity until it dies or is lost; `force` also attacks friends and
    /// passive neutrals (combat).
    Attack { target: EntityId, force: bool },
    /// Walk into a friendly lookout and hold there (garrisons).
    Garrison { target: EntityId },
    /// Harvest a resource and its neighbours of the same kind (economy).
    Gather { target: EntityId },
    /// Build or finish an owned construction site (economy).
    Construct { target: EntityId },
    /// Walk into range and cast (abilities); `owner` and `control` are who ordered it.
    #[serde(rename_all = "camelCase")]
    CastAbility {
        binding: String,
        target: crate::action::CastTarget,
        owner: canopy_content::placement::Owner,
        control: canopy_content::abilities::Control,
    },
    /// Walk to an item and take it (items).
    Pickup { target: EntityId },
    /// Carry slot `slot`'s item (`item` when ordered) to a place or a unit and let it go
    /// there: drop it, give it or sell it to a shop (items).
    Deliver {
        slot: u8,
        item: crate::catalog::Def,
        to: Handover,
    },
    /// A courier's round (D214, items): fetch its owner's stash, carry what it holds to its
    /// owner's hero, come home.
    Courier { stage: CourierStage },
}

/// Where an item is carried (`Order::Deliver`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Handover {
    /// Dropped on the ground there.
    Ground(Place),
    /// Given to the unit, or sold to it when it is a shop.
    Unit(EntityId),
}

/// Where a courier is in its round.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CourierStage {
    /// To the nearest shop with a stash, to take what waits there.
    Fetch,
    /// To its owner's hero, to hand over what it carries.
    Carry,
    /// Back to the nearest shop with a stash.
    Home,
}

impl Order {
    /// The command that starts this order of `unit` when it comes up in the queue (step 4),
    /// checked by that command's rules; `None` for orders that start directly (a courier's
    /// round, joining a construction site).
    pub fn command(&self, unit: EntityId) -> Option<Action> {
        let actors = vec![unit.0];
        let point = |p: &Place| CellPoint {
            x: p.x.max(0) as u32,
            y: p.y.max(0) as u32,
            surface: p.surface.clone(),
        };
        Some(match self {
            Self::Move {
                destination,
                attack_move,
            } => Action::Move {
                actors,
                destination: point(destination),
                attack_move: Some(*attack_move),
                append: None,
            },
            Self::Hold => Action::Hold {
                actors,
                append: None,
            },
            Self::Patrol { destination, .. } => Action::Patrol {
                actors,
                destination: point(destination),
                append: None,
            },
            Self::Follow { target, .. } => Action::Follow {
                actors,
                target: target.0,
                append: None,
            },
            Self::Attack { target, force } => Action::Attack {
                actors,
                target: target.0,
                force: Some(*force),
                append: None,
            },
            Self::Garrison { target } => Action::Garrison {
                actors,
                target: target.0,
                append: None,
            },
            Self::Gather { target } => Action::Gather {
                actors,
                target: target.0,
                append: None,
            },
            Self::CastAbility {
                binding, target, ..
            } => Action::CastAbility {
                actor: unit.0,
                binding: binding.clone(),
                target: target.clone(),
            },
            Self::Pickup { target } => Action::Pickup {
                actor: unit.0,
                target: target.0,
                append: None,
            },
            Self::Deliver { slot, to, .. } => Action::DropItem {
                actor: unit.0,
                slot: u32::from(*slot),
                position: match to {
                    Handover::Ground(p) => Some(point(p)),
                    Handover::Unit(_) => None,
                },
                target: match to {
                    Handover::Unit(t) => Some(t.0),
                    Handover::Ground(_) => None,
                },
                to_slot: None,
            },
            Self::Courier { .. } | Self::Construct { .. } => return None,
        })
    }

    /// Orders another system carries out on its own (old `planUnits`: work, pickup and
    /// garrison orders): combat stands down while one runs.
    pub fn stands_down(&self) -> bool {
        matches!(
            self,
            Self::Garrison { .. }
                | Self::Gather { .. }
                | Self::Construct { .. }
                | Self::Pickup { .. }
                | Self::Deliver { .. }
                | Self::Courier { .. }
        )
    }
}

/// A route is a disposable plan, never the unit's position (old `discardNavigation`).
pub fn discard_navigation(u: &mut Unit) {
    u.route.clear();
    u.goal = None;
    u.stand = None;
    u.segment = None;
    u.detour = None;
    u.settled = false;
}

/// Drops the engagement without touching another system's movement plan (old
/// `releaseCombat`): target, pursuit and weapon swing end; a spent charge keeps its
/// cooldown.
pub fn release_combat(u: &mut Unit) {
    u.target = None;
    u.combat.pursuit = None;
    u.combat.attack = None;
    if let Some(charge) = &mut u.combat.charge {
        charge.target = None;
    }
}

/// Suspends the engagement but keeps orders (old `suspendCombat`): a unit that plans its
/// own navigation for the fight drops that route and replans at once.
pub fn suspend_combat(u: &mut Unit, tick: u32) {
    let engaged = u.target.is_some()
        || u.combat.pursuit.is_some()
        || u.combat.attack.is_some()
        || u.combat.charge.as_ref().is_some_and(|c| c.target.is_some())
        || matches!(u.order, Some(Order::Attack { .. }));
    let returning = u.camp.as_ref().is_some_and(|c| c.returning);
    let owns_navigation = !returning
        && match &u.order {
            None | Some(Order::Attack { .. } | Order::Hold | Order::Patrol { .. }) => true,
            Some(Order::Move { attack_move, .. }) => *attack_move,
            Some(_) => false,
        };
    if engaged && owns_navigation {
        discard_navigation(u);
        u.retry_at = tick;
    }
    release_combat(u);
}

/// Completes an explicit attack order; queued orders, attack-moves and patrols go on
/// (old `finishCombat`).
pub fn finish_combat(u: &mut Unit, tick: u32) {
    suspend_combat(u, tick);
    if matches!(u.order, Some(Order::Attack { .. })) {
        u.order = None;
    }
}

/// Whether a new order would queue behind current work (old `UnitOrders.busy`): an
/// order, queued orders, or a job, cargo, workplace or delivery-before-move.
pub fn busy(e: &Entity) -> bool {
    e.unit
        .as_ref()
        .is_some_and(|u| u.order.is_some() || !u.order_queue.is_empty() || !u.work.is_idle())
}

/// Whether the unit accepts an order now (old `canIssue`): the queue has room for an
/// appended one.
pub fn can_issue(e: &Entity, append: bool) -> bool {
    e.unit.as_ref().is_some_and(|u| {
        u.taunt.is_none()
            && !u.garrison.as_ref().is_some_and(|g| g.crew)
            && (!append || u.order_queue.len() < MAX_QUEUED_ORDERS)
    })
}

/// Cancels current activity: queue, engagement, detours and navigation (the movement part
/// of old `Economy.interrupt`; [`crate::economy::interrupt`] adds jobs and workplaces). A
/// move destination becomes the new order.
pub fn interrupt(e: &mut Entity, destination: Option<Place>) -> bool {
    let Some(u) = e.unit.as_mut() else {
        return false;
    };
    if u.contained.is_some() || u.release.is_some() {
        return false;
    }
    u.order_queue.clear();
    release_combat(u);
    u.tunnel = None;
    u.detour = None;
    u.last_moved_tick = None;
    u.idle = None;
    u.order = destination.map(|destination| Order::Move {
        destination,
        attack_move: false,
    });
    discard_navigation(u);
    true
}

/// Gives the unit an order, or queues it behind current work when appending (old
/// `UnitOrders.issue`). Replacing work goes through the economy's interrupt, so a carrier
/// mid-trip delivers first and then follows a move.
pub fn issue(state: &mut crate::state::State, id: EntityId, order: Order, append: bool) -> bool {
    let tick = state.tick;
    let Some(e) = state.entities.get_mut(id) else {
        return false;
    };
    if !can_issue(e, append) {
        return false;
    }
    if append && busy(e) {
        e.unit.as_mut().expect("unit").order_queue.push(order);
        return true;
    }
    let destination = match &order {
        Order::Move { destination, .. } => Some(destination.clone()),
        _ => None,
    };
    let u = e.unit.as_mut().expect("unit");
    // A lookout keeps its archer only for holding and attacking.
    let leaves = u.garrison.is_some() && !matches!(order, Order::Hold | Order::Attack { .. });
    // Reaffirming the current target keeps a charge already under way.
    let charge = match &order {
        Order::Attack { target, .. }
            if u.combat.charge.as_ref().and_then(|c| c.target) == Some(*target) =>
        {
            Some(*target)
        }
        _ => None,
    };
    crate::economy::interrupt(state, id, destination);
    let u = state
        .entities
        .get_mut(id)
        .and_then(|e| e.unit.as_mut())
        .expect("unit");
    if leaves {
        crate::garrisons::leave(u);
    }
    // A carrier finishing its delivery does not engage yet.
    u.target = match &order {
        Order::Attack { target, .. } if u.work.cargo.is_none() => Some(*target),
        _ => None,
    };
    if charge.is_some()
        && u.target == charge
        && let Some(c) = &mut u.combat.charge
    {
        c.target = charge;
    }
    if !matches!(order, Order::Move { .. }) {
        u.work.pending_move = None;
    }
    u.order = Some(order);
    u.retry_at = tick;
    crate::mission::released(state, id);
    true
}
