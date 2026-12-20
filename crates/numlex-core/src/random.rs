//! Random samples that stay put for one evaluation epoch.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::rc::Rc;

/// Samples drawn since the last semantic edit. Repeated passes over the same
/// sheet read the same values; `clear` starts a new epoch. Never persisted.
#[derive(Debug, Default)]
pub struct RandomSampleStore {
    samples: RefCell<HashMap<String, i64>>,
}

impl RandomSampleStore {
    pub fn clear(&self) {
        self.samples.borrow_mut().clear();
    }

    pub fn len(&self) -> usize {
        self.samples.borrow().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

type Draw = Box<dyn Fn(i64, i64) -> i64>;

/// Keys every sample by sheet, line and occurrence within the line.
pub struct RandomContext {
    store: Rc<RandomSampleStore>,
    sheet_id: String,
    line_key: RefCell<String>,
    occurrence: Cell<usize>,
    consumed: Cell<bool>,
    draw: Draw,
}

impl RandomContext {
    pub fn new(sheet_id: Option<&str>, store: Rc<RandomSampleStore>) -> Self {
        Self::with_draw(sheet_id, store, Box::new(uniform))
    }

    /// A context with a fixed generator, for tests.
    pub fn with_draw(sheet_id: Option<&str>, store: Rc<RandomSampleStore>, draw: Draw) -> Self {
        RandomContext {
            store,
            sheet_id: sheet_id.unwrap_or("none").to_owned(),
            line_key: RefCell::new("1".to_owned()),
            occurrence: Cell::new(0),
            consumed: Cell::new(false),
            draw,
        }
    }

    pub fn begin_line(&self, key: &str) {
        *self.line_key.borrow_mut() = key.to_owned();
        self.occurrence.set(0);
        self.consumed.set(false);
    }

    /// Whether the current line actually used a sample. An unselected branch
    /// never does, so the source text alone cannot answer this.
    pub fn did_consume(&self) -> bool {
        self.consumed.get()
    }

    /// The next sample in `low..=high`.
    pub fn next_sample(&self, low: i64, high: i64) -> i64 {
        self.consumed.set(true);
        let n = self.occurrence.replace(self.occurrence.get() + 1);
        let key = format!("{}|{}|{}", self.sheet_id, self.line_key.borrow(), n);
        *self
            .store
            .samples
            .borrow_mut()
            .entry(key)
            .or_insert_with(|| (self.draw)(low, high))
    }
}

/// Unbiased draw in `low..=high`. `RandomState` is seeded by the system, which
/// is enough for dice and lotteries; nothing here is a secret.
fn uniform(low: i64, high: i64) -> i64 {
    let span = (high as i128 - low as i128 + 1) as u128;
    let zone = (1u128 << 64) / span * span;
    loop {
        let sample = u128::from(RandomState::new().build_hasher().finish());
        if sample < zone {
            return (low as i128 + (sample % span) as i128) as i64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_are_stable_within_an_epoch() {
        let store = Rc::new(RandomSampleStore::default());
        let ctx = RandomContext::new(None, store.clone());
        ctx.begin_line("1");
        assert!(!ctx.did_consume());
        let first = (ctx.next_sample(1, 1_000_000), ctx.next_sample(1, 1_000_000));
        assert!(ctx.did_consume());
        ctx.begin_line("1");
        assert_eq!(first, (ctx.next_sample(1, 1_000_000), ctx.next_sample(1, 1_000_000)));
        assert_eq!(store.len(), 2);
        store.clear();
        assert!(store.is_empty());
    }

    #[test]
    fn draws_cover_the_inclusive_range() {
        let seen: std::collections::BTreeSet<i64> = (0..500).map(|_| uniform(-1, 2)).collect();
        assert_eq!(seen.into_iter().collect::<Vec<_>>(), [-1, 0, 1, 2]);
    }
}
