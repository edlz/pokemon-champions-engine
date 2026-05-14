//! Mega Evolution apply/revert. Byte-equal round-trip via the snapshot
//! is required for MCTS's apply/reverse search loop. Cascading switch-in
//! ability instructions ride through `StateInstructions`; only the
//! direct species/stats/ability/flags transition is snapshotted here.

use super::*;
use crate::dex::species::SpeciesData;
use crate::stats::{calc_all_stats, calc_all_stats_vanilla, StatsTable};
use crate::types::{PokemonType, PokemonTypes};

/// Snapshot of fields mutated directly by `apply_mega_evolution`.
/// Cascading switch-in ability instructions are captured separately.
pub struct MegaSnapshot {
    side_idx: usize,
    pokemon_idx: usize,
    pre_species: SpeciesData,
    pre_stats: StatsTable,
    pre_ability: Id,
    pre_types: PokemonTypes,
    pre_added_type: Option<PokemonType>,
    pre_maxhp: u32,
    pre_hp: u32,
    pre_weighthg: u32,
    pre_can_mega_evo: Option<String>,
    pre_speed: u32,
    pre_side_mechanic_used: bool,
    /// Switch-in ability instructions applied AFTER the direct
    /// mutations. Reversed LIFO during revert.
    cascade_instructions: Vec<Instruction>,
}

/// Apply mega evolution at the given side/slot. Errors when the active
/// is missing/fainted, lacks `can_mega_evo`, or the side has already
/// used its once-per-battle mechanic.
pub fn apply_mega_evolution(
    battle: &mut Battle,
    side_idx: usize,
    slot_idx: usize,
) -> Result<MegaSnapshot, String> {
    if side_idx >= battle.sides.len() {
        return Err(format!("invalid side index {side_idx}"));
    }
    if battle.sides[side_idx].mechanic_used {
        return Err(format!("side {side_idx} already used its mechanic this battle"));
    }
    let active_idx = match battle.sides[side_idx].active.get(slot_idx).copied().flatten() {
        Some(i) => i,
        None => return Err(format!("side {side_idx} slot {slot_idx} has no active")),
    };
    let handle = PokemonHandle::new(side_idx, active_idx);
    let pokemon = battle.get_pokemon(handle);
    if pokemon.fainted {
        return Err("can't mega evolve a fainted pokemon".to_string());
    }
    let mega_name = match pokemon.can_mega_evo.clone() {
        Some(n) => n,
        None => return Err("pokemon has no mega forme available".to_string()),
    };
    let mega_species_id = Id::new(&mega_name);
    let mega_species = battle
        .dex
        .get_species(&mega_species_id)
        .cloned()
        .ok_or_else(|| format!("unknown mega species {mega_name}"))?;
    let mega_ability_id = Id::new(&mega_species.abilities.slot_0);

    let pre_species = pokemon.species.clone();
    let pre_stats = pokemon.stats;
    let pre_ability = pokemon.ability.clone();
    let pre_types = pokemon.types.clone();
    let pre_added_type = pokemon.added_type;
    let pre_maxhp = pokemon.maxhp;
    let pre_hp = pokemon.hp;
    let pre_weighthg = pokemon.weighthg;
    let pre_can_mega_evo = pokemon.can_mega_evo.clone();
    let pre_speed = pokemon.speed;
    let pre_side_mechanic_used = battle.sides[side_idx].mechanic_used;

    let new_stats = if battle.use_vanilla_stats {
        calc_all_stats_vanilla(
            &mega_species.base_stats,
            &pokemon.set.evs,
            &pokemon.set.ivs,
            pokemon.set.nature,
            battle.vanilla_level,
        )
    } else {
        calc_all_stats(
            &mega_species.base_stats,
            &pokemon.set.evs,
            pokemon.set.nature,
            false,
        )
    };
    let new_weighthg = if mega_species.weighthg > 0.0 {
        mega_species.weighthg as u32
    } else {
        (mega_species.weightkg * 10.0) as u32
    };
    let new_types: PokemonTypes = mega_species.types.iter().copied().collect();
    let new_maxhp = new_stats.hp as u32;

    let pokemon_mut = battle.get_pokemon_mut(handle);
    pokemon_mut.species = mega_species;
    pokemon_mut.weighthg = new_weighthg;
    pokemon_mut.ability = mega_ability_id;
    pokemon_mut.can_mega_evo = None;
    pokemon_mut.types = new_types;
    pokemon_mut.added_type = None;
    pokemon_mut.stats = new_stats;
    pokemon_mut.speed = new_stats.spe as u32;
    pokemon_mut.maxhp = new_maxhp;
    pokemon_mut.hp = pokemon_mut.hp.min(new_maxhp);
    battle.sides[side_idx].mechanic_used = true;

    let incoming = battle.sides[side_idx].pokemon[active_idx].clone();
    let mut si = StateInstructions::new();
    crate::engine::flow::switch_helpers::apply_switch_in_ability(
        battle,
        side_idx,
        handle,
        &incoming,
        &mut si,
    );
    crate::engine::effects::item_triggers::apply_boost_and_volatile_item_triggers(
        battle, &mut si, None,
    );
    crate::engine::effects::item_triggers::apply_update_item_triggers(battle, &mut si);
    crate::engine::effects::item_triggers::apply_unburden_item_trigger(battle, &mut si);
    battle.apply_instructions(&si.instruction_list);
    let cascade_instructions = si.instruction_list;

    Ok(MegaSnapshot {
        side_idx,
        pokemon_idx: active_idx,
        pre_species,
        pre_stats,
        pre_ability,
        pre_types,
        pre_added_type,
        pre_maxhp,
        pre_hp,
        pre_weighthg,
        pre_can_mega_evo,
        pre_speed,
        pre_side_mechanic_used,
        cascade_instructions,
    })
}

/// Restore battle to its pre-`apply_mega_evolution` state.
pub fn revert_mega_evolution(battle: &mut Battle, snapshot: MegaSnapshot) {
    // Reverse cascading instructions first (LIFO) so direct mutations
    // are restored against the state those instructions saw.
    battle.reverse_instructions(&snapshot.cascade_instructions);

    let pokemon = &mut battle.sides[snapshot.side_idx].pokemon[snapshot.pokemon_idx];
    pokemon.species = snapshot.pre_species;
    pokemon.stats = snapshot.pre_stats;
    pokemon.ability = snapshot.pre_ability;
    pokemon.types = snapshot.pre_types;
    pokemon.added_type = snapshot.pre_added_type;
    pokemon.maxhp = snapshot.pre_maxhp;
    pokemon.hp = snapshot.pre_hp;
    pokemon.weighthg = snapshot.pre_weighthg;
    pokemon.can_mega_evo = snapshot.pre_can_mega_evo;
    pokemon.speed = snapshot.pre_speed;
    battle.sides[snapshot.side_idx].mechanic_used = snapshot.pre_side_mechanic_used;
}
