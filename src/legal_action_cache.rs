//! Legal-action cache keyed by a caller-supplied state hash plus side. The cache does not
//! hash `Battle` itself — MCTS owns state identity and may clear or replace this cache.

use std::collections::HashMap;

use crate::battle::Battle;
use crate::legal_actions::{enumerate_legal_actions, LegalActions};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LegalActionCacheKey {
    pub state_hash: u64,
    pub side: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LegalActionCacheStats {
    pub entries: usize,
    pub hits: u64,
    pub misses: u64,
}

#[derive(Clone, Debug, Default)]
pub struct LegalActionCache {
    entries: HashMap<LegalActionCacheKey, LegalActions>,
    hits: u64,
    misses: u64,
}

impl LegalActionCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get_or_insert(
        &mut self,
        key: LegalActionCacheKey,
        battle: &Battle,
        side: usize,
    ) -> &LegalActions {
        use std::collections::hash_map::Entry;
        match self.entries.entry(key) {
            Entry::Occupied(e) => {
                self.hits += 1;
                e.into_mut()
            }
            Entry::Vacant(e) => {
                self.misses += 1;
                e.insert(enumerate_legal_actions(battle, side))
            }
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.hits = 0;
        self.misses = 0;
    }

    pub fn stats(&self) -> LegalActionCacheStats {
        LegalActionCacheStats {
            entries: self.entries.len(),
            hits: self.hits,
            misses: self.misses,
        }
    }
}
