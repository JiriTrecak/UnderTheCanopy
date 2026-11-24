//! What a script keeps across runs (D202: a run's own Lua state is gone at its end):
//! timers, its own events, the store, each player's persistent store (D203), and the
//! match's seeded randomness.

use super::{
    Api, Args, Reply, STORE_ENTRIES, count_entries, keepable, none, one, seconds_to_ticks,
};
use crate::mission::{
    TICKS_PER_SECOND, push_event,
    sandbox::{Handle, Kind, Scalar},
    state::{MAX_PERSISTENT, MAX_STORE, MAX_TIMERS, MapEvent, TimerState},
};
use canopy_content::placement::Owner;

fn timer_handle(name: &str) -> Scalar {
    Scalar::Handle(Handle::new(Kind::Timer, name))
}

pub fn timer_after(api: &mut Api, a: &Args) -> Reply {
    timer(api, a, false)
}

pub fn timer_every(api: &mut Api, a: &Args) -> Reply {
    timer(api, a, true)
}

/// A timer in game time; a new one of the same name replaces it.
fn timer(api: &mut Api, a: &Args, repeats: bool) -> Reply {
    let ticks = seconds_to_ticks(a.get(0).number()?);
    let name = a.get(1).text()?.to_string();
    let data = a.get(2).raw().clone();
    keepable(&data, "A timer's data")?;
    api.draft.timers.retain(|t| t.name != name);
    if api.draft.timers.len() >= MAX_TIMERS {
        return Err(format!("A script runs at most {MAX_TIMERS} timers"));
    }
    api.draft.timers_made += 1;
    api.draft.timers.push(TimerState {
        name: name.clone(),
        due: api.state.tick + ticks,
        every: repeats.then_some(ticks),
        data,
        made: api.draft.timers_made,
    });
    one(timer_handle(&name))
}

pub fn timer_get(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).text()?;
    one(if api.draft.timers.iter().any(|t| t.name == name) {
        timer_handle(name)
    } else {
        Scalar::Nil
    })
}

pub fn timer_get_name(_: &mut Api, a: &Args) -> Reply {
    one(Scalar::String(a.get(0).timer()?.to_string()))
}

pub fn timer_get_remaining(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).timer()?;
    one(match api.draft.timers.iter().find(|t| t.name == name) {
        Some(t) => Scalar::number(
            f64::from(t.due.saturating_sub(api.state.tick)) / f64::from(TICKS_PER_SECOND),
        ),
        None => Scalar::Nil,
    })
}

pub fn timer_remove(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).timer()?;
    api.draft.timers.retain(|t| t.name != name);
    none()
}

pub fn event_raise(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).text()?.to_string();
    let data = a.get(1).raw().clone();
    keepable(&data, "An event's data")?;
    push_event(&mut api.draft, MapEvent::Raised { name, data });
    none()
}

pub fn store_get(api: &mut Api, a: &Args) -> Reply {
    one(api
        .draft
        .store
        .get(a.get(0).text()?)
        .cloned()
        .unwrap_or(Scalar::Nil))
}

/// Stored values are checked once the run finishes (numbers finite, text short enough).
pub fn store_set(api: &mut Api, a: &Args) -> Reply {
    let key = a.get(0).text()?.to_string();
    let value = a.get(1).raw().clone();
    if value.is_nil() {
        api.draft.store.remove(&key);
        return none();
    }
    if count_entries(&value) > STORE_ENTRIES {
        return Err(format!(
            "A stored value holds at most {STORE_ENTRIES} entries"
        ));
    }
    if !api.draft.store.contains_key(&key) && api.draft.store.len() >= MAX_STORE {
        return Err(format!("The store holds at most {MAX_STORE} keys"));
    }
    api.draft.store.insert(key, value);
    none()
}

/// The zero-based player whose persistent store a call names.
fn store_player(a: &Args) -> Result<u8, String> {
    match a.get(0).player()? {
        Owner::Player(p) => Ok(p),
        Owner::Nobody => Err("Needs a player of the match".into()),
    }
}

pub fn persistent_get(api: &mut Api, a: &Args) -> Reply {
    let slot = store_player(a)?;
    let key = a.get(1).text()?;
    one(api
        .draft
        .persistent
        .get(&slot)
        .and_then(|s| s.entries.get(key))
        .cloned()
        .unwrap_or(Scalar::Nil))
}

pub fn persistent_get_keys(api: &mut Api, a: &Args) -> Reply {
    let slot = store_player(a)?;
    let keys = api.draft.persistent.get(&slot).map(|s| {
        s.entries
            .keys()
            .map(|k| Scalar::String(k.clone()))
            .collect::<Vec<_>>()
    });
    one(Scalar::List(keys.unwrap_or_default()))
}

pub fn persistent_is_available(api: &mut Api, a: &Args) -> Reply {
    let slot = store_player(a)?;
    one(Scalar::Boolean(
        api.draft.persistent.get(&slot).is_some_and(|s| s.loaded),
    ))
}

pub fn persistent_set(api: &mut Api, a: &Args) -> Reply {
    let slot = store_player(a)?;
    let key = a.get(1).text()?.to_string();
    let value = a.get(2).raw().clone();
    let store = api.draft.persistent.entry(slot).or_default();
    if value.is_nil() {
        store.entries.remove(&key);
        return none();
    }
    if !super::persistent_valid(&value) {
        return Err(
            "Keeps numbers, text, booleans, lists and tables of them: never handles".into(),
        );
    }
    if count_entries(&value) > STORE_ENTRIES {
        return Err(format!(
            "A stored value holds at most {STORE_ENTRIES} entries"
        ));
    }
    if !store.entries.contains_key(&key) && store.entries.len() >= MAX_PERSISTENT {
        return Err(format!(
            "A player's persistent store holds at most {MAX_PERSISTENT} keys"
        ));
    }
    store.entries.insert(key, value);
    none()
}

pub fn rng_integer(api: &mut Api, a: &Args) -> Reply {
    let (low, high) = (a.get(0).integer()?, a.get(1).integer()?);
    if high < low {
        return Err("Needs low ≤ high".into());
    }
    let span = (high - low + 1) as u64;
    one(Scalar::Integer(low + (api.random() % span) as i64))
}

pub fn rng_number(api: &mut Api, _: &Args) -> Reply {
    one(Scalar::Number(
        (api.random() >> 11) as f64 / (1u64 << 53) as f64,
    ))
}

pub fn rng_pick(api: &mut Api, a: &Args) -> Reply {
    let items = a.get(0).list()?;
    if items.is_empty() {
        return none();
    }
    let index = (api.random() % items.len() as u64) as usize;
    one(items[index].clone())
}

impl Api<'_> {
    /// The match's seeded randomness, drawn deterministically per run and call.
    fn random(&mut self) -> u64 {
        self.draws += 1;
        let mut x = u64::from(self.state.random)
            ^ (u64::from(self.state.tick) << 20)
            ^ (u64::from(self.draws) << 44)
            ^ 0x9E37_79B9_7F4A_7C15;
        x ^= x >> 33;
        x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
        x ^= x >> 33;
        x = x.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        x ^ (x >> 33)
    }
}
