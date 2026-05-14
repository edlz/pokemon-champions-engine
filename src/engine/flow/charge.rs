use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChargeMoveKind {
    Standard,
    Solar,
}

pub(crate) fn is_charge_move(move_id: &str) -> Option<ChargeMoveKind> {
    match move_id {
        "solarbeam" | "solarblade" => Some(ChargeMoveKind::Solar),
        "fly" | "dig" | "dive" | "bounce" | "phantomforce" | "shadowforce" | "skydrop"
        | "skyattack" | "skullbash" | "freezeshock" | "iceburn" | "razorwind" | "meteorbeam"
        | "electroshot" | "geomancy" => Some(ChargeMoveKind::Standard),
        _ => None,
    }
}

pub(crate) fn charge_turn_boost(move_id: &str) -> Option<crate::stats::BoostsTable> {
    Some(match move_id {
        "electroshot" | "meteorbeam" => crate::stats::BoostsTable {
            spa: 1,
            ..Default::default()
        },
        "skullbash" => crate::stats::BoostsTable {
            def: 1,
            ..Default::default()
        },
        _ => return None,
    })
}

pub(crate) fn stored_charge_target_loc(
    battle: &Battle,
    source: PokemonHandle,
    move_id: &Id,
) -> Option<i8> {
    is_charge_move(move_id.as_str())?;
    let attacker = battle.get_pokemon(source);
    let state = attacker.get_volatile(move_id)?;
    let target_side = state.get_int("target_side")? as usize;
    let target_slot = state.get_int("target_slot")? as i8;
    Some(if target_side != source.side {
        target_slot + 1
    } else {
        -(target_slot + 1)
    })
}

pub(crate) fn charge_boost_prefix_instructions(
    battle: &Battle,
    source: PokemonHandle,
    charge_boost: Option<crate::stats::BoostsTable>,
) -> Vec<Instruction> {
    let mut prefix = StateInstructions::new();
    if let Some(delta) = charge_boost {
        emit_boost_instruction(battle, source, source, &delta, &mut prefix);
    }
    prefix.instruction_list
}

pub(crate) fn power_herb_charge_prefix_instructions(
    battle: &Battle,
    source: PokemonHandle,
    attacker: &Pokemon,
    charge_boost: Option<crate::stats::BoostsTable>,
) -> Vec<Instruction> {
    let mut prefix = StateInstructions::new();
    prefix.push(Instruction::consume_item(
        source,
        attacker.item.clone(),
        attacker.last_item.clone(),
    ));
    prefix
        .instruction_list
        .extend(charge_boost_prefix_instructions(
            battle,
            source,
            charge_boost,
        ));
    prefix.instruction_list
}

pub(crate) fn generate_charge_turn_outcomes(
    battle: &Battle,
    source: PokemonHandle,
    move_id: &Id,
    config: &BranchConfig,
    charge_boost: Option<crate::stats::BoostsTable>,
    move_vol_state: crate::effect::EffectState,
) -> Vec<StateInstructions> {
    if let Some(recharge) = generate_mustrecharge_outcome(battle, source) {
        return vec![recharge];
    }

    let Some(move_data) = battle.dex.get_move(move_id) else {
        return vec![StateInstructions {
            percentage: 1.0,
            ..Default::default()
        }];
    };

    let attacker = battle.get_pokemon(source);
    let pre_move_destiny_bond_clear = destiny_bond_clear_for_move_attempt(attacker, source);
    let pre_execution_destiny_bond_clear = pre_move_destiny_bond_clear.clone();
    let mut out: Vec<StateInstructions> = Vec::new();
    let mut execute_prob: f32 = 1.0;
    let force_max = config.force_max_damage;
    let sleep_usable = move_data.sleep_usable;
    let mut prefix_instructions: Vec<Instruction> = Vec::new();

    if attacker.status == crate::types::StatusCondition::Slp {
        if force_max {
            match deterministic_sleep_before_move_update(source, attacker) {
                PreMoveSleepUpdate::Wake(wake) => prefix_instructions.push(wake),
                PreMoveSleepUpdate::StayAsleep(sleep_tick) => {
                    if sleep_usable {
                        prefix_instructions.push(sleep_tick);
                    } else {
                        let mut stay_asleep = branch_with_percentage(1.0);
                        stay_asleep.push(sleep_tick);
                        append_optional_instruction(
                            &mut stay_asleep,
                            &pre_execution_destiny_bond_clear,
                        );
                        append_pre_execution_failure(&mut stay_asleep, source, attacker);
                        return vec![stay_asleep];
                    }
                }
            }
        } else if !sleep_usable {
            let wake_prob = crate::engine::flow::pre_execution::sleep_wake_probability(attacker);
            if wake_prob < 1.0 {
                let mut stay = branch_with_percentage(1.0 - wake_prob);
                stay.push(
                    crate::engine::flow::pre_execution::sleep_stay_asleep_decrement(
                        source, attacker,
                    ),
                );
                append_optional_instruction(&mut stay, &pre_execution_destiny_bond_clear);
                append_pre_execution_failure(&mut stay, source, attacker);
                out.push(stay);
            }
            execute_prob *= wake_prob;
        }
    }

    if attacker.status == crate::types::StatusCondition::Frz {
        if force_max {
            prefix_instructions.push(freeze_cure_instruction(source, attacker));
        } else {
            let thaw_prob = 0.20;
            let mut stay_frozen = branch_with_percentage((1.0 - thaw_prob) * execute_prob);
            append_optional_instruction(&mut stay_frozen, &pre_execution_destiny_bond_clear);
            append_pre_execution_failure(&mut stay_frozen, source, attacker);
            out.push(stay_frozen);
            execute_prob *= thaw_prob;
        }
    }

    if attacker.has_volatile(&ID_FLINCH) {
        let mut fail = pre_execution_fail_branch_with_prefix(
            execute_prob,
            source,
            attacker,
            &prefix_instructions,
            &pre_execution_destiny_bond_clear,
        );
        append_steadfast_on_flinch(battle, source, &mut fail);
        out.push(fail);
        return out;
    }

    if attacker.has_volatile(&ID_CONFUSION) {
        let self_hit_prob = if force_max { 1.0 } else { 0.33 };
        let mut self_hit = confusion_self_hit_branch(
            battle,
            source,
            move_id,
            move_data,
            self_hit_prob * execute_prob,
            force_max,
        );
        prepend_instruction_slice(&mut self_hit, &prefix_instructions);
        out.push(self_hit);
        execute_prob *= 1.0 - self_hit_prob;
        if force_max {
            return out;
        }
    }

    if attacker.status == crate::types::StatusCondition::Par {
        if force_max {
            let mut full_para = branch_with_prefix(1.0, &prefix_instructions);
            append_pre_execution_failure(&mut full_para, source, attacker);
            out.push(full_para);
            return out;
        }
        let fp_prob = 0.25;
        out.push(branch_with_percentage(fp_prob * execute_prob));
        execute_prob *= 1.0 - fp_prob;
    }

    if attacker.has_volatile(&ID_ATTRACT) {
        let immobilized_prob = if force_max { 1.0 } else { 0.5 };
        let immobilized = pre_execution_fail_branch_with_prefix(
            immobilized_prob * execute_prob,
            source,
            attacker,
            &prefix_instructions,
            &pre_execution_destiny_bond_clear,
        );
        out.push(immobilized);
        execute_prob *= 1.0 - immobilized_prob;
        if force_max {
            return out;
        }
    }

    if execute_prob > 0.0 {
        let mut charge_branch = branch_with_prefix(execute_prob, &prefix_instructions);
        for inst in stance_change_instructions_for_move_use(battle, source, move_data) {
            charge_branch.push(inst);
        }
        // Protean / Libero fires on the charge turn of two-turn moves,
        // not just on release, so downstream damage calcs against the
        // mid-charge attacker use the correct type.
        for inst in crate::engine::flow::move_preparation::protean_instructions_for_move_use(
            battle, source, move_id, move_data,
        ) {
            charge_branch.push(inst);
        }

        let state = crate::effect::EffectState::new(ID_TWOTURNMOVE.clone());
        charge_branch.push(Instruction::AddVolatile {
            pokemon: source,
            id: ID_TWOTURNMOVE.clone(),
            state,
        });
        charge_branch.push(Instruction::AddVolatile {
            pokemon: source,
            id: move_id.clone(),
            state: move_vol_state,
        });
        if let Some(delta) = charge_boost {
            emit_boost_instruction(battle, source, source, &delta, &mut charge_branch);
        }
        if let Some(idx) = attacker.move_slots.iter().position(|s| &s.id == move_id) {
            charge_branch.push(Instruction::DeductPP {
                pokemon: source,
                move_index: idx,
                amount: 1,
            });
        }
        out.push(charge_branch);
    }

    out
}

pub(crate) fn charge_move_weather_skips_turn(
    battle: &Battle,
    source: PokemonHandle,
    move_id: &Id,
    kind: ChargeMoveKind,
) -> bool {
    let effective_weather = effective_weather_for_current_move_user(battle, source);
    (matches!(kind, ChargeMoveKind::Solar)
        && matches!(effective_weather, Weather::SunnyDay | Weather::DesolateLand))
        || (move_id.as_str() == "electroshot"
            && matches!(
                effective_weather,
                Weather::RainDance | Weather::PrimordialSea
            ))
}

pub(crate) fn generate_no_target_charge_turn_outcomes(
    battle: &Battle,
    source: PokemonHandle,
    move_id: &Id,
    config: &BranchConfig,
) -> Option<Vec<StateInstructions>> {
    let kind = is_charge_move(move_id.as_str())?;
    let attacker = battle.get_pokemon(source);
    if attacker.has_volatile(&ID_TWOTURNMOVE)
        || attacker.item.as_str() == "powerherb"
        || charge_move_weather_skips_turn(battle, source, move_id, kind)
    {
        return None;
    }

    let move_vol_state = crate::effect::EffectState::new(move_id.clone());
    Some(generate_charge_turn_outcomes(
        battle,
        source,
        move_id,
        config,
        charge_turn_boost(move_id.as_str()),
        move_vol_state,
    ))
}

pub(crate) fn generate_selected_target_charge_turn_outcomes(
    battle: &Battle,
    source: PokemonHandle,
    move_id: &Id,
    target_loc: i8,
    config: &BranchConfig,
) -> Option<Vec<StateInstructions>> {
    let kind = is_charge_move(move_id.as_str())?;
    let attacker = battle.get_pokemon(source);
    if attacker.has_volatile(&ID_TWOTURNMOVE)
        || attacker.item.as_str() == "powerherb"
        || charge_move_weather_skips_turn(battle, source, move_id, kind)
    {
        return None;
    }

    let target_slot = target_loc.abs().saturating_sub(1) as usize;
    if target_slot >= battle.sides[1 - source.side].active_slots {
        return None;
    }
    let mut move_vol_state = crate::effect::EffectState::new(move_id.clone());
    move_vol_state.set(
        "target_side",
        crate::effect::EffectValue::Int((1 - source.side) as i64),
    );
    move_vol_state.set(
        "target_slot",
        crate::effect::EffectValue::Int(target_slot as i64),
    );
    Some(generate_charge_turn_outcomes(
        battle,
        source,
        move_id,
        config,
        charge_turn_boost(move_id.as_str()),
        move_vol_state,
    ))
}

pub(crate) fn append_charge_release_cleanup(
    battle: &Battle,
    source: PokemonHandle,
    move_id: &Id,
    si: &mut StateInstructions,
) {
    let attacker = battle.get_pokemon(source);
    if let Some(twoturn_state) = attacker.get_volatile(&ID_TWOTURNMOVE).cloned() {
        if !battle_ended_after(battle, si) {
            si.push(Instruction::RemoveVolatile {
                pokemon: source,
                id: ID_TWOTURNMOVE.clone(),
                state: twoturn_state,
            });
        }
    }
    if let Some(move_vol_state) = attacker.get_volatile(move_id).cloned() {
        si.push(Instruction::RemoveVolatile {
            pokemon: source,
            id: move_id.clone(),
            state: move_vol_state,
        });
    }
}

fn remove_no_target_release_pp_use(
    battle: &Battle,
    source: PokemonHandle,
    move_id: &Id,
    si: &mut StateInstructions,
) {
    let move_index = battle
        .get_pokemon(source)
        .move_slots
        .iter()
        .position(|slot| slot.id == *move_id);
    si.instruction_list.retain(|inst| {
        !matches!(
            (inst, move_index),
            (
                Instruction::DeductPP {
                    pokemon,
                    move_index,
                    ..
                },
                Some(idx),
            ) if *pokemon == source && *move_index == idx
        ) && !matches!(
            (inst, move_index),
            (
                Instruction::SetMoveSlotUsed {
                    pokemon,
                    move_index,
                    ..
                },
                Some(idx),
            ) if *pokemon == source && *move_index == idx
        )
    });
}

pub(crate) fn generate_no_target_charge_release_outcomes(
    battle: &Battle,
    context: MoveExecutionContext<'_>,
) -> Option<Vec<StateInstructions>> {
    let source = context.source;
    let move_data = context.move_data;

    is_charge_move(move_data.id.as_str())?;
    if !battle
        .get_pokemon(source)
        .volatiles
        .contains_key(&ID_TWOTURNMOVE)
    {
        return None;
    }

    let mut outcomes = generate_no_target_or_before_move_outcomes(battle, context);
    for branch in outcomes.iter_mut() {
        remove_no_target_release_pp_use(battle, source, &move_data.id, branch);
        append_charge_release_cleanup(battle, source, &move_data.id, branch);
    }
    Some(outcomes)
}
