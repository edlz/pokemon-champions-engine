use super::*;

pub(crate) fn generate_no_target_fail_outcome(
    battle: &Battle,
    source: PokemonHandle,
    move_data: &MoveData,
    target_loc: i8,
) -> StateInstructions {
    let pokemon = battle.get_pokemon(source);
    let stance_change_instrs = stance_change_instructions_for_move_use(battle, source, move_data);
    let mut si = branch_with_stance_change(1.0, &stance_change_instrs);
    append_move_pp_use_instructions(&mut si, pokemon, source, &move_data.id);
    if pokemon.move_this_turn_result != Some(false) {
        si.push(Instruction::SetMoveThisTurnResult {
            pokemon: source,
            old: pokemon.move_this_turn_result,
            new: Some(false),
        });
    }
    if pokemon.last_move.as_ref() != Some(&move_data.id) {
        si.push(Instruction::SetLastMove {
            pokemon: source,
            old: pokemon.last_move.clone(),
            new: Some(move_data.id.clone()),
        });
    }
    if pokemon.last_move_target_loc != Some(target_loc) {
        si.push(Instruction::SetLastMoveTargetLoc {
            pokemon: source,
            old: pokemon.last_move_target_loc,
            new: Some(target_loc),
        });
    }
    // The Charge volatile is consumed even when the move fails with
    // [notarget], so an Electric move aborted for lack of targets still
    // discharges.
    append_charge_consumption_after_electric_move(battle, source, &move_data.id, move_data, &mut si);
    si
}

pub(crate) fn generate_no_target_or_before_move_outcomes(
    battle: &Battle,
    context: MoveExecutionContext<'_>,
) -> Vec<StateInstructions> {
    let source = context.source;
    let move_data = context.move_data;
    let config = context.config;

    let attacker = battle.get_pokemon(source);
    if move_fails_before_targeting_force_max(battle, source, attacker, move_data, config) {
        generate_before_move_only_outcomes(battle, context, true)
    } else {
        generate_no_target_fail_with_before_move_updates(battle, context)
    }
}

pub(crate) fn generate_no_target_fail_with_before_move_updates(
    battle: &Battle,
    context: MoveExecutionContext<'_>,
) -> Vec<StateInstructions> {
    let source = context.source;
    let move_data = context.move_data;
    let target_loc = context.target_loc;
    let config = context.config;

    let attacker = battle.get_pokemon(source);
    let mut prefix_instructions: Vec<Instruction> = Vec::new();
    let mut out: Vec<StateInstructions> = Vec::new();
    let mut execute_prob = 1.0;

    if attacker.status == crate::types::StatusCondition::Slp && config.force_max_damage {
        match deterministic_sleep_before_move_update(source, attacker) {
            PreMoveSleepUpdate::Wake(wake) => prefix_instructions.push(wake),
            PreMoveSleepUpdate::StayAsleep(sleep_tick) if move_data.sleep_usable => {
                prefix_instructions.push(sleep_tick);
            }
            PreMoveSleepUpdate::StayAsleep(_) => {}
        }
    }

    if attacker.status == crate::types::StatusCondition::Frz {
        let burn_up_without_fire = move_data.id.as_str() == "burnup"
            && !attacker.types.contains(&PokemonType::Fire);
        if move_data.flags.defrost && !burn_up_without_fire {
            prefix_instructions.push(freeze_cure_instruction(source, attacker));
        } else if config.force_max_damage {
            prefix_instructions.push(freeze_cure_instruction(source, attacker));
        } else {
            let thaw_prob = 0.20;
            let mut stay_frozen = branch_with_percentage(1.0 - thaw_prob);
            append_pre_execution_failure(&mut stay_frozen, source, attacker);
            out.push(stay_frozen);
            execute_prob = thaw_prob;
            prefix_instructions.push(freeze_cure_instruction(source, attacker));
        }
    }

    if let Some(clear) = destiny_bond_clear_for_move_attempt(attacker, source) {
        prefix_instructions.push(clear);
    }

    let mut no_target = generate_no_target_fail_outcome(battle, source, move_data, target_loc);
    no_target.percentage = execute_prob;
    prepend_instruction_list(&mut no_target, prefix_instructions);
    out.push(no_target);
    out
}
