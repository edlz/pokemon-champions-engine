use super::*;

pub(crate) fn generate_singles_move_outcomes_against_target(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_id: &Id,
    target_loc: i8,
    handle_later_action: bool,
    config: &BranchConfig,
) -> Vec<StateInstructions> {
    let Some(move_data) = battle.dex.get_move(move_id) else {
        return generate_hit_outcomes(battle, source, target, move_id, config);
    };
    let context = MoveExecutionContext::new(source, move_data, target_loc, config);

    if handle_later_action && move_requires_later_action(move_data.id.as_str()) {
        return generate_before_move_only_outcomes(battle, context, true);
    }

    if move_data.flags.futuremove && move_lacks_required_target(battle, source, target, move_data) {
        return generate_hit_outcomes(battle, source, target, move_id, config);
    }

    if !move_lacks_required_target(battle, source, target, move_data) {
        return generate_hit_outcomes(battle, source, target, move_id, config);
    }

    if let Some(outcomes) = generate_no_target_charge_release_outcomes(battle, context) {
        return outcomes;
    }

    if generate_no_target_charge_turn_outcomes(battle, source, move_id, config).is_none() {
        generate_no_target_or_before_move_outcomes(battle, context)
    } else {
        generate_hit_outcomes(battle, source, target, move_id, config)
    }
}

pub(crate) fn priority_counter_fails_against_move(
    battle: &Battle,
    move_id: &Id,
    target_move_id: &Id,
) -> bool {
    match move_id.as_str() {
        "suckerpunch" | "thunderclap" => battle
            .dex
            .get_move(target_move_id)
            .map(|move_data| {
                move_data.category == Category::Status && move_data.id.as_str() != "mefirst"
            })
            .unwrap_or(true),
        "upperhand" => battle
            .dex
            .get_move(target_move_id)
            .map(|move_data| move_data.priority <= 0 || move_data.category == Category::Status)
            .unwrap_or(true),
        _ => false,
    }
}

pub(crate) fn pending_forced_move_resolution(
    battle: &Battle,
    pokemon: PokemonHandle,
    selected_move: &Id,
    forced_active_before: bool,
    forced_disabled_before: bool,
) -> Id {
    let forced_move = forced_move_id(battle, pokemon);
    let newly_forced_this_turn = forced_move.is_some() && !forced_active_before;
    let forced_disabled = forced_move
        .as_ref()
        .is_some_and(|forced| move_blocked_by_disable(battle, pokemon, forced));
    let forced_unusable = forced_move
        .as_ref()
        .is_some_and(|forced| forced_move_slot_unusable(battle, pokemon, forced));
    let forced_newly_disabled = forced_disabled && !forced_disabled_before;

    if forced_newly_disabled || (newly_forced_this_turn && (forced_disabled || forced_unusable)) {
        forced_move.unwrap_or_else(|| selected_move.clone())
    } else {
        redirect_forced_move_choice(battle, pokemon, selected_move)
    }
}

pub(crate) fn maybe_copycat_rewrite(
    battle: &Battle,
    effective_move: Id,
    previous_move: &Id,
    previous_failed_before_execution: bool,
    previous_instructions: &[Instruction],
    previous_source: PokemonHandle,
) -> Id {
    if effective_move.as_str() != "copycat"
        || previous_failed_before_execution
        || instruction_list_switches_out(previous_instructions, previous_source)
    {
        return effective_move;
    }

    let previous_data = match battle.dex.get_move(previous_move) {
        Some(m) => m,
        None => return effective_move,
    };
    if previous_data.flags.failcopycat {
        return effective_move;
    }
    // Copycat of a derived Z/Max move copies the BASE move, not the
    // derived id — follow `derived_from_base`.
    if previous_data.is_z.is_truthy() || previous_data.is_max.is_truthy() {
        if let Some(base) = &previous_data.derived_from_base {
            if let Some(base_data) = battle.dex.get_move(base) {
                if !base_data.flags.failcopycat
                    && !base_data.is_z.is_truthy()
                    && !base_data.is_max.is_truthy()
                {
                    return base.clone();
                }
            }
        }
        return effective_move;
    }
    previous_move.clone()
}

pub(crate) fn retarget_after_source_switch(
    battle: &Battle,
    instructions: &[Instruction],
    source: PokemonHandle,
    fallback_target: PokemonHandle,
) -> PokemonHandle {
    let source_switched_out = instructions.iter().any(|instruction| {
        matches!(
            instruction,
            Instruction::SetActiveSlot { side, .. } if *side == source.side
        )
    });
    if !source_switched_out {
        return fallback_target;
    }

    battle.sides[source.side]
        .active
        .first()
        .and_then(|active| *active)
        .map(|index| PokemonHandle::new(source.side, index))
        .unwrap_or(fallback_target)
}

pub(crate) fn move_failed_against_damage_immunity(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_id: &Id,
    move_category: Category,
) -> bool {
    move_category != Category::Status
        && target != source
        && !matches!(
            battle.get_pokemon(source).status,
            StatusCondition::Par | StatusCondition::Slp | StatusCondition::Frz
        )
        && calc_damage_range(battle, source, target, move_id).is_none()
}

pub(crate) fn generate_singles_follow_up_move_outcomes(
    battle: &Battle,
    source: PokemonHandle,
    fallback_target: PokemonHandle,
    move_id: &Id,
    config: &BranchConfig,
) -> Vec<StateInstructions> {
    let disabled = move_blocked_by_disable(battle, source, move_id);
    let requires_target_attack = matches!(move_id.as_str(), "suckerpunch" | "thunderclap");
    let is_upper_hand = move_id.as_str() == "upperhand";
    let requires_later_action = move_requires_later_action(move_id.as_str());

    // Sucker Punch / Thunderclap / Upper Hand as second mover always
    // fail: the target's move already resolved this turn.
    let target = canonical_singles_move_target(battle, source, fallback_target, move_id);
    if disabled {
        // No-op branch if the disabled move isn't in the dex (e.g. a
        // derived Z/Max id stored on `last_move` against a stale
        // Disable volatile).
        let Some(move_data) = battle.dex.get_move(move_id) else {
            return vec![StateInstructions {
                percentage: 1.0,
                ..Default::default()
            }];
        };
        generate_disabled_move_fail_outcomes(
            battle,
            MoveExecutionContext::new(source, move_data, 0, config),
        )
    } else if requires_target_attack || is_upper_hand || requires_later_action {
        let Some(move_data) = battle.dex.get_move(move_id) else {
            return vec![StateInstructions {
                percentage: 1.0,
                ..Default::default()
            }];
        };
        generate_before_move_only_outcomes(
            battle,
            MoveExecutionContext::new(source, move_data, 0, config),
            true,
        )
    } else if battle
        .dex
        .get_move(move_id)
        .is_some_and(|move_data| move_lacks_required_target(battle, source, target, move_data))
    {
        generate_singles_move_outcomes_against_target(
            battle, source, target, move_id, 0, false, config,
        )
    } else {
        generate_hit_outcomes(battle, source, target, move_id, config)
    }
}

pub(crate) fn generate_singles_follow_up_move_outcomes_with_pre_move_items(
    battle: &mut Battle,
    source: PokemonHandle,
    fallback_target: PokemonHandle,
    move_id: &Id,
    config: &BranchConfig,
) -> Vec<StateInstructions> {
    generate_singles_follow_up_move_outcomes(battle, source, fallback_target, move_id, config)
}

pub(crate) fn focus_punch_prefix_for_order(
    battle: &Battle,
    first_att: PokemonHandle,
    first_move: &Id,
    second_att: PokemonHandle,
    second_move: &Id,
) -> StateInstructions {
    let mut prefix = StateInstructions::new();
    append_focus_punch_charge_if_selected(battle, &mut prefix, first_att, first_move);
    append_focus_punch_charge_if_selected(battle, &mut prefix, second_att, second_move);
    prefix
}

pub(crate) fn generate_ordered_first_move_outcomes(
    battle: &mut Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_id: &Id,
    target_move_id: &Id,
    config: &BranchConfig,
) -> Vec<StateInstructions> {
    let prefix = custap_berry_activation_instructions(battle, source, config);
    if !prefix.instruction_list.is_empty() {
        battle.apply_instructions(&prefix.instruction_list);
    }

    let mut outcomes = if priority_counter_fails_against_move(battle, move_id, target_move_id) {
        let Some(move_data) = battle.dex.get_move(move_id) else {
            return vec![StateInstructions {
                percentage: 1.0,
                ..Default::default()
            }];
        };
        generate_before_move_only_outcomes(
            battle,
            MoveExecutionContext::new(source, move_data, 0, config),
            true,
        )
    } else {
        generate_singles_move_outcomes_against_target(
            battle, source, target, move_id, 0, false, config,
        )
    };

    if !prefix.instruction_list.is_empty() {
        battle.reverse_instructions(&prefix.instruction_list);
        for outcome in &mut outcomes {
            prepend_instruction_slice(outcome, &prefix.instruction_list);
        }
    }
    outcomes
}

pub(crate) fn skip_singles_follow_up_after_first_move(
    battle: &Battle,
    source: PokemonHandle,
    _fallback_target: PokemonHandle,
    _move_id: &Id,
    _config: &BranchConfig,
) -> bool {
    let source_inactive_or_fainted = battle.get_pokemon(source).fainted
        || battle.get_pokemon(source).hp == 0
        || battle.sides[source.side]
            .current_slot(source.index)
            .is_none();
    if source_inactive_or_fainted {
        return true;
    }

    // After the faster move ends the battle, the slower action must
    // not resolve as a late no-target or confusion branch.
    battle_ended_after(battle, &StateInstructions::new())
}

pub(crate) fn scale_and_prepend_order_prefix(
    mut branch: StateInstructions,
    prefix: &[Instruction],
    probability: f32,
) -> StateInstructions {
    branch.percentage *= probability;
    prepend_instruction_slice(&mut branch, prefix);
    branch
}

pub(crate) fn append_ordered_second_move_outcomes(
    result: &mut Vec<StateInstructions>,
    first: &StateInstructions,
    second_outcomes: Vec<StateInstructions>,
    prefix: &[Instruction],
    base_probability: f32,
) {
    for second in second_outcomes {
        let mut combined = first.clone();
        combined.percentage *= second.percentage * base_probability;
        prepend_instruction_slice(&mut combined, prefix);
        combined
            .instruction_list
            .extend(second.instruction_list.into_iter());
        result.push(combined);
    }
}

pub(crate) struct OrderedSinglesMovePair<'a> {
    pub(crate) first_attacker: PokemonHandle,
    pub(crate) first_move: &'a Id,
    pub(crate) first_target: PokemonHandle,
    pub(crate) second_attacker: PokemonHandle,
    pub(crate) second_move: &'a Id,
    pub(crate) second_target: PokemonHandle,
    pub(crate) base_probability: f32,
}

pub(crate) fn ordered_singles_move_pair<'a>(
    first_attacker: PokemonHandle,
    first_move: &'a Id,
    second_attacker: PokemonHandle,
    second_move: &'a Id,
    base_probability: f32,
) -> OrderedSinglesMovePair<'a> {
    OrderedSinglesMovePair {
        first_attacker,
        first_move,
        first_target: second_attacker,
        second_attacker,
        second_move,
        second_target: first_attacker,
        base_probability,
    }
}

#[derive(Clone, Copy)]
pub(crate) struct SinglesMoveOrderKey {
    priority: i8,
    fractional_priority: f32,
    speed: u32,
}

/// `extra_fractional_priority` is layered on top of the force-max value
/// so callers can fork the order on stochastic effects (e.g. Quick Claw
/// activating / not) without mutating shared state.
pub(crate) fn singles_move_order_key_with_extra(
    battle: &Battle,
    attacker: PokemonHandle,
    move_id: &Id,
    side_idx: usize,
    config: &BranchConfig,
    extra_fractional_priority: f32,
) -> SinglesMoveOrderKey {
    SinglesMoveOrderKey {
        priority: effective_priority(battle, move_id, battle.get_pokemon(attacker)),
        fractional_priority: force_max_fractional_priority(battle, attacker, move_id, config)
            + extra_fractional_priority,
        speed: effective_speed_with_field(battle, battle.get_pokemon(attacker), side_idx),
    }
}

pub(crate) fn singles_move_order_keys_with_extras(
    battle: &Battle,
    p1_attacker: PokemonHandle,
    p1_move: &Id,
    p2_attacker: PokemonHandle,
    p2_move: &Id,
    config: &BranchConfig,
    p1_extra_fractional: f32,
    p2_extra_fractional: f32,
) -> (SinglesMoveOrderKey, SinglesMoveOrderKey) {
    let mut p1_key = singles_move_order_key_with_extra(
        battle,
        p1_attacker,
        p1_move,
        0,
        config,
        p1_extra_fractional,
    );
    let mut p2_key = singles_move_order_key_with_extra(
        battle,
        p2_attacker,
        p2_move,
        1,
        config,
        p2_extra_fractional,
    );

    if trick_room_applies_for_order(battle) {
        std::mem::swap(&mut p1_key.speed, &mut p2_key.speed);
    }

    (p1_key, p2_key)
}

pub(crate) fn singles_move_order_tie(
    first: SinglesMoveOrderKey,
    second: SinglesMoveOrderKey,
) -> bool {
    first.priority == second.priority
        && first.fractional_priority == second.fractional_priority
        && first.speed == second.speed
}

pub(crate) fn singles_move_order_prefers_first(
    first: SinglesMoveOrderKey,
    second: SinglesMoveOrderKey,
) -> bool {
    if first.priority != second.priority {
        first.priority > second.priority
    } else if first.fractional_priority != second.fractional_priority {
        first.fractional_priority > second.fractional_priority
    } else {
        first.speed > second.speed
    }
}

pub(crate) fn generate_ordered_singles_move_pair_outcomes(
    battle: &mut Battle,
    order: OrderedSinglesMovePair<'_>,
    config: &BranchConfig,
    result: &mut Vec<StateInstructions>,
) {
    let first_att = order.first_attacker;
    let first_move = order.first_move;
    let first_target = order.first_target;
    let second_att = order.second_attacker;
    let second_move = order.second_move;
    let second_target = order.second_target;
    let base_prob = order.base_probability;

    let second_forced_move_before = forced_move_id(battle, second_att);
    let second_forced_active_before = second_forced_move_before.is_some();
    let second_forced_disabled_before = second_forced_move_before
        .as_ref()
        .is_some_and(|forced| move_blocked_by_disable(battle, second_att, forced));
    let focus_punch_prefix =
        focus_punch_prefix_for_order(battle, first_att, first_move, second_att, second_move);
    battle.apply_instructions(&focus_punch_prefix.instruction_list);

    let actual_first_target =
        canonical_singles_move_target(battle, first_att, first_target, first_move);
    let first_outcomes = generate_ordered_first_move_outcomes(
        battle,
        first_att,
        actual_first_target,
        first_move,
        second_move,
        config,
    );

    for mut first in first_outcomes {
        apply_hp_threshold_items(battle, &mut first);
        apply_unburden_item_trigger(battle, &mut first);
        battle.apply_instructions(&first.instruction_list);
        apply_move_damage_bookkeeping(
            battle,
            &first.instruction_list,
            first_att,
            &[actual_first_target],
            first_move,
        );
        let mut broken_link_cleanup = StateInstructions::new();
        cleanup_broken_trapped_trapper_links(battle, &mut broken_link_cleanup);
        cleanup_broken_attract_links(battle, &mut broken_link_cleanup);
        if !broken_link_cleanup.instruction_list.is_empty() {
            first
                .instruction_list
                .extend(broken_link_cleanup.instruction_list.iter().cloned());
            battle.apply_instructions(&broken_link_cleanup.instruction_list);
        }

        // After a self-switch (Volt Switch, U-turn, Parting Shot, etc.)
        // the second mover targets the incoming Pokemon, not the bench one.
        let actual_second_target =
            retarget_after_source_switch(battle, &first.instruction_list, first_att, second_target);

        if skip_singles_follow_up_after_first_move(
            battle,
            second_att,
            actual_second_target,
            second_move,
            config,
        ) {
            battle.reverse_instructions(&first.instruction_list);
            result.push(scale_and_prepend_order_prefix(
                first,
                &focus_punch_prefix.instruction_list,
                base_prob,
            ));
            continue;
        }

        // Mirror the first action in the battle state so the second
        // action's Encore/Disable/etc. read the correct last move.
        let first_pkmn = battle.get_pokemon(first_att);
        let first_attacker_turn_restore = move_turn_state(first_pkmn);
        let first_failed_before_execution = instruction_list_marks_pre_execution_failure_lazy(
            &first.instruction_list,
            first_att,
            || {
                battle.dex.get_move(first_move).is_some_and(|move_data| {
                    move_failed_against_damage_immunity(
                        battle,
                        first_att,
                        actual_first_target,
                        first_move,
                        move_data.category,
                    )
                })
            },
        );
        if !first_failed_before_execution
            && !instruction_list_switches_out(&first.instruction_list, first_att)
        {
            let first_move_bookkeeping = move_bookkeeping_instructions(
                &first.instruction_list,
                first_pkmn,
                first_att,
                first_move,
                0,
                Some(true),
            );
            first
                .instruction_list
                .extend(first_move_bookkeeping.iter().cloned());
            battle.apply_instructions(&first_move_bookkeeping);
            apply_move_turn_success_state(battle, first_att, first_move);
        }

        // Encore / locked-move can rewrite the slower pending action
        // after the first move resolves. Recompute from the mutated state.
        let effective_second_move = pending_forced_move_resolution(
            battle,
            second_att,
            second_move,
            second_forced_active_before,
            second_forced_disabled_before,
        );
        let effective_second_move = maybe_copycat_rewrite(
            battle,
            effective_second_move,
            first_move,
            first_failed_before_execution,
            &first.instruction_list,
            first_att,
        );
        let round_source_effect = first_move.as_str() == "round"
            && effective_second_move.as_str() == "round"
            && !first_failed_before_execution;
        let previous_round_state = if round_source_effect {
            battle.get_pokemon_mut(second_att).volatiles.insert(
                ID_ROUND.clone(),
                crate::effect::EffectState::new(ID_ROUND.clone()),
            )
        } else {
            None
        };
        let second_outcomes = generate_singles_follow_up_move_outcomes_with_pre_move_items(
            battle,
            second_att,
            actual_second_target,
            &effective_second_move,
            config,
        );
        if round_source_effect {
            let pokemon = battle.get_pokemon_mut(second_att);
            match previous_round_state {
                Some(state) => {
                    pokemon.volatiles.insert(ID_ROUND.clone(), state);
                }
                None => {
                    pokemon.volatiles.remove(&*ID_ROUND);
                }
            }
        }
        restore_move_turn_state(battle, first_att, first_attacker_turn_restore);
        append_ordered_second_move_outcomes(
            result,
            &first,
            second_outcomes,
            &focus_punch_prefix.instruction_list,
            base_prob,
        );

        battle.reverse_instructions(&first.instruction_list);
    }
    battle.reverse_instructions(&focus_punch_prefix.instruction_list);
}

pub(crate) fn singles_late_turn_volatile_bonus(target: &Pokemon) -> u32 {
    if target.move_this_turn_result.is_some() {
        1
    } else {
        0
    }
}
