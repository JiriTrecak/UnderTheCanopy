//! Routes a command to the system that applies it, for both of its origins: a player's
//! command between ticks (step 1 of the tick) and a unit's queued order replayed when it
//! comes up (step 4, [`crate::orders::plan::advance`]). [`Action::route`] names one system
//! for every action, so a new command does not compile until it is routed. Commands the
//! world answers itself (presence, signals, the map script's) are not routed here.

use crate::{
    abilities::{self, Ctx},
    action::{Action, Route},
    entity::EntityId,
    state::State,
};
use canopy_content::{abilities::Control, placement::Owner};

/// Where a command comes from. The two differ only where the old game's did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// A player's command, applied between ticks: the spatial model is synced first, it
    /// casts and uses items as of the last completed tick, and a new order (neither
    /// appended nor an unload) cancels the casts of the units it reached.
    Player,
    /// A unit's queued order, replayed during step 4 at the current tick.
    Queue,
}

impl Origin {
    /// Runs `apply` at the tick this origin acts on. A player's command acts between ticks
    /// and, as in the old game, sees the last completed one, so a cast accepted now
    /// releases on the same tick as there.
    fn at_tick<T>(self, state: &mut State, apply: impl FnOnce(&mut State) -> T) -> T {
        if self == Self::Queue {
            return apply(state);
        }
        let tick = state.tick;
        state.tick = tick.saturating_sub(1);
        let result = apply(state);
        state.tick = tick;
        result
    }
}

/// Applies `owner`'s unit, ability, item or economy command; `control` is who casts for
/// it. Errors are the rejection message keys.
pub fn apply(
    ctx: &mut Ctx,
    state: &mut State,
    owner: Owner,
    control: Control,
    action: &Action,
    origin: Origin,
) -> Result<(), String> {
    let route = action.route();
    if origin == Origin::Player {
        ctx.spatial.sync_static(state);
        if route != Route::Unit {
            ctx.spatial.sync_bodies(state);
        }
    }
    match route {
        Route::Unit => {
            let reached =
                crate::orders::command::apply(state, ctx.spatial, &ctx.senses, owner, action)?;
            let replaces = !action.append() && !matches!(action, Action::Unload { .. });
            if origin == Origin::Player && replaces {
                for id in reached {
                    abilities::cast::cancel(ctx, state, id, "Interrupted");
                }
            }
            Ok(())
        }
        Route::Ability => origin.at_tick(state, |state| {
            abilities::orders::apply(ctx, state, owner, action, control)
        }),
        Route::Item => origin.at_tick(state, |state| {
            crate::items::inventory::apply(ctx, state, owner, action)
        }),
        Route::Economy => match action {
            // A shop sells; other buildings produce.
            Action::Produce { actor, definition } if crate::items::shop::buys(state, action) => {
                crate::items::shop::buy(ctx, state, owner, EntityId(*actor), definition)
            }
            _ => {
                let senses = ctx.senses;
                let mut economy = ctx.economy.ctx(state, senses.catalog, ctx.spatial);
                crate::economy::command::apply(&mut economy, &senses, owner, action).map(drop)
            }
        },
        Route::Presence | Route::Signal | Route::Script => Err("message.invalid-request".into()),
    }
}
