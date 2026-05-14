use super::*;

pub(crate) enum PreMoveSleepUpdate {
    Wake(Instruction),
    StayAsleep(Instruction),
}

pub(crate) fn sleep_turns_after_before_move(pokemon: &Pokemon) -> i64 {
    let raw_time = pokemon
        .status_state
        .get("time")
        .and_then(|v| v.as_int())
        .unwrap_or(2);
    let decrement = if pokemon.ability.as_str() == "earlybird" {
        2
    } else {
        1
    };
    raw_time - decrement
}

/// Posterior wake-on-this-attempt probability is `1 / time` (uniform
/// startTime ∈ {2,3,4}, time decrements per attempt). Early Bird halves
/// the effective remaining sleep.
pub(crate) fn sleep_wake_probability(pokemon: &Pokemon) -> f32 {
    let raw_time = pokemon
        .status_state
        .get("time")
        .and_then(|v| v.as_int())
        .unwrap_or(2)
        .max(1);
    if pokemon.ability.as_str() == "earlybird" {
        let halved = ((raw_time + 1) / 2).max(1);
        1.0 / halved as f32
    } else {
        1.0 / raw_time as f32
    }
}

pub(crate) fn sleep_stay_asleep_decrement(
    source: PokemonHandle,
    pokemon: &Pokemon,
) -> Instruction {
    let raw_time = pokemon
        .status_state
        .get("time")
        .and_then(|v| v.as_int())
        .unwrap_or(2);
    let decrement = if pokemon.ability.as_str() == "earlybird" {
        2
    } else {
        1
    };
    let new_time = (raw_time - decrement).max(1);
    let mut new_state = pokemon.status_state.clone();
    new_state.data_mut().insert(
        "time".to_string(),
        crate::effect::EffectValue::Int(new_time),
    );
    Instruction::SetStatus {
        pokemon: source,
        old_status: crate::types::StatusCondition::Slp,
        new_status: crate::types::StatusCondition::Slp,
        old_status_state: pokemon.status_state.clone(),
        new_status_state: new_state,
    }
}


pub(crate) fn deterministic_sleep_before_move_update(
    source: PokemonHandle,
    pokemon: &Pokemon,
) -> PreMoveSleepUpdate {
    let new_time = sleep_turns_after_before_move(pokemon);
    if new_time <= 0 {
        return PreMoveSleepUpdate::Wake(Instruction::SetStatus {
            pokemon: source,
            old_status: crate::types::StatusCondition::Slp,
            new_status: crate::types::StatusCondition::None,
            old_status_state: pokemon.status_state.clone(),
            new_status_state: crate::effect::EffectState::default(),
        });
    }

    let mut new_state = pokemon.status_state.clone();
    new_state.data_mut().insert(
        "time".to_string(),
        crate::effect::EffectValue::Int(new_time),
    );
    PreMoveSleepUpdate::StayAsleep(Instruction::SetStatus {
        pokemon: source,
        old_status: crate::types::StatusCondition::Slp,
        new_status: crate::types::StatusCondition::Slp,
        old_status_state: pokemon.status_state.clone(),
        new_status_state: new_state,
    })
}

pub(crate) fn freeze_cure_instruction(source: PokemonHandle, pokemon: &Pokemon) -> Instruction {
    Instruction::SetStatus {
        pokemon: source,
        old_status: crate::types::StatusCondition::Frz,
        new_status: crate::types::StatusCondition::None,
        old_status_state: pokemon.status_state.clone(),
        new_status_state: crate::effect::EffectState::default(),
    }
}

pub(crate) fn append_pre_execution_failure(
    si: &mut StateInstructions,
    source: PokemonHandle,
    pokemon: &Pokemon,
) {
    if pokemon.move_this_turn_result != Some(false) {
        si.push(Instruction::SetMoveThisTurnResult {
            pokemon: source,
            old: pokemon.move_this_turn_result,
            new: Some(false),
        });
    }
}

pub(crate) fn append_pre_move_status_updates(
    si: &mut StateInstructions,
    pre_move_cure: &Option<Instruction>,
    pre_move_sleep_wake: &Option<Instruction>,
) {
    append_optional_instruction(si, pre_move_cure);
    append_optional_instruction(si, pre_move_sleep_wake);
}

pub(crate) fn append_pre_move_fail_updates(
    si: &mut StateInstructions,
    pre_move_cure: &Option<Instruction>,
    pre_move_sleep_wake: &Option<Instruction>,
    destiny_bond_clear: &Option<Instruction>,
) {
    append_pre_move_status_updates(si, pre_move_cure, pre_move_sleep_wake);
    append_optional_instruction(si, destiny_bond_clear);
}

pub(crate) fn pre_execution_fail_branch(
    percentage: f32,
    source: PokemonHandle,
    attacker: &Pokemon,
    pre_move_cure: &Option<Instruction>,
    pre_move_sleep_wake: &Option<Instruction>,
    destiny_bond_clear: &Option<Instruction>,
) -> StateInstructions {
    let mut fail = branch_with_percentage(percentage);
    append_pre_move_fail_updates(
        &mut fail,
        pre_move_cure,
        pre_move_sleep_wake,
        destiny_bond_clear,
    );
    append_pre_execution_failure(&mut fail, source, attacker);
    fail
}

pub(crate) fn push_pre_execution_fail_branch(
    out: &mut Vec<StateInstructions>,
    percentage: f32,
    source: PokemonHandle,
    attacker: &Pokemon,
    pre_move_cure: &Option<Instruction>,
    pre_move_sleep_wake: &Option<Instruction>,
    destiny_bond_clear: &Option<Instruction>,
) {
    out.push(pre_execution_fail_branch(
        percentage,
        source,
        attacker,
        pre_move_cure,
        pre_move_sleep_wake,
        destiny_bond_clear,
    ));
}

pub(crate) fn pre_execution_fail_branch_with_prefix(
    percentage: f32,
    source: PokemonHandle,
    attacker: &Pokemon,
    prefix_instructions: &[Instruction],
    destiny_bond_clear: &Option<Instruction>,
) -> StateInstructions {
    let mut fail = branch_with_prefix(percentage, prefix_instructions);
    append_optional_instruction(&mut fail, destiny_bond_clear);
    append_pre_execution_failure(&mut fail, source, attacker);
    fail
}

pub(crate) fn branch_with_pre_move_status_updates(
    percentage: f32,
    pre_move_cure: &Option<Instruction>,
    pre_move_sleep_wake: &Option<Instruction>,
) -> StateInstructions {
    let mut branch = branch_with_percentage(percentage);
    append_pre_move_status_updates(&mut branch, pre_move_cure, pre_move_sleep_wake);
    branch
}

pub(crate) fn append_stance_change_instructions(
    branch: &mut StateInstructions,
    instructions: &[Instruction],
) {
    for instruction in instructions {
        branch.push(instruction.clone());
    }
}

pub(crate) fn branch_with_stance_change(
    percentage: f32,
    stance_change_instructions: &[Instruction],
) -> StateInstructions {
    let mut branch = branch_with_percentage(percentage);
    append_stance_change_instructions(&mut branch, stance_change_instructions);
    branch
}

pub(crate) fn append_charge_consumption_if_not_spread(
    battle: &Battle,
    source: PokemonHandle,
    move_id: &Id,
    move_data: &MoveData,
    spread_modifier: Option<(u64, u64)>,
    branch: &mut StateInstructions,
) {
    if spread_modifier.is_none() {
        append_charge_consumption_after_electric_move(battle, source, move_id, move_data, branch);
    }
}

pub(crate) fn append_charge_consumption_to_branches_if_not_spread(
    battle: &Battle,
    source: PokemonHandle,
    move_id: &Id,
    move_data: &MoveData,
    spread_modifier: Option<(u64, u64)>,
    branches: &mut [StateInstructions],
) {
    if spread_modifier.is_none() {
        for branch in branches {
            append_charge_consumption_after_electric_move(
                battle, source, move_id, move_data, branch,
            );
        }
    }
}

pub(crate) fn append_charge_consumption_after_electric_move(
    battle: &Battle,
    source: PokemonHandle,
    move_id: &Id,
    move_data: &MoveData,
    branch: &mut StateInstructions,
) {
    let attacker = battle.get_pokemon(source);
    if !attacker.has_volatile(&ID_CHARGE) {
        return;
    }
    if move_id.as_str() == "charge" {
        return;
    }
    let (ability_move_type, _) = override_move_type(attacker, move_data);
    let effective_type =
        move_specific_type_override(move_id.as_str(), ability_move_type, battle, attacker);
    if effective_type != PokemonType::Electric {
        return;
    }
    if let Some(old_state) = simulate_volatile_after(battle, branch, source, &ID_CHARGE) {
        branch.push(Instruction::RemoveVolatile {
            pokemon: source,
            id: ID_CHARGE.clone(),
            state: old_state,
        });
    }
}
