//! A tracing subscriber for the ignored benchmarks: how long each closed span took, by
//! name. Spans may close in any order.
#![allow(clippy::disallowed_methods)] // wall-clock timing of the benchmarks

use std::{
    collections::BTreeMap,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};
use tracing::{
    Event, Metadata, Subscriber,
    span::{Attributes, Id, Record},
};

#[derive(Default)]
pub struct SpanTimer {
    next: AtomicU64,
    names: Mutex<BTreeMap<u64, &'static str>>,
    open: Mutex<BTreeMap<u64, Instant>>,
    samples: Mutex<BTreeMap<&'static str, Vec<f64>>>,
}

impl SpanTimer {
    /// Milliseconds spent in each span since the last [`clear`](Self::clear).
    #[allow(dead_code)] // Not every benchmark reads totals.
    pub fn totals(&self) -> BTreeMap<&'static str, f64> {
        self.samples
            .lock()
            .unwrap()
            .iter()
            .map(|(&name, list)| (name, list.iter().sum()))
            .collect()
    }

    /// Every closed span's milliseconds by name since the last [`clear`](Self::clear).
    #[allow(dead_code)] // Not every benchmark reads samples.
    pub fn samples(&self) -> BTreeMap<&'static str, Vec<f64>> {
        self.samples.lock().unwrap().clone()
    }

    #[allow(dead_code)] // Not every benchmark clears.
    pub fn clear(&self) {
        self.samples.lock().unwrap().clear();
    }
}

impl Subscriber for SpanTimer {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, span: &Attributes<'_>) -> Id {
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        self.names
            .lock()
            .unwrap()
            .insert(id, span.metadata().name());
        Id::from_u64(id)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, _: &Event<'_>) {}
    fn enter(&self, span: &Id) {
        self.open
            .lock()
            .unwrap()
            .insert(span.into_u64(), Instant::now());
    }
    fn exit(&self, span: &Id) {
        let id = span.into_u64();
        let Some(start) = self.open.lock().unwrap().remove(&id) else {
            return;
        };
        let name = self.names.lock().unwrap().get(&id).copied().unwrap_or("?");
        self.samples
            .lock()
            .unwrap()
            .entry(name)
            .or_default()
            .push(start.elapsed().as_secs_f64() * 1000.0);
    }
}
