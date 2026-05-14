use rustc_hash::FxHashMap;
use std::collections::HashSet;

use crate::effect::EffectState;
use crate::id::Id;
use crate::pokemon::Pokemon;
use crate::types::SideId;

#[derive(Clone, Debug)]
pub struct Side {
    pub id: SideId,
    pub name: String,
    pub avatar: String,

    pub pokemon: Vec<Pokemon>,
    /// Indices into `pokemon` for currently active pokemon, one slot per battle position.
    pub active: Vec<Option<usize>>,
    /// Reverse lookup from roster index to current active slot.
    pub active_slot_by_roster: Vec<Option<usize>>,

    pub active_slots: usize,

    pub side_conditions: FxHashMap<Id, EffectState>,

    /// One map per active slot.
    pub slot_conditions: Vec<FxHashMap<Id, EffectState>>,

    pub request: Option<SideRequest>,
    pub choice: Choice,

    pub fainted_count: u32,
    pub fainted_last_turn: Option<usize>,
    pub fainted_this_turn: Option<usize>,
    pub zmoves_used: u32,
    /// Initialized to true for Gen 9 (Dynamax disabled).
    pub dynamax_used: bool,
    /// Once-per-battle gate covering Mega/Tera/Dynamax choice paths. Once set, legal-action
    /// enumeration stops emitting mechanic variants for this side. Separate from `dynamax_used`,
    /// which is the gen-8-specific flag.
    pub mechanic_used: bool,

    /// Gen-1 only: lastMove is tracked per-side (for Counter and Mirror Move) rather than per-pokemon.
    pub last_move: Option<Id>,
}

#[derive(Clone, Debug)]
pub enum SideRequest {
    TeamPreview {
        max_team_size: usize,
    },
    Move {
        active: Vec<MoveRequest>,
        force_switch: Vec<bool>,
    },
    Switch {
        force_switch: Vec<bool>,
    },
}

#[derive(Clone, Debug)]
pub struct MoveRequest {
    pub moves: Vec<MoveRequestData>,
    pub can_mega_evo: bool,
    pub can_terastallize: Option<String>,
    pub trapped: bool,
    pub maybe_trapped: bool,
}

#[derive(Clone, Debug)]
pub struct MoveRequestData {
    pub move_name: String,
    pub id: Id,
    pub pp: u32,
    pub maxpp: u32,
    pub target: String,
    pub disabled: bool,
}

#[derive(Clone, Debug)]
#[derive(Default)]
pub struct Choice {
    pub done: bool,
    /// Forced switch (e.g. after a faint).
    pub forced: bool,
    pub actions: Vec<ChoiceAction>,
    pub mega: bool,
    pub tera: bool,
    /// Set when maybeTrapped resolves and the choice can't be undone.
    pub cant_undo: bool,
    pub forced_switches_left: u32,
    pub forced_passes_left: u32,
    pub switch_ins: HashSet<usize>,
}


#[derive(Clone, Debug)]
pub enum ChoiceAction {
    Move {
        move_index: usize,
        target_loc: i8,
        mega: bool,
        tera: bool,
    },
    Switch {
        target_index: usize,
    },
    Team {
        team_order: Vec<usize>,
    },
    Shift,
    Pass,
}

impl Side {
    pub fn new(id: SideId, name: String, pokemon: Vec<Pokemon>, active_slots: usize) -> Self {
        let slot_conditions = (0..active_slots).map(|_| FxHashMap::default()).collect();
        Side {
            id,
            name,
            avatar: String::new(),
            active_slot_by_roster: vec![None; pokemon.len()],
            pokemon,
            active: vec![None; active_slots],
            active_slots,
            side_conditions: FxHashMap::default(),
            slot_conditions,
            request: None,
            choice: Choice::default(),
            fainted_count: 0,
            fainted_last_turn: None,
            fainted_this_turn: None,
            zmoves_used: 0,
            // Gen 9: Dynamax unavailable, so start as already used.
            dynamax_used: true,
            mechanic_used: false,
            last_move: None,
        }
    }

    pub fn active_pokemon(&self, slot: usize) -> Option<&Pokemon> {
        self.active
            .get(slot)
            .and_then(|idx| idx.as_ref())
            .map(|&idx| &self.pokemon[idx])
    }

    pub fn active_pokemon_mut(&mut self, slot: usize) -> Option<&mut Pokemon> {
        let idx = self.active.get(slot).and_then(|idx| *idx)?;
        Some(&mut self.pokemon[idx])
    }

    #[inline]
    pub fn rebuild_active_slot_lookup(&mut self) {
        self.active_slot_by_roster.clear();
        self.active_slot_by_roster.resize(self.pokemon.len(), None);
        for (slot, maybe_roster_index) in self.active.iter().copied().enumerate() {
            if let Some(roster_index) = maybe_roster_index {
                if roster_index >= self.active_slot_by_roster.len() {
                    self.active_slot_by_roster.resize(roster_index + 1, None);
                }
                self.active_slot_by_roster[roster_index] = Some(slot);
            }
        }
    }

    #[inline]
    pub fn current_slot(&self, roster_index: usize) -> Option<usize> {
        self.active_slot_by_roster
            .get(roster_index)
            .and_then(|slot| *slot)
            .or_else(|| {
                self.active
                    .iter()
                    .position(|active| *active == Some(roster_index))
            })
    }

    #[inline]
    pub fn set_active_slot(&mut self, slot: usize, roster_index: Option<usize>) {
        if let Some(old_roster_index) = self.active.get(slot).and_then(|idx| *idx) {
            if let Some(mapped_slot) = self.active_slot_by_roster.get_mut(old_roster_index) {
                *mapped_slot = None;
            }
        }

        if let Some(roster_index) = roster_index {
            if roster_index >= self.active_slot_by_roster.len() {
                self.active_slot_by_roster.resize(roster_index + 1, None);
            }
            if let Some(previous_slot) = self.active_slot_by_roster[roster_index] {
                if previous_slot != slot {
                    self.active[previous_slot] = None;
                }
            }
            self.active_slot_by_roster[roster_index] = Some(slot);
        }

        self.active[slot] = roster_index;
    }

    #[inline]
    pub fn replace_active(
        &mut self,
        current_roster_index: usize,
        new_roster_index: usize,
    ) -> Option<usize> {
        let slot = self.current_slot(current_roster_index)?;
        self.set_active_slot(slot, Some(new_roster_index));
        Some(slot)
    }

    #[inline]
    pub fn swap_active_slots(&mut self, a: usize, b: usize) {
        let a_idx = self.active[a];
        let b_idx = self.active[b];
        self.active.swap(a, b);
        if let Some(roster_index) = a_idx {
            self.active_slot_by_roster[roster_index] = Some(b);
        }
        if let Some(roster_index) = b_idx {
            self.active_slot_by_roster[roster_index] = Some(a);
        }
    }

    /// Returns false if already at max layers.
    pub fn add_side_condition(&mut self, id: Id, max_layers: u32) -> bool {
        if let Some(state) = self.side_conditions.get_mut(&id) {
            let layers = state.get_int("layers").unwrap_or(0);
            if layers >= max_layers as i64 {
                return false;
            }
            state.set("layers", crate::effect::EffectValue::Int(layers + 1));
            true
        } else {
            let mut state = EffectState::new(id.clone());
            state.set("layers", crate::effect::EffectValue::Int(1));
            self.side_conditions.insert(id, state);
            true
        }
    }

    /// Returns true if it was present.
    pub fn remove_side_condition(&mut self, id: &Id) -> bool {
        self.side_conditions.remove(id).is_some()
    }

    /// Decrements durations and removes expired conditions. Returns expired IDs so callers can
    /// emit `-sideend`. Conditions without a duration (Stealth Rock / Spikes) are untouched.
    pub fn tick_side_durations(&mut self) -> Vec<Id> {
        let mut expired: Vec<Id> = Vec::new();
        for (id, state) in self.side_conditions.iter_mut() {
            if let Some(dur) = state.duration {
                if dur <= 1 {
                    state.duration = Some(0);
                    expired.push(id.clone());
                } else {
                    state.duration = Some(dur - 1);
                }
            }
        }
        for id in &expired {
            self.side_conditions.remove(id);
        }
        expired
    }

    pub fn has_side_condition(&self, id: &Id) -> bool {
        self.side_conditions.contains_key(id)
    }

    pub fn get_side_condition(&self, id: &Id) -> Option<&EffectState> {
        self.side_conditions.get(id)
    }

    /// Returns false if already present.
    pub fn add_slot_condition(&mut self, slot: usize, id: Id) -> bool {
        if let Some(conditions) = self.slot_conditions.get_mut(slot) {
            if conditions.contains_key(&id) {
                return false;
            }
            let state = EffectState::new(id.clone());
            conditions.insert(id, state);
            true
        } else {
            false
        }
    }

    pub fn get_slot_condition(&self, slot: usize, id: &Id) -> Option<&EffectState> {
        self.slot_conditions.get(slot).and_then(|c| c.get(id))
    }

    /// Returns true if it was present.
    pub fn remove_slot_condition(&mut self, slot: usize, id: &Id) -> bool {
        self.slot_conditions
            .get_mut(slot)
            .is_some_and(|c| c.remove(id).is_some())
    }

    pub fn pokemon_left(&self) -> usize {
        self.pokemon.iter().filter(|p| !p.fainted).count()
    }

    pub fn has_switch_targets(&self) -> bool {
        self.pokemon
            .iter()
            .enumerate()
            .any(|(i, p)| !p.fainted && !self.active.contains(&Some(i)))
    }

    pub fn clear_choice(&mut self) {
        self.choice = Choice::default();
    }
}
