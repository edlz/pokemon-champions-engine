use super::*;

pub(crate) fn move_fails_before_targeting_due_to_field(
    battle: &Battle,
    move_data: &MoveData,
) -> bool {
    matches!(move_data.id.as_str(), "steelroller") && battle.field.terrain == Terrain::None
}

pub(crate) fn pokemon_has_eaten_berry_for_belch(battle: &Battle, pokemon: &Pokemon) -> bool {
    battle
        .dex
        .get_item(&pokemon.last_item)
        .is_some_and(|item| item.is_berry)
}

pub(crate) fn move_fails_before_targeting_force_max(
    battle: &Battle,
    source: PokemonHandle,
    attacker: &Pokemon,
    move_data: &MoveData,
    config: &BranchConfig,
) -> bool {
    if move_fails_before_targeting_due_to_field(battle, move_data) {
        return true;
    }

    if !config.force_max_damage {
        if move_data.id.as_str() == "belch" && !pokemon_has_eaten_berry_for_belch(battle, attacker)
        {
            return true;
        }
        return false;
    }

    if attacker.has_volatile(&ID_FLINCH)
        || move_blocked_by_throat_chop(attacker, move_data)
        || attacker.has_volatile(&ID_CONFUSION)
        || attacker.status == crate::types::StatusCondition::Par
        || sleep_stays_asleep_before_move_force_max(attacker, move_data)
    {
        return true;
    }

    if move_data.id.as_str() == "belch" && !pokemon_has_eaten_berry_for_belch(battle, attacker) {
        return true;
    }

    if attacker.has_volatile(&ID_TAUNT) && move_data.category == crate::types::Category::Status {
        return true;
    }

    if move_blocked_by_heal_block(attacker, move_data) {
        return true;
    }

    if move_blocked_by_imprison(battle, source, &move_data.id) {
        return true;
    }

    if move_data.flags.cantusetwice
        && attacker
            .last_move
            .as_ref()
            .is_some_and(|last| last == &move_data.id)
    {
        return true;
    }

    false
}

fn sleep_stays_asleep_before_move_force_max(attacker: &Pokemon, move_data: &MoveData) -> bool {
    if move_data.sleep_usable || attacker.status != crate::types::StatusCondition::Slp {
        return false;
    }

    sleep_turns_after_before_move(attacker) > 0
}

pub(crate) fn stance_change_instructions_for_move_use(
    battle: &Battle,
    source: PokemonHandle,
    move_data: &MoveData,
) -> Vec<Instruction> {
    let attacker = battle.get_pokemon(source);
    if attacker.ability.as_str() != "stancechange"
        || move_data.category == Category::Status
        || !(attacker.species.id.as_str() == "aegislash"
            || attacker.species.name.contains("Shield"))
    {
        return Vec::new();
    }

    let blade_id = Id::new("aegislashblade");
    let Some(blade_species) = battle.dex.get_species(&blade_id) else {
        return Vec::new();
    };
    let new_stats = if battle.use_vanilla_stats {
        crate::stats::calc_all_stats_vanilla(
            &blade_species.base_stats,
            &attacker.set.evs,
            &attacker.set.ivs,
            attacker.set.nature,
            battle.vanilla_level,
        )
    } else {
        crate::stats::calc_all_stats(
            &blade_species.base_stats,
            &attacker.set.evs,
            attacker.set.nature,
            false,
        )
    };

    let mut instrs = Vec::new();
    let mut updated = attacker.stats;
    updated.atk = new_stats.atk;
    updated.def = new_stats.def;
    updated.spa = new_stats.spa;
    updated.spd = new_stats.spd;
    updated.spe = new_stats.spe;
    if updated != attacker.stats {
        instrs.push(Instruction::SetStats {
            pokemon: source,
            old: attacker.stats,
            new: updated,
        });
        if updated.spe != attacker.stats.spe {
            instrs.push(Instruction::SetSpeed {
                pokemon: source,
                old: attacker.stats.spe as u32,
                new: updated.spe as u32,
            });
        }
    }
    let blade_types: PokemonTypes = blade_species.types.iter().copied().collect();
    if attacker.terastallized.is_none() && attacker.types.as_slice() != blade_types.as_slice() {
        instrs.push(Instruction::SetTypes {
            pokemon: source,
            old: attacker.types.clone(),
            new: blade_types,
        });
    }
    instrs.push(Instruction::SetSpecies {
        pokemon: source,
        old_species: attacker.species.id.clone(),
        new_species: blade_id,
    });
    instrs
}

pub(crate) fn move_blocked_by_throat_chop(attacker: &Pokemon, move_data: &MoveData) -> bool {
    move_data.flags.sound && attacker.has_volatile(&ID_THROATCHOP)
}

pub(crate) fn move_blocked_by_heal_block(attacker: &Pokemon, move_data: &MoveData) -> bool {
    move_data.flags.heal && attacker.has_volatile(&ID_HEALBLOCK)
}

pub(crate) fn generate_heal_block_fail_outcome(
    battle: &Battle,
    source: PokemonHandle,
    move_data: &MoveData,
    percentage: f32,
    pre_move_cure: Option<Instruction>,
    pre_move_sleep_wake: Option<Instruction>,
    pre_move_destiny_bond_clear: Option<Instruction>,
) -> StateInstructions {
    let attacker = battle.get_pokemon(source);
    let mut fail = branch_with_percentage(percentage);
    append_pre_move_fail_updates(
        &mut fail,
        &pre_move_cure,
        &pre_move_sleep_wake,
        &pre_move_destiny_bond_clear,
    );
    append_move_pp_use_instructions(&mut fail, attacker, source, &move_data.id);
    append_pre_execution_failure(&mut fail, source, attacker);
    append_charge_consumption_after_electric_move(
        battle,
        source,
        &move_data.id,
        move_data,
        &mut fail,
    );
    fail
}

pub(crate) fn destiny_bond_clear_for_move_attempt(
    pokemon: &Pokemon,
    source: PokemonHandle,
) -> Option<Instruction> {
    pokemon
        .volatiles
        .get(&ID_DESTINYBOND)
        .cloned()
        .map(|state| Instruction::RemoveVolatile {
            pokemon: source,
            id: ID_DESTINYBOND.clone(),
            state,
        })
}

pub(crate) fn append_focus_punch_charge_if_selected(
    battle: &Battle,
    si: &mut StateInstructions,
    pokemon: PokemonHandle,
    move_id: &Id,
) {
    if move_id.as_str() != "focuspunch" {
        return;
    }
    if simulate_volatile_present_after(battle, si, pokemon, &ID_FOCUSPUNCH) {
        return;
    }
    let mut state = crate::effect::EffectState::new(ID_FOCUSPUNCH.clone());
    state.duration = Some(1);
    si.push(Instruction::AddVolatile {
        pokemon,
        id: ID_FOCUSPUNCH.clone(),
        state,
    });
}

pub(crate) fn append_focus_punch_lost_focus(
    battle: &Battle,
    si: &mut StateInstructions,
    pokemon: PokemonHandle,
) {
    let Some(state) = simulate_volatile_after(battle, si, pokemon, &ID_FOCUSPUNCH) else {
        return;
    };
    let old_val = state.get("lostFocus").cloned();
    if old_val
        .as_ref()
        .and_then(crate::effect::EffectValue::as_bool)
        == Some(true)
    {
        return;
    }
    si.push(Instruction::SetVolatileData {
        pokemon,
        volatile_id: ID_FOCUSPUNCH.clone(),
        key: "lostFocus".to_string(),
        old_val,
        new_val: Some(crate::effect::EffectValue::Bool(true)),
    });
}

pub(crate) fn append_steadfast_on_flinch(
    battle: &Battle,
    source: PokemonHandle,
    si: &mut StateInstructions,
) {
    if battle.get_pokemon(source).ability.as_str() != "steadfast" {
        return;
    }
    let boosts = crate::stats::BoostsTable {
        spe: 1,
        ..Default::default()
    };
    emit_boost_instruction(battle, source, source, &boosts, si);
}
