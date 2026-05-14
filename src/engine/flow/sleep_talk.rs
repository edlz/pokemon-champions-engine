use super::*;

pub(crate) fn sleep_talk_called_move_id(battle: &Battle, source: PokemonHandle) -> Option<Id> {
    let pokemon = battle.get_pokemon(source);
    if pokemon.status != crate::types::StatusCondition::Slp
        && pokemon.ability.as_str() != "comatose"
    {
        return None;
    }
    pokemon.move_slots.iter().find_map(|slot| {
        if slot.id.is_empty() {
            return None;
        }
        let move_data = move_data_for_slot(battle, slot)?;
        (!move_data.flags.nosleeptalk && !move_data.flags.charge).then(|| slot.id.clone())
    })
}

pub(crate) fn sleep_talk_sleep_prefix_or_fail(
    battle: &Battle,
    source: PokemonHandle,
    config: &BranchConfig,
) -> Result<Vec<Instruction>, StateInstructions> {
    let pokemon = battle.get_pokemon(source);
    if pokemon.status != crate::types::StatusCondition::Slp
        && pokemon.ability.as_str() != "comatose"
    {
        return Err(pre_execution_fail_branch(
            1.0, source, pokemon, &None, &None, &None,
        ));
    }

    if pokemon.status != crate::types::StatusCondition::Slp || !config.force_max_damage {
        return Ok(Vec::new());
    }

    match deterministic_sleep_before_move_update(source, pokemon) {
        PreMoveSleepUpdate::Wake(wake) => {
            let mut fail = branch_with_percentage(1.0);
            fail.push(wake);
            append_pre_execution_failure(&mut fail, source, pokemon);
            Err(fail)
        }
        PreMoveSleepUpdate::StayAsleep(sleep_tick) => Ok(vec![sleep_tick]),
    }
}

pub(crate) fn sleep_talk_pp_instructions(
    battle: &Battle,
    source: PokemonHandle,
) -> Vec<Instruction> {
    let pokemon = battle.get_pokemon(source);
    let mut pp_use = StateInstructions::new();
    append_move_pp_use_instructions(&mut pp_use, pokemon, source, &Id::new("sleeptalk"));
    pp_use.instruction_list
}

pub(crate) fn charge_sleep_talk_instead_of_called_move(
    battle: &Battle,
    source: PokemonHandle,
    called_move_id: &Id,
    outcomes: &mut [StateInstructions],
    insert_at: usize,
) {
    let pokemon = battle.get_pokemon(source);
    let called_move_index = pokemon
        .move_slots
        .iter()
        .position(|slot| slot.id == *called_move_id);
    let sleep_talk_pp = sleep_talk_pp_instructions(battle, source);

    if let Some(called_move_index) = called_move_index {
        for outcome in outcomes.iter_mut() {
            outcome.instruction_list.retain(|inst| {
                !matches!(
                    inst,
                    Instruction::DeductPP {
                        pokemon,
                        move_index,
                        ..
                    } | Instruction::SetMoveSlotUsed {
                        pokemon,
                        move_index,
                        ..
                    } if *pokemon == source && *move_index == called_move_index
                )
            });
        }
    }

    if !sleep_talk_pp.is_empty() {
        for outcome in outcomes.iter_mut() {
            insert_instruction_list_at(outcome, insert_at, &sleep_talk_pp);
        }
    }
}

pub(crate) fn generate_sleep_talk_called_before_move_fail_outcomes(
    battle: &Battle,
    source: PokemonHandle,
    config: &BranchConfig,
) -> Vec<StateInstructions> {
    let pokemon = battle.get_pokemon(source);
    let mut fail = match sleep_talk_sleep_prefix_or_fail(battle, source, config) {
        Ok(prefix) => {
            let mut fail = branch_with_prefix(1.0, &prefix);
            append_pre_execution_failure(&mut fail, source, pokemon);
            fail
        }
        Err(fail) => fail,
    };
    let insert_at = fail
        .instruction_list
        .len()
        .saturating_sub(usize::from(matches!(
            fail.instruction_list.last(),
            Some(Instruction::SetMoveThisTurnResult { .. })
        )));
    insert_instruction_list_at(
        &mut fail,
        insert_at,
        &sleep_talk_pp_instructions(battle, source),
    );
    vec![fail]
}

pub(crate) fn generate_sleep_talk_called_move_outcomes(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    called_move_id: &Id,
    config: &BranchConfig,
) -> Vec<StateInstructions> {
    let prefix = match sleep_talk_sleep_prefix_or_fail(battle, source, config) {
        Ok(prefix) => prefix,
        Err(fail) => {
            let mut outcomes = vec![fail];
            charge_sleep_talk_instead_of_called_move(
                battle,
                source,
                called_move_id,
                &mut outcomes,
                0,
            );
            return outcomes;
        }
    };
    let mut outcomes = generate_hit_outcomes_inner(
        battle,
        source,
        target,
        called_move_id,
        config,
        None,
        None,
        None,
        None,
        true,
        true,
        None,
    );
    let prefix_len = prefix.len();
    if !prefix.is_empty() {
        for outcome in outcomes.iter_mut() {
            prepend_instruction_slice(outcome, &prefix);
        }
    }
    charge_sleep_talk_instead_of_called_move(
        battle,
        source,
        called_move_id,
        &mut outcomes,
        prefix_len,
    );
    outcomes
}
