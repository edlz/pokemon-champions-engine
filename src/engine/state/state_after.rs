use super::*;

pub(crate) fn simulate_hp_after(
    battle: &Battle,
    branch: &StateInstructions,
    target: PokemonHandle,
) -> (u32, u32, bool) {
    simulate_hp_after_instructions(battle, &branch.instruction_list, target)
}

pub(crate) fn simulate_hp_after_instructions(
    battle: &Battle,
    instructions: &[Instruction],
    target: PokemonHandle,
) -> (u32, u32, bool) {
    let p = battle.get_pokemon(target);
    let mut hp = p.hp;
    let maxhp = p.maxhp;
    let mut fainted = p.fainted;
    for inst in instructions {
        match inst {
            Instruction::Damage { pokemon, amount } if *pokemon == target => {
                hp = hp.saturating_sub(*amount)
            }
            Instruction::Heal { pokemon, amount } if *pokemon == target => {
                hp = (hp + amount).min(maxhp)
            }
            Instruction::SetHp { pokemon, new, .. } if *pokemon == target => hp = *new,
            Instruction::SetFainted {
                pokemon,
                new_fainted,
                ..
            } if *pokemon == target => fainted = *new_fainted,
            _ => {}
        }
    }
    (hp, maxhp, fainted)
}

pub(crate) fn branch_has_direct_damage_to(
    branch: &StateInstructions,
    target: PokemonHandle,
) -> bool {
    branch.instruction_list.iter().any(|inst| {
        matches!(
            inst,
            Instruction::Damage { pokemon, .. } if *pokemon == target
        )
    })
}

pub(crate) fn battle_ended_after(battle: &Battle, si: &StateInstructions) -> bool {
    'outer: for (side_idx, side) in battle.sides.iter().enumerate() {
        for (pi, _pkmn) in side.pokemon.iter().enumerate() {
            let handle = PokemonHandle::new(side_idx, pi);
            let (hp, _, fainted) = simulate_hp_after(battle, si, handle);
            if !fainted && hp > 0 {
                continue 'outer;
            }
        }
        return true;
    }
    false
}

pub(crate) fn side_has_available_pokemon_after(
    battle: &Battle,
    si: &StateInstructions,
    side_idx: usize,
) -> bool {
    battle.sides[side_idx]
        .pokemon
        .iter()
        .enumerate()
        .any(|(pi, _)| {
            let handle = PokemonHandle::new(side_idx, pi);
            let (hp, _, fainted) = simulate_hp_after(battle, si, handle);
            !fainted && hp > 0
        })
}

pub(crate) fn simulate_weather_after(
    battle: &Battle,
    branch: &StateInstructions,
) -> (Weather, crate::effect::EffectState) {
    // Walk once for the LAST SetWeather, then clone exactly that
    // EffectState — avoids cloning intermediate non-winning states.
    let mut last_match: Option<(Weather, &crate::effect::EffectState)> = None;
    for inst in &branch.instruction_list {
        if let Instruction::SetWeather {
            new_weather,
            new_state,
            ..
        } = inst
        {
            last_match = Some((*new_weather, new_state));
        }
    }
    match last_match {
        Some((w, s)) => (w, s.clone()),
        None => (battle.field.weather, battle.field.weather_state.clone()),
    }
}

/// Like `simulate_weather_after` but skips the `EffectState` clone.
pub(crate) fn simulate_weather_kind_after(battle: &Battle, branch: &StateInstructions) -> Weather {
    let mut weather = battle.field.weather;
    for inst in &branch.instruction_list {
        if let Instruction::SetWeather { new_weather, .. } = inst {
            weather = *new_weather;
        }
    }
    weather
}

pub(crate) fn simulate_terrain_after(
    battle: &Battle,
    branch: &StateInstructions,
) -> (Terrain, crate::effect::EffectState) {
    let mut last_match: Option<(Terrain, &crate::effect::EffectState)> = None;
    for inst in &branch.instruction_list {
        if let Instruction::SetTerrain {
            new_terrain,
            new_state,
            ..
        } = inst
        {
            last_match = Some((*new_terrain, new_state));
        }
    }
    match last_match {
        Some((t, s)) => (t, s.clone()),
        None => (battle.field.terrain, battle.field.terrain_state.clone()),
    }
}

/// Like `simulate_terrain_after` but skips the `EffectState` clone.
pub(crate) fn simulate_terrain_kind_after(battle: &Battle, branch: &StateInstructions) -> Terrain {
    let mut terrain = battle.field.terrain;
    for inst in &branch.instruction_list {
        if let Instruction::SetTerrain { new_terrain, .. } = inst {
            terrain = *new_terrain;
        }
    }
    terrain
}

pub(crate) fn simulate_item_after<'a>(
    battle: &'a Battle,
    branch: &'a StateInstructions,
    target: PokemonHandle,
) -> (&'a Id, &'a Id) {
    let mut item_ref: Option<&'a Id> = None;
    let mut last_item_ref: Option<&'a Id> = None;
    for inst in &branch.instruction_list {
        if let Instruction::SetItem {
            pokemon,
            new_item,
            new_last_item,
            ..
        } = inst
        {
            if *pokemon == target {
                item_ref = Some(new_item);
                last_item_ref = Some(new_last_item);
            }
        }
    }
    let p = battle.get_pokemon(target);
    (
        item_ref.unwrap_or(&p.item),
        last_item_ref.unwrap_or(&p.last_item),
    )
}

pub(crate) fn simulate_last_move_after(
    battle: &Battle,
    branch: &StateInstructions,
    target: PokemonHandle,
) -> Option<Id> {
    let mut last_move = battle.get_pokemon(target).last_move.clone();
    for inst in &branch.instruction_list {
        if let Instruction::SetLastMove { pokemon, new, .. } = inst {
            if *pokemon == target {
                last_move = new.clone();
            }
        }
    }
    last_move
}

pub(crate) fn simulate_move_slots_after(
    battle: &Battle,
    branch: &StateInstructions,
    target: PokemonHandle,
) -> (Vec<MoveSlot>, Vec<Id>) {
    let pokemon = battle.get_pokemon(target);
    let mut move_slots = pokemon.move_slots.clone();
    let mut base_moves = pokemon.base_moves.clone();

    for inst in &branch.instruction_list {
        match inst {
            Instruction::DeductPP {
                pokemon,
                move_index,
                amount,
            } if *pokemon == target => {
                if let Some(slot) = move_slots.get_mut(*move_index) {
                    slot.pp = slot.pp.saturating_sub(u32::from(*amount));
                }
            }
            Instruction::SetMoveSlotDisabled {
                pokemon,
                move_index,
                new_disabled,
                new_source,
                ..
            } if *pokemon == target => {
                if let Some(slot) = move_slots.get_mut(*move_index) {
                    slot.disabled = *new_disabled;
                    slot.disabled_source = new_source.clone();
                }
            }
            Instruction::SetMoveSlotUsed {
                pokemon,
                move_index,
                new,
                ..
            } if *pokemon == target => {
                if let Some(slot) = move_slots.get_mut(*move_index) {
                    slot.used = *new;
                }
            }
            Instruction::SetMoveSlots {
                pokemon,
                new_move_slots,
                new_base_moves,
                ..
            } if *pokemon == target => {
                move_slots = new_move_slots.clone();
                base_moves = new_base_moves.clone();
            }
            _ => {}
        }
    }

    (move_slots, base_moves)
}

pub(crate) fn simulate_types_after(
    battle: &Battle,
    branch: &StateInstructions,
    target: PokemonHandle,
) -> PokemonTypes {
    let mut types = battle.get_pokemon(target).types.clone();
    for inst in &branch.instruction_list {
        if let Instruction::SetTypes { pokemon, new, .. } = inst {
            if *pokemon == target {
                types = new.clone();
            }
        }
    }
    types
}

pub(crate) fn simulate_stats_after(
    battle: &Battle,
    branch: &StateInstructions,
    target: PokemonHandle,
) -> StatsTable {
    let mut stats = battle.get_pokemon(target).stats;
    for inst in &branch.instruction_list {
        if let Instruction::SetStats { pokemon, new, .. } = inst {
            if *pokemon == target {
                stats = *new;
            }
        }
    }
    stats
}

pub(crate) fn simulate_speed_after(
    battle: &Battle,
    branch: &StateInstructions,
    target: PokemonHandle,
) -> u32 {
    let mut speed = battle.get_pokemon(target).speed;
    for inst in &branch.instruction_list {
        if let Instruction::SetSpeed { pokemon, new, .. } = inst {
            if *pokemon == target {
                speed = *new;
            }
        }
    }
    speed
}

pub(crate) fn calculated_stats_for_species(
    battle: &Battle,
    pokemon: &Pokemon,
    species: &crate::dex::species::SpeciesData,
) -> StatsTable {
    if battle.use_vanilla_stats {
        crate::stats::calc_all_stats_vanilla(
            &species.base_stats,
            &pokemon.set.evs,
            &pokemon.set.ivs,
            pokemon.set.nature,
            pokemon.level,
        )
    } else {
        crate::stats::calc_all_stats(
            &species.base_stats,
            &pokemon.set.evs,
            pokemon.set.nature,
            false,
        )
    }
}

pub(crate) fn simulate_species_after(
    battle: &Battle,
    branch: &StateInstructions,
    target: PokemonHandle,
) -> Id {
    let mut species = battle.get_pokemon(target).species.id.clone();
    for inst in &branch.instruction_list {
        if let Instruction::SetSpecies {
            pokemon,
            new_species,
            ..
        } = inst
        {
            if *pokemon == target {
                species = new_species.clone();
            }
        }
    }
    species
}

pub(crate) fn simulate_added_type_after(
    battle: &Battle,
    branch: &StateInstructions,
    target: PokemonHandle,
) -> Option<PokemonType> {
    let mut added_type = battle.get_pokemon(target).added_type;
    for inst in &branch.instruction_list {
        if let Instruction::SetAddedType { pokemon, new, .. } = inst {
            if *pokemon == target {
                added_type = *new;
            }
        }
    }
    added_type
}

pub(crate) fn simulate_status_after(
    battle: &Battle,
    branch: &StateInstructions,
    target: PokemonHandle,
) -> (crate::types::StatusCondition, crate::effect::EffectState) {
    // Walk once for the LAST SetStatus on `target`, then clone exactly
    // one EffectState (the one that wins). Avoids cloning intermediate
    // non-winning states.
    let p = battle.get_pokemon(target);
    let mut last_match: Option<(crate::types::StatusCondition, &crate::effect::EffectState)> = None;
    for inst in &branch.instruction_list {
        if let Instruction::SetStatus {
            pokemon,
            new_status,
            new_status_state,
            ..
        } = inst
        {
            if *pokemon == target {
                last_match = Some((*new_status, new_status_state));
            }
        }
    }
    match last_match {
        Some((status, state_ref)) => (status, state_ref.clone()),
        None => (p.status, p.status_state.clone()),
    }
}

/// Like `simulate_status_after` but skips the `EffectState` clone.
pub(crate) fn simulate_status_kind_after(
    battle: &Battle,
    branch: &StateInstructions,
    target: PokemonHandle,
) -> crate::types::StatusCondition {
    let mut status = battle.get_pokemon(target).status;
    for inst in &branch.instruction_list {
        if let Instruction::SetStatus {
            pokemon, new_status, ..
        } = inst
        {
            if *pokemon == target {
                status = *new_status;
            }
        }
    }
    status
}

pub(crate) fn simulate_boosts_after(
    battle: &Battle,
    branch: &StateInstructions,
    target: PokemonHandle,
) -> crate::stats::BoostsTable {
    let mut boosts = battle.get_pokemon(target).boosts;
    for inst in &branch.instruction_list {
        if let Instruction::SetBoosts { pokemon, new, .. } = inst {
            if *pokemon == target {
                boosts = *new;
            }
        }
    }
    boosts
}

pub(crate) fn simulate_stats_lowered_this_turn_after(
    battle: &Battle,
    branch: &StateInstructions,
    target: PokemonHandle,
) -> bool {
    let mut lowered = battle.get_pokemon(target).stats_lowered_this_turn;
    for inst in &branch.instruction_list {
        if let Instruction::SetStatsLoweredThisTurn { pokemon, new, .. } = inst {
            if *pokemon == target {
                lowered = *new;
            }
        }
    }
    lowered
}

pub(crate) fn simulate_stats_raised_this_turn_after(
    battle: &Battle,
    branch: &StateInstructions,
    target: PokemonHandle,
) -> bool {
    let mut raised = battle.get_pokemon(target).stats_raised_this_turn;
    for inst in &branch.instruction_list {
        if let Instruction::SetStatsRaisedThisTurn { pokemon, new, .. } = inst {
            if *pokemon == target {
                raised = *new;
            }
        }
    }
    raised
}

pub(crate) fn simulate_volatile_after(
    battle: &Battle,
    branch: &StateInstructions,
    target: PokemonHandle,
    id: &Id,
) -> Option<crate::effect::EffectState> {
    let mut last_relevant: Option<&Instruction> = None;
    for inst in &branch.instruction_list {
        match inst {
            Instruction::AddVolatile {
                pokemon, id: vid, ..
            } if *pokemon == target && vid == id => {
                last_relevant = Some(inst);
            }
            Instruction::RemoveVolatile {
                pokemon, id: vid, ..
            } if *pokemon == target && vid == id => {
                last_relevant = Some(inst);
            }
            Instruction::ClearVolatiles { pokemon, .. } if *pokemon == target => {
                last_relevant = Some(inst);
            }
            _ => {}
        }
    }
    match last_relevant {
        Some(Instruction::AddVolatile { state: s, .. }) => Some(s.clone()),
        Some(Instruction::RemoveVolatile { .. }) | Some(Instruction::ClearVolatiles { .. }) => None,
        _ => battle.get_pokemon(target).get_volatile(id).cloned(),
    }
}

/// Like `simulate_volatile_after` but skips the `EffectState` clone.
pub(crate) fn simulate_volatile_present_after(
    battle: &Battle,
    branch: &StateInstructions,
    target: PokemonHandle,
    id: &Id,
) -> bool {
    let mut present = battle.get_pokemon(target).has_volatile(id);
    for inst in &branch.instruction_list {
        match inst {
            Instruction::AddVolatile {
                pokemon, id: vid, ..
            } if *pokemon == target && vid == id => present = true,
            Instruction::RemoveVolatile {
                pokemon, id: vid, ..
            } if *pokemon == target && vid == id => present = false,
            Instruction::ClearVolatiles { pokemon, .. } if *pokemon == target => present = false,
            _ => {}
        }
    }
    present
}

/// Push a RemoveVolatile instruction with the cloned state if the
/// volatile is present on `target` after walking `si`; no-op otherwise.
pub(crate) fn push_remove_volatile_if_present(
    battle: &Battle,
    si: &mut StateInstructions,
    target: PokemonHandle,
    id: Id,
) {
    if let Some(state) = simulate_volatile_after(battle, si, target, &id) {
        si.push(Instruction::RemoveVolatile {
            pokemon: target,
            id,
            state,
        });
    }
}

pub(crate) fn simulate_side_condition_after(
    battle: &Battle,
    branch: &StateInstructions,
    side: usize,
    id: &Id,
) -> Option<crate::effect::EffectState> {
    let mut state = battle.sides[side].side_conditions.get(id).cloned();
    for inst in &branch.instruction_list {
        if let Instruction::SetSideCondition {
            side: inst_side,
            id: inst_id,
            new,
            ..
        } = inst
        {
            if *inst_side == side && inst_id == id {
                state = new.clone();
            }
        }
    }
    state
}

pub(crate) fn simulate_volatiles_after(
    battle: &Battle,
    branch: &StateInstructions,
    target: PokemonHandle,
) -> rustc_hash::FxHashMap<Id, crate::effect::EffectState> {
    let mut states = battle.get_pokemon(target).volatiles.clone();
    for inst in &branch.instruction_list {
        match inst {
            Instruction::AddVolatile { pokemon, id, state } if *pokemon == target => {
                states.insert(id.clone(), state.clone());
            }
            Instruction::RemoveVolatile { pokemon, id, .. } if *pokemon == target => {
                states.remove(id);
            }
            Instruction::ClearVolatiles { pokemon, .. } if *pokemon == target => {
                states.clear();
            }
            _ => {}
        }
    }
    states
}

pub(crate) fn simulate_pseudo_weather_after(
    battle: &Battle,
    branch: &StateInstructions,
    id: &Id,
) -> Option<crate::effect::EffectState> {
    let mut state = battle.field.pseudo_weather.get(id).cloned();
    for inst in &branch.instruction_list {
        if let Instruction::SetPseudoWeather {
            id: pseudo_id, new, ..
        } = inst
        {
            if pseudo_id == id {
                state = new.clone();
            }
        }
    }
    state
}

/// Like `simulate_pseudo_weather_after` but skips the `EffectState` clone.
pub(crate) fn simulate_pseudo_weather_present_after(
    battle: &Battle,
    branch: &StateInstructions,
    id: &Id,
) -> bool {
    let mut present = battle.field.pseudo_weather.contains_key(id);
    for inst in &branch.instruction_list {
        if let Instruction::SetPseudoWeather {
            id: pseudo_id, new, ..
        } = inst
        {
            if pseudo_id == id {
                present = new.is_some();
            }
        }
    }
    present
}
