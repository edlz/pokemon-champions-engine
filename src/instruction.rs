//! Reversible atomic mutations to `Battle`.
//!
//! Every state change is recorded as an `Instruction`. `apply_one` walks a list forward;
//! `reverse_one` walks it backward. MCTS uses this to descend the search tree without
//! cloning the `Battle`. Variants store **old + new snapshots** (not deltas) so reversal
//! is just `swap(old, new)` — the underlying state contains heap-allocated maps and
//! strings that aren't delta-friendly.

use crate::effect::EffectState;
use crate::id::Id;
use crate::pokemon::{MoveSlot, PokemonHandle};
use crate::stats::{BoostsTable, StatsTable};
use crate::types::{PokemonType, PokemonTypes, StatusCondition, Terrain, Weather};

/// Index into `Battle.sides` (0 or 1).
pub type SideIdx = usize;

/// Battle position within a side (0 = a, 1 = b in doubles; always 0 in singles).
pub type SlotIdx = usize;

/// Index into a pokemon's `move_slots` vector.
pub type MoveSlotIdx = usize;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveSlotState {
    pub is_active: bool,
    pub active_turn_started: u32,
    pub active_move_actions: u32,
    pub newly_switched: bool,
}

impl ActiveSlotState {
    pub fn from_pokemon(pokemon: &crate::pokemon::Pokemon) -> Self {
        Self {
            is_active: pokemon.is_active,
            active_turn_started: pokemon.active_turn_started,
            active_move_actions: pokemon.active_move_actions,
            newly_switched: pokemon.newly_switched,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbilityStartFlag {
    IntrepidSword,
    DauntlessShield,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Instruction {
    Damage {
        pokemon: PokemonHandle,
        amount: u32,
    },
    Heal {
        pokemon: PokemonHandle,
        amount: u32,
    },
    /// Direct HP assignment (Pain Split, Explosion self-KO, Endeavor).
    SetHp {
        pokemon: PokemonHandle,
        old: u32,
        new: u32,
    },

    /// Records active slot and boosts at faint time so reversal restores them.
    SetFainted {
        pokemon: PokemonHandle,
        old_fainted: bool,
        new_fainted: bool,
        old_active_slot: Option<SlotIdx>,
        old_boosts: BoostsTable,
    },

    SetBoosts {
        pokemon: PokemonHandle,
        old: BoostsTable,
        new: BoostsTable,
    },

    SetStatus {
        pokemon: PokemonHandle,
        old_status: StatusCondition,
        new_status: StatusCondition,
        old_status_state: EffectState,
        new_status_state: EffectState,
    },

    SetTypes {
        pokemon: PokemonHandle,
        old: PokemonTypes,
        new: PokemonTypes,
    },
    SetAddedType {
        pokemon: PokemonHandle,
        old: Option<PokemonType>,
        new: Option<PokemonType>,
    },

    SetAbility {
        pokemon: PokemonHandle,
        old: Id,
        new: Id,
    },
    SetAbilityStartFlag {
        pokemon: PokemonHandle,
        flag: AbilityStartFlag,
        old: bool,
        new: bool,
    },
    SetItem {
        pokemon: PokemonHandle,
        old_item: Id,
        new_item: Id,
        old_last_item: Id,
        new_last_item: Id,
    },
    /// Mega Evolution, Forme Change (Aegislash, Wishiwashi, Cherrim, etc.)
    SetSpecies {
        pokemon: PokemonHandle,
        old_species: Id,
        new_species: Id,
    },

    /// Power Split / Guard Split / Speed Swap.
    SetStats {
        pokemon: PokemonHandle,
        old: StatsTable,
        new: StatsTable,
    },
    SetSpeed {
        pokemon: PokemonHandle,
        old: u32,
        new: u32,
    },

    SetTerastallized {
        pokemon: PokemonHandle,
        old: Option<PokemonType>,
        new: Option<PokemonType>,
    },
    SetStellarBoostedTypes {
        pokemon: PokemonHandle,
        old: PokemonTypes,
        new: PokemonTypes,
    },

    SetTransformed {
        pokemon: PokemonHandle,
        old: bool,
        new: bool,
    },
    SetIllusion {
        pokemon: PokemonHandle,
        old: Option<IllusionSnapshot>,
        new: Option<IllusionSnapshot>,
    },
    SetCanMegaEvo {
        pokemon: PokemonHandle,
        old: Option<Id>,
        new: Option<Id>,
    },

    AddVolatile {
        pokemon: PokemonHandle,
        id: Id,
        state: EffectState,
    },
    RemoveVolatile {
        pokemon: PokemonHandle,
        id: Id,
        state: EffectState,
    },
    /// Switch-out wipe. Stores the full map for restore.
    ClearVolatiles {
        pokemon: PokemonHandle,
        old: rustc_hash::FxHashMap<Id, EffectState>,
    },
    /// Mutation inside an EffectState's `data` map (e.g. volatile counters).
    SetVolatileData {
        pokemon: PokemonHandle,
        volatile_id: Id,
        key: String,
        old_val: Option<crate::effect::EffectValue>,
        new_val: Option<crate::effect::EffectValue>,
    },

    SetSideCondition {
        side: SideIdx,
        id: Id,
        old: Option<EffectState>,
        new: Option<EffectState>,
    },

    SetSlotCondition {
        side: SideIdx,
        slot: SlotIdx,
        id: Id,
        old: Option<EffectState>,
        new: Option<EffectState>,
    },

    SetWeather {
        old_weather: Weather,
        new_weather: Weather,
        old_state: EffectState,
        new_state: EffectState,
    },
    SetTerrain {
        old_terrain: Terrain,
        new_terrain: Terrain,
        old_state: EffectState,
        new_state: EffectState,
    },
    SetPseudoWeather {
        id: Id,
        old: Option<EffectState>,
        new: Option<EffectState>,
    },

    DeductPP {
        pokemon: PokemonHandle,
        move_index: MoveSlotIdx,
        amount: u8,
    },
    SetMoveSlotDisabled {
        pokemon: PokemonHandle,
        move_index: MoveSlotIdx,
        old_disabled: bool,
        new_disabled: bool,
        old_source: Option<String>,
        new_source: Option<String>,
    },
    SetMoveSlotUsed {
        pokemon: PokemonHandle,
        move_index: MoveSlotIdx,
        old: bool,
        new: bool,
    },
    SetMoveSlots {
        pokemon: PokemonHandle,
        old_move_slots: Vec<MoveSlot>,
        new_move_slots: Vec<MoveSlot>,
        old_base_moves: Vec<Id>,
        new_base_moves: Vec<Id>,
    },

    SetActiveSlot {
        side: SideIdx,
        slot: SlotIdx,
        old: Option<usize>,
        new: Option<usize>,
        old_outgoing_state: Option<ActiveSlotState>,
        old_incoming_state: Option<ActiveSlotState>,
        set_switch_state: bool,
    },
    SetFaintedCount {
        side: SideIdx,
        old: u32,
        new: u32,
    },
    SetFaintedLastTurn {
        side: SideIdx,
        old: Option<usize>,
        new: Option<usize>,
    },
    SetFaintedThisTurn {
        side: SideIdx,
        old: Option<usize>,
        new: Option<usize>,
    },

    // Per-turn fields read across turn boundaries (Stomping Tantrum, Temper Flare,
    // Lash Out, Retaliate, Dancer, Instruct) — must be reversible.
    SetMoveThisTurnResult {
        pokemon: PokemonHandle,
        old: Option<bool>,
        new: Option<bool>,
    },
    SetMoveLastTurnResult {
        pokemon: PokemonHandle,
        old: Option<bool>,
        new: Option<bool>,
    },
    SetLastMove {
        pokemon: PokemonHandle,
        old: Option<Id>,
        new: Option<Id>,
    },
    SetLastMoveTargetLoc {
        pokemon: PokemonHandle,
        old: Option<i8>,
        new: Option<i8>,
    },
    SetStatsRaisedThisTurn {
        pokemon: PokemonHandle,
        old: bool,
        new: bool,
    },
    SetStatsLoweredThisTurn {
        pokemon: PokemonHandle,
        old: bool,
        new: bool,
    },

    SetTurn {
        old: u32,
        new: u32,
    },
    SetEnded {
        old: bool,
        new: bool,
    },
    SetWinner {
        old: Option<crate::types::SideId>,
        new: Option<crate::types::SideId>,
    },
    SetLastMoveUsed {
        old: Option<Id>,
        new: Option<Id>,
    },
}

/// Snapshot of Illusion data needed to reverse a reveal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IllusionSnapshot {
    pub species_id: Id,
    pub gender: crate::types::Gender,
    pub level: u8,
    pub shiny: bool,
}

/// A possible branch outcome: an ordered list of mutations and the probability of seeing it.
/// The MCTS chance-node sampler picks one from a `Vec<StateInstructions>` weighted by `percentage`.
#[derive(Clone, Debug, Default)]
pub struct StateInstructions {
    /// 0.0..=1.0.
    pub percentage: f32,
    pub instruction_list: Vec<Instruction>,
    /// MCTS uses this to increment tree depth only on end-of-turn boundaries, not on
    /// mid-turn chance-node siblings.
    pub end_of_turn_triggered: bool,
}

impl Instruction {
    /// SetFainted convenience for the live -> fainted transition.
    pub fn faint(handle: PokemonHandle, slot: Option<SlotIdx>, boosts: BoostsTable) -> Self {
        Instruction::SetFainted {
            pokemon: handle,
            old_fainted: false,
            new_fainted: true,
            old_active_slot: slot,
            old_boosts: boosts,
        }
    }

    /// Holder-consumes-item: `new_last_item` records the consumed item for Recycle / Symbiosis.
    pub fn consume_item(handle: PokemonHandle, item: Id, last_item: Id) -> Self {
        Instruction::SetItem {
            pokemon: handle,
            old_item: item.clone(),
            new_item: Id::none(),
            old_last_item: last_item,
            new_last_item: item,
        }
    }

    /// Forced removal (Knock Off / Corrosive Gas / Fling / Magician). Crucially does NOT
    /// update `last_item`, so Harvest / Recycle can't bring the item back.
    pub fn take_item(handle: PokemonHandle, item: Id, last_item: Id) -> Self {
        Instruction::SetItem {
            pokemon: handle,
            old_item: item,
            new_item: Id::none(),
            old_last_item: last_item.clone(),
            new_last_item: last_item,
        }
    }
}

impl StateInstructions {
    pub fn new() -> Self {
        Self {
            percentage: 1.0,
            instruction_list: Vec::new(),
            end_of_turn_triggered: false,
        }
    }

    /// Pre-allocates `instruction_list` with `cap`. Full-turn branches typically
    /// accumulate 8-30 instructions; pre-sizing avoids the early Vec doublings.
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            percentage: 1.0,
            instruction_list: Vec::with_capacity(cap),
            end_of_turn_triggered: false,
        }
    }

    pub fn update_percentage(&mut self, p: f32) {
        self.percentage *= p;
    }

    pub fn push(&mut self, inst: Instruction) {
        self.instruction_list.push(inst);
    }
}

use crate::battle::Battle;

impl Battle {
    /// `reverse_one` is the exact inverse: see the corresponding match arm there.
    #[inline]
    pub fn apply_one(&mut self, inst: &Instruction) {
        match inst {
            Instruction::Damage { pokemon, amount } => {
                let p = self.get_pokemon_mut(*pokemon);
                p.hp = p.hp.saturating_sub(*amount);
            }
            Instruction::Heal { pokemon, amount } => {
                let p = self.get_pokemon_mut(*pokemon);
                p.hp = (p.hp + amount).min(p.maxhp);
            }
            Instruction::SetHp { pokemon, new, .. } => {
                self.get_pokemon_mut(*pokemon).hp = *new;
            }

            Instruction::SetFainted {
                pokemon,
                new_fainted,
                ..
            } => {
                self.get_pokemon_mut(*pokemon).fainted = *new_fainted;
            }

            Instruction::SetBoosts { pokemon, new, .. } => {
                self.get_pokemon_mut(*pokemon).boosts = *new;
            }

            Instruction::SetStatus {
                pokemon,
                new_status,
                new_status_state,
                ..
            } => {
                let p = self.get_pokemon_mut(*pokemon);
                p.status = *new_status;
                p.status_state = new_status_state.clone();
            }

            Instruction::SetTypes { pokemon, new, .. } => {
                self.get_pokemon_mut(*pokemon).types = new.clone();
            }
            Instruction::SetAddedType { pokemon, new, .. } => {
                self.get_pokemon_mut(*pokemon).added_type = *new;
            }

            Instruction::SetAbility { pokemon, new, .. } => {
                self.get_pokemon_mut(*pokemon).ability = new.clone();
            }
            Instruction::SetAbilityStartFlag {
                pokemon, flag, new, ..
            } => {
                let p = self.get_pokemon_mut(*pokemon);
                match flag {
                    AbilityStartFlag::IntrepidSword => p.intrepid_sword_boosted = *new,
                    AbilityStartFlag::DauntlessShield => p.dauntless_shield_boosted = *new,
                }
            }
            Instruction::SetItem {
                pokemon,
                new_item,
                new_last_item,
                ..
            } => {
                let p = self.get_pokemon_mut(*pokemon);
                p.item = new_item.clone();
                p.last_item = new_last_item.clone();
            }
            Instruction::SetSpecies {
                pokemon,
                new_species,
                ..
            } => {
                if let Some(species) = self.dex.get_species(new_species).cloned() {
                    let p = self.get_pokemon_mut(*pokemon);
                    p.weighthg = if species.weighthg > 0.0 {
                        species.weighthg as u32
                    } else {
                        (species.weightkg * 10.0) as u32
                    };
                    p.species = species;
                }
            }

            Instruction::SetStats { pokemon, new, .. } => {
                self.get_pokemon_mut(*pokemon).stats = *new;
            }
            Instruction::SetSpeed { pokemon, new, .. } => {
                self.get_pokemon_mut(*pokemon).speed = *new;
            }

            Instruction::SetTerastallized { pokemon, new, .. } => {
                self.get_pokemon_mut(*pokemon).terastallized = *new;
            }
            Instruction::SetStellarBoostedTypes { pokemon, new, .. } => {
                // Scaffold: no-op until Stellar tera state is represented on Pokemon.
                let _ = (pokemon, new);
            }

            Instruction::SetTransformed { pokemon, new, .. } => {
                self.get_pokemon_mut(*pokemon).transformed = *new;
            }
            Instruction::SetIllusion { pokemon, new, .. } => {
                let _ = (pokemon, new);
            }
            Instruction::SetCanMegaEvo { pokemon, new, .. } => {
                self.get_pokemon_mut(*pokemon).can_mega_evo =
                    new.as_ref().map(|id| id.as_str().to_string());
            }

            Instruction::AddVolatile { pokemon, id, state } => {
                self.get_pokemon_mut(*pokemon)
                    .volatiles
                    .insert(id.clone(), state.clone());
            }
            Instruction::RemoveVolatile { pokemon, id, .. } => {
                self.get_pokemon_mut(*pokemon).volatiles.remove(id);
            }
            Instruction::ClearVolatiles { pokemon, .. } => {
                self.get_pokemon_mut(*pokemon).volatiles.clear();
            }
            Instruction::SetVolatileData {
                pokemon,
                volatile_id,
                key,
                new_val,
                ..
            } => {
                if let Some(vol) = self
                    .get_pokemon_mut(*pokemon)
                    .volatiles
                    .get_mut(volatile_id)
                {
                    match new_val {
                        Some(v) => {
                            vol.data_mut().insert(key.clone(), v.clone());
                        }
                        None => {
                            if let Some(map) = vol.data.as_deref_mut() {
                                map.remove(key);
                            }
                        }
                    }
                }
            }

            Instruction::SetSideCondition { side, id, new, .. } => {
                let sc = &mut self.sides[*side].side_conditions;
                match new {
                    Some(state) => {
                        sc.insert(id.clone(), state.clone());
                    }
                    None => {
                        sc.remove(id);
                    }
                }
            }
            Instruction::SetSlotCondition {
                side,
                slot,
                id,
                new,
                ..
            } => {
                let slot_cond = &mut self.sides[*side].slot_conditions[*slot];
                match new {
                    Some(state) => {
                        slot_cond.insert(id.clone(), state.clone());
                    }
                    None => {
                        slot_cond.remove(id);
                    }
                }
            }

            Instruction::SetWeather {
                new_weather,
                new_state,
                ..
            } => {
                self.field.weather = *new_weather;
                self.field.weather_state = new_state.clone();
            }
            Instruction::SetTerrain {
                new_terrain,
                new_state,
                ..
            } => {
                self.field.terrain = *new_terrain;
                self.field.terrain_state = new_state.clone();
            }
            Instruction::SetPseudoWeather { id, new, .. } => match new {
                Some(state) => {
                    self.field.pseudo_weather.insert(id.clone(), state.clone());
                }
                None => {
                    self.field.pseudo_weather.remove(id);
                }
            },

            Instruction::DeductPP {
                pokemon,
                move_index,
                amount,
            } => {
                let p = self.get_pokemon_mut(*pokemon);
                let slot = &mut p.move_slots[*move_index];
                slot.pp = slot.pp.saturating_sub(*amount as u32);
            }
            Instruction::SetMoveSlotDisabled {
                pokemon,
                move_index,
                new_disabled,
                new_source,
                ..
            } => {
                let p = self.get_pokemon_mut(*pokemon);
                let slot = &mut p.move_slots[*move_index];
                slot.disabled = *new_disabled;
                slot.disabled_source = new_source.clone();
            }
            Instruction::SetMoveSlotUsed {
                pokemon,
                move_index,
                new,
                ..
            } => {
                self.get_pokemon_mut(*pokemon).move_slots[*move_index].used = *new;
            }
            Instruction::SetMoveSlots {
                pokemon,
                new_move_slots,
                new_base_moves,
                ..
            } => {
                let p = self.get_pokemon_mut(*pokemon);
                p.move_slots = new_move_slots.clone();
                p.base_moves = new_base_moves.clone();
            }

            Instruction::SetActiveSlot {
                side,
                slot,
                old,
                new,
                set_switch_state,
                ..
            } => {
                if *set_switch_state && old != new {
                    if let Some(old_idx) = old {
                        self.sides[*side].pokemon[*old_idx].is_active = false;
                    }
                    if let Some(new_idx) = new {
                        let incoming = &mut self.sides[*side].pokemon[*new_idx];
                        incoming.is_active = true;
                        incoming.active_turn_started = self.turn;
                        incoming.active_move_actions = 0;
                        incoming.newly_switched = true;
                    }
                }
                self.sides[*side].set_active_slot(*slot, *new);
            }
            Instruction::SetFaintedCount { side, new, .. } => {
                self.sides[*side].fainted_count = *new;
            }
            Instruction::SetFaintedLastTurn { side, new, .. } => {
                self.sides[*side].fainted_last_turn = *new;
            }
            Instruction::SetFaintedThisTurn { side, new, .. } => {
                self.sides[*side].fainted_this_turn = *new;
            }

            Instruction::SetMoveThisTurnResult { pokemon, new, .. } => {
                self.get_pokemon_mut(*pokemon).move_this_turn_result = *new;
            }
            Instruction::SetMoveLastTurnResult { pokemon, new, .. } => {
                self.get_pokemon_mut(*pokemon).move_last_turn_result = *new;
            }
            Instruction::SetLastMove { pokemon, new, .. } => {
                self.get_pokemon_mut(*pokemon).last_move = new.clone();
            }
            Instruction::SetLastMoveTargetLoc { pokemon, new, .. } => {
                self.get_pokemon_mut(*pokemon).last_move_target_loc = *new;
            }
            Instruction::SetStatsRaisedThisTurn { pokemon, new, .. } => {
                self.get_pokemon_mut(*pokemon).stats_raised_this_turn = *new;
            }
            Instruction::SetStatsLoweredThisTurn { pokemon, new, .. } => {
                self.get_pokemon_mut(*pokemon).stats_lowered_this_turn = *new;
            }

            Instruction::SetTurn { new, .. } => {
                self.turn = *new;
            }
            Instruction::SetEnded { new, .. } => {
                self.ended = *new;
            }
            Instruction::SetWinner { new, .. } => {
                self.winner = *new;
            }
            Instruction::SetLastMoveUsed { new, .. } => {
                // Scaffold: Battle has no global `last_move_used`; per-turn data lives on Pokemon.
                let _ = new;
            }
        }
    }

    #[inline]
    pub fn reverse_one(&mut self, inst: &Instruction) {
        match inst {
            Instruction::Damage { pokemon, amount } => {
                let p = self.get_pokemon_mut(*pokemon);
                p.hp = (p.hp + amount).min(p.maxhp);
            }
            Instruction::Heal { pokemon, amount } => {
                let p = self.get_pokemon_mut(*pokemon);
                p.hp = p.hp.saturating_sub(*amount);
            }
            Instruction::SetHp { pokemon, old, .. } => {
                self.get_pokemon_mut(*pokemon).hp = *old;
            }

            Instruction::SetFainted {
                pokemon,
                old_fainted,
                old_boosts,
                ..
            } => {
                let p = self.get_pokemon_mut(*pokemon);
                p.fainted = *old_fainted;
                p.boosts = *old_boosts;
            }

            Instruction::SetBoosts { pokemon, old, .. } => {
                self.get_pokemon_mut(*pokemon).boosts = *old;
            }

            Instruction::SetStatus {
                pokemon,
                old_status,
                old_status_state,
                ..
            } => {
                let p = self.get_pokemon_mut(*pokemon);
                p.status = *old_status;
                p.status_state = old_status_state.clone();
            }

            Instruction::SetTypes { pokemon, old, .. } => {
                self.get_pokemon_mut(*pokemon).types = old.clone();
            }
            Instruction::SetAddedType { pokemon, old, .. } => {
                self.get_pokemon_mut(*pokemon).added_type = *old;
            }

            Instruction::SetAbility { pokemon, old, .. } => {
                self.get_pokemon_mut(*pokemon).ability = old.clone();
            }
            Instruction::SetAbilityStartFlag {
                pokemon, flag, old, ..
            } => {
                let p = self.get_pokemon_mut(*pokemon);
                match flag {
                    AbilityStartFlag::IntrepidSword => p.intrepid_sword_boosted = *old,
                    AbilityStartFlag::DauntlessShield => p.dauntless_shield_boosted = *old,
                }
            }
            Instruction::SetItem {
                pokemon,
                old_item,
                old_last_item,
                ..
            } => {
                let p = self.get_pokemon_mut(*pokemon);
                p.item = old_item.clone();
                p.last_item = old_last_item.clone();
            }
            Instruction::SetSpecies {
                pokemon,
                old_species,
                ..
            } => {
                if let Some(species) = self.dex.get_species(old_species).cloned() {
                    let p = self.get_pokemon_mut(*pokemon);
                    p.weighthg = if species.weighthg > 0.0 {
                        species.weighthg as u32
                    } else {
                        (species.weightkg * 10.0) as u32
                    };
                    p.species = species;
                }
            }

            Instruction::SetStats { pokemon, old, .. } => {
                self.get_pokemon_mut(*pokemon).stats = *old;
            }
            Instruction::SetSpeed { pokemon, old, .. } => {
                self.get_pokemon_mut(*pokemon).speed = *old;
            }

            Instruction::SetTerastallized { pokemon, old, .. } => {
                self.get_pokemon_mut(*pokemon).terastallized = *old;
            }
            Instruction::SetStellarBoostedTypes { pokemon, old, .. } => {
                let _ = (pokemon, old);
            }

            Instruction::SetTransformed { pokemon, old, .. } => {
                self.get_pokemon_mut(*pokemon).transformed = *old;
            }
            Instruction::SetIllusion { pokemon, old, .. } => {
                let _ = (pokemon, old);
            }
            Instruction::SetCanMegaEvo { pokemon, old, .. } => {
                self.get_pokemon_mut(*pokemon).can_mega_evo =
                    old.as_ref().map(|id| id.as_str().to_string());
            }

            Instruction::AddVolatile { pokemon, id, .. } => {
                self.get_pokemon_mut(*pokemon).volatiles.remove(id);
            }
            Instruction::RemoveVolatile { pokemon, id, state } => {
                self.get_pokemon_mut(*pokemon)
                    .volatiles
                    .insert(id.clone(), state.clone());
            }
            Instruction::ClearVolatiles { pokemon, old } => {
                self.get_pokemon_mut(*pokemon).volatiles = old.clone();
            }
            Instruction::SetVolatileData {
                pokemon,
                volatile_id,
                key,
                old_val,
                ..
            } => {
                if let Some(vol) = self
                    .get_pokemon_mut(*pokemon)
                    .volatiles
                    .get_mut(volatile_id)
                {
                    match old_val {
                        Some(v) => {
                            vol.data_mut().insert(key.clone(), v.clone());
                        }
                        None => {
                            if let Some(map) = vol.data.as_deref_mut() {
                                map.remove(key);
                            }
                        }
                    }
                }
            }

            Instruction::SetSideCondition { side, id, old, .. } => {
                let sc = &mut self.sides[*side].side_conditions;
                match old {
                    Some(state) => {
                        sc.insert(id.clone(), state.clone());
                    }
                    None => {
                        sc.remove(id);
                    }
                }
            }
            Instruction::SetSlotCondition {
                side,
                slot,
                id,
                old,
                ..
            } => {
                let slot_cond = &mut self.sides[*side].slot_conditions[*slot];
                match old {
                    Some(state) => {
                        slot_cond.insert(id.clone(), state.clone());
                    }
                    None => {
                        slot_cond.remove(id);
                    }
                }
            }

            Instruction::SetWeather {
                old_weather,
                old_state,
                ..
            } => {
                self.field.weather = *old_weather;
                self.field.weather_state = old_state.clone();
            }
            Instruction::SetTerrain {
                old_terrain,
                old_state,
                ..
            } => {
                self.field.terrain = *old_terrain;
                self.field.terrain_state = old_state.clone();
            }
            Instruction::SetPseudoWeather { id, old, .. } => match old {
                Some(state) => {
                    self.field.pseudo_weather.insert(id.clone(), state.clone());
                }
                None => {
                    self.field.pseudo_weather.remove(id);
                }
            },

            Instruction::DeductPP {
                pokemon,
                move_index,
                amount,
            } => {
                let p = self.get_pokemon_mut(*pokemon);
                let slot = &mut p.move_slots[*move_index];
                slot.pp += *amount as u32;
            }
            Instruction::SetMoveSlotDisabled {
                pokemon,
                move_index,
                old_disabled,
                old_source,
                ..
            } => {
                let p = self.get_pokemon_mut(*pokemon);
                let slot = &mut p.move_slots[*move_index];
                slot.disabled = *old_disabled;
                slot.disabled_source = old_source.clone();
            }
            Instruction::SetMoveSlotUsed {
                pokemon,
                move_index,
                old,
                ..
            } => {
                self.get_pokemon_mut(*pokemon).move_slots[*move_index].used = *old;
            }
            Instruction::SetMoveSlots {
                pokemon,
                old_move_slots,
                old_base_moves,
                ..
            } => {
                let p = self.get_pokemon_mut(*pokemon);
                p.move_slots = old_move_slots.clone();
                p.base_moves = old_base_moves.clone();
            }

            Instruction::SetActiveSlot {
                side,
                slot,
                old,
                new,
                old_outgoing_state,
                old_incoming_state,
                set_switch_state,
            } => {
                if *set_switch_state && old != new {
                    if let (Some(old_idx), Some(state)) = (old, old_outgoing_state) {
                        let outgoing = &mut self.sides[*side].pokemon[*old_idx];
                        outgoing.is_active = state.is_active;
                        outgoing.active_turn_started = state.active_turn_started;
                        outgoing.active_move_actions = state.active_move_actions;
                        outgoing.newly_switched = state.newly_switched;
                    }
                    if let (Some(new_idx), Some(state)) = (new, old_incoming_state) {
                        let incoming = &mut self.sides[*side].pokemon[*new_idx];
                        incoming.is_active = state.is_active;
                        incoming.active_turn_started = state.active_turn_started;
                        incoming.active_move_actions = state.active_move_actions;
                        incoming.newly_switched = state.newly_switched;
                    }
                }
                self.sides[*side].set_active_slot(*slot, *old);
            }
            Instruction::SetFaintedCount { side, old, .. } => {
                self.sides[*side].fainted_count = *old;
            }
            Instruction::SetFaintedLastTurn { side, old, .. } => {
                self.sides[*side].fainted_last_turn = *old;
            }
            Instruction::SetFaintedThisTurn { side, old, .. } => {
                self.sides[*side].fainted_this_turn = *old;
            }

            Instruction::SetMoveThisTurnResult { pokemon, old, .. } => {
                self.get_pokemon_mut(*pokemon).move_this_turn_result = *old;
            }
            Instruction::SetMoveLastTurnResult { pokemon, old, .. } => {
                self.get_pokemon_mut(*pokemon).move_last_turn_result = *old;
            }
            Instruction::SetLastMove { pokemon, old, .. } => {
                self.get_pokemon_mut(*pokemon).last_move = old.clone();
            }
            Instruction::SetLastMoveTargetLoc { pokemon, old, .. } => {
                self.get_pokemon_mut(*pokemon).last_move_target_loc = *old;
            }
            Instruction::SetStatsRaisedThisTurn { pokemon, old, .. } => {
                self.get_pokemon_mut(*pokemon).stats_raised_this_turn = *old;
            }
            Instruction::SetStatsLoweredThisTurn { pokemon, old, .. } => {
                self.get_pokemon_mut(*pokemon).stats_lowered_this_turn = *old;
            }

            Instruction::SetTurn { old, .. } => {
                self.turn = *old;
            }
            Instruction::SetEnded { old, .. } => {
                self.ended = *old;
            }
            Instruction::SetWinner { old, .. } => {
                self.winner = *old;
            }
            Instruction::SetLastMoveUsed { old, .. } => {
                let _ = old;
            }
        }
    }

    pub fn apply_instructions(&mut self, insts: &[Instruction]) {
        for inst in insts {
            self.apply_one(inst);
        }
    }

    /// Walks `insts` in reverse order, undoing each.
    pub fn reverse_instructions(&mut self, insts: &[Instruction]) {
        for inst in insts.iter().rev() {
            self.reverse_one(inst);
        }
    }
}
