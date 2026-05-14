use super::*;

use super::move_control::quick_claw_roll_eligible;
use super::singles_outcomes::singles_move_order_keys_with_extras;

struct SinglesMovePhase {
    p1_handle: PokemonHandle,
    p1_action: ChoiceKind,
    p2_handle: PokemonHandle,
    p2_action: ChoiceKind,
}

fn append_switch_and_apply_new_instructions(
    battle: &mut Battle,
    branch: &mut StateInstructions,
    side: usize,
    slot: usize,
    switch_idx: usize,
) {
    let split_point = branch.instruction_list.len();
    generate_switch_instructions(battle, side, slot, switch_idx, branch);
    let new_insts: Vec<Instruction> = branch.instruction_list[split_point..].to_vec();
    battle.apply_instructions(&new_insts);
}

fn generate_singles_pre_switch_instructions(
    battle: &mut Battle,
    p1_attacker: PokemonHandle,
    p1_switch_idx: Option<usize>,
    p2_attacker: PokemonHandle,
    p2_switch_idx: Option<usize>,
) -> StateInstructions {
    let mut pre_switch = branch_with_percentage(1.0);

    match (p1_switch_idx, p2_switch_idx) {
        (Some(p1_idx), Some(p2_idx)) => {
            let p1_spe = effective_speed(battle.get_pokemon(p1_attacker));
            let p2_spe = effective_speed(battle.get_pokemon(p2_attacker));
            if p1_spe >= p2_spe {
                generate_switch_instructions(battle, 0, 0, p1_idx, &mut pre_switch);
                battle.apply_instructions(&pre_switch.instruction_list);
                generate_switch_instructions(battle, 1, 0, p2_idx, &mut pre_switch);
                // Reverse and rebuild so the second apply only sees the
                // newly-added instructions, not the whole branch again.
                battle.reverse_instructions(&pre_switch.instruction_list);
                pre_switch = branch_with_percentage(1.0);
                generate_switch_instructions(battle, 0, 0, p1_idx, &mut pre_switch);
                battle.apply_instructions(&pre_switch.instruction_list);
                append_switch_and_apply_new_instructions(battle, &mut pre_switch, 1, 0, p2_idx);
            } else {
                generate_switch_instructions(battle, 1, 0, p2_idx, &mut pre_switch);
                battle.apply_instructions(&pre_switch.instruction_list);
                append_switch_and_apply_new_instructions(battle, &mut pre_switch, 0, 0, p1_idx);
            }
        }
        (Some(p1_idx), None) => {
            generate_switch_instructions(battle, 0, 0, p1_idx, &mut pre_switch);
            battle.apply_instructions(&pre_switch.instruction_list);
        }
        (None, Some(p2_idx)) => {
            generate_switch_instructions(battle, 1, 0, p2_idx, &mut pre_switch);
            battle.apply_instructions(&pre_switch.instruction_list);
        }
        (None, None) => {}
    }

    pre_switch
}

fn singles_active_after_switch(
    battle: &Battle,
    attacker: PokemonHandle,
    switch_idx: Option<usize>,
) -> PokemonHandle {
    if switch_idx.is_some() {
        battle.sides[attacker.side].active[0]
            .map(|index| PokemonHandle::new(attacker.side, index))
            .unwrap_or(attacker)
    } else {
        attacker
    }
}

fn redirect_forced_choice_action(
    battle: &Battle,
    attacker: PokemonHandle,
    action: &ChoiceKind,
) -> ChoiceKind {
    match action {
        ChoiceKind::Move { id, mechanic } => ChoiceKind::Move {
            id: redirect_forced_move_choice(battle, attacker, id),
            mechanic: *mechanic,
        },
        other => other.clone(),
    }
}

fn recharge_pass_action(
    battle: &Battle,
    attacker: PokemonHandle,
    action: ChoiceKind,
) -> ChoiceKind {
    if matches!(action, ChoiceKind::Pass)
        && battle.get_pokemon(attacker).has_volatile(&ID_MUSTRECHARGE)
    {
        ChoiceKind::move_simple(ID_RECHARGE.clone())
    } else {
        action
    }
}

fn resolve_singles_move_phase(
    battle: &Battle,
    p1_attacker: PokemonHandle,
    p1_switch_idx: Option<usize>,
    p1_action: &ChoiceKind,
    p2_attacker: PokemonHandle,
    p2_switch_idx: Option<usize>,
    p2_action: &ChoiceKind,
) -> SinglesMovePhase {
    let p1_handle = singles_active_after_switch(battle, p1_attacker, p1_switch_idx);
    let p2_handle = singles_active_after_switch(battle, p2_attacker, p2_switch_idx);

    let p1_action = redirect_forced_choice_action(battle, p1_handle, p1_action);
    let p2_action = redirect_forced_choice_action(battle, p2_handle, p2_action);

    SinglesMovePhase {
        p1_handle,
        p1_action: recharge_pass_action(battle, p1_handle, p1_action),
        p2_handle,
        p2_action: recharge_pass_action(battle, p2_handle, p2_action),
    }
}

fn generate_singles_move_phase_branches(
    battle: &mut Battle,
    phase: &SinglesMovePhase,
    config: &BranchConfig,
) -> Vec<StateInstructions> {
    match (&phase.p1_action, &phase.p2_action) {
        (ChoiceKind::Move { id: m1, .. }, ChoiceKind::Move { id: m2, .. }) => {
            generate_instructions_from_move_pair(
                battle,
                phase.p1_handle,
                m1,
                phase.p2_handle,
                m2,
                config,
            )
        }
        (ChoiceKind::Move { id: m1, .. }, _) => generate_singles_move_outcomes_against_target(
            battle,
            phase.p1_handle,
            canonical_singles_move_target(battle, phase.p1_handle, phase.p2_handle, m1),
            m1,
            0,
            true,
            config,
        ),
        (_, ChoiceKind::Move { id: m2, .. }) => generate_singles_move_outcomes_against_target(
            battle,
            phase.p2_handle,
            canonical_singles_move_target(battle, phase.p2_handle, phase.p1_handle, m2),
            m2,
            0,
            true,
            config,
        ),
        _ => vec![StateInstructions {
            percentage: 1.0,
            ..Default::default()
        }],
    }
}

fn compose_singles_full_turn_branches(
    battle: &mut Battle,
    pre_switch: &StateInstructions,
    move_branches: Vec<StateInstructions>,
) -> Vec<StateInstructions> {
    let mut result: Vec<StateInstructions> = Vec::with_capacity(move_branches.len());
    for mb in move_branches {
        let mut combined = branch_with_percentage(mb.percentage);
        combined
            .instruction_list
            .extend(pre_switch.instruction_list.iter().cloned());
        combined
            .instruction_list
            .extend(mb.instruction_list.into_iter());

        battle.apply_instructions(&combined.instruction_list);
        let mut eot = StateInstructions::new();
        generate_end_of_turn_instructions(battle, &mut eot);
        battle.reverse_instructions(&combined.instruction_list);

        combined
            .instruction_list
            .extend(eot.instruction_list.into_iter());
        combined.end_of_turn_triggered = true;
        result.push(combined);
    }

    result
}

/// Singles full-turn generator. Switches resolve before moves, by speed.
/// Doubles uses `generate_instructions_from_doubles_choices`.
pub fn generate_instructions_from_choices(
    battle: &mut Battle,
    p1_attacker: PokemonHandle,
    p1_action: &ChoiceKind,
    p2_attacker: PokemonHandle,
    p2_action: &ChoiceKind,
    config: &BranchConfig,
) -> Vec<StateInstructions> {
    let p1_switch_idx = match p1_action {
        ChoiceKind::Switch(i) => Some(*i),
        _ => None,
    };
    let p2_switch_idx = match p2_action {
        ChoiceKind::Switch(i) => Some(*i),
        _ => None,
    };

    let pre_switch = generate_singles_pre_switch_instructions(
        battle,
        p1_attacker,
        p1_switch_idx,
        p2_attacker,
        p2_switch_idx,
    );

    let move_phase = resolve_singles_move_phase(
        battle,
        p1_attacker,
        p1_switch_idx,
        p1_action,
        p2_attacker,
        p2_switch_idx,
        p2_action,
    );
    let move_branches = generate_singles_move_phase_branches(battle, &move_phase, config);

    battle.reverse_instructions(&pre_switch.instruction_list);

    compose_singles_full_turn_branches(battle, &pre_switch, move_branches)
}

/// Minimal single-turn branch generator: both sides pick one move;
/// no switches, no end-of-turn. Apply-as-you-go on `battle`, restored
/// before returning.
pub fn generate_instructions_from_move_pair(
    battle: &mut Battle,
    p1_attacker: PokemonHandle,
    p1_move: &Id,
    p2_attacker: PokemonHandle,
    p2_move: &Id,
    config: &BranchConfig,
) -> Vec<StateInstructions> {
    let mut result: Vec<StateInstructions> = Vec::new();

    // Independent 1/5 Quick Claw rolls per side. The force-max-damage
    // path collapses these via `force_max_fractional_priority`.
    let p1_qc = quick_claw_roll_eligible(battle, p1_attacker, p1_move, config);
    let p2_qc = quick_claw_roll_eligible(battle, p2_attacker, p2_move, config);

    let combos: &[(Option<bool>, Option<bool>)] = match (p1_qc, p2_qc) {
        (false, false) => &[(None, None)],
        (true, false) => &[(Some(true), None), (Some(false), None)],
        (false, true) => &[(None, Some(true)), (None, Some(false))],
        (true, true) => &[
            (Some(true), Some(true)),
            (Some(true), Some(false)),
            (Some(false), Some(true)),
            (Some(false), Some(false)),
        ],
    };

    for &(p1_qc_act, p2_qc_act) in combos {
        let combo_weight = qc_combo_weight(p1_qc_act, p2_qc_act);
        let p1_extra = match p1_qc_act {
            Some(true) => 0.1,
            _ => 0.0,
        };
        let p2_extra = match p2_qc_act {
            Some(true) => 0.1,
            _ => 0.0,
        };
        emit_singles_move_pair_branches_for_order(
            battle,
            p1_attacker,
            p1_move,
            p2_attacker,
            p2_move,
            config,
            p1_extra,
            p2_extra,
            combo_weight,
            &mut result,
        );
    }

    result
}

fn qc_combo_weight(p1: Option<bool>, p2: Option<bool>) -> f32 {
    let side = |o: Option<bool>| match o {
        Some(true) => 0.2,
        Some(false) => 0.8,
        None => 1.0,
    };
    side(p1) * side(p2)
}

#[allow(clippy::too_many_arguments)]
fn emit_singles_move_pair_branches_for_order(
    battle: &mut Battle,
    p1_attacker: PokemonHandle,
    p1_move: &Id,
    p2_attacker: PokemonHandle,
    p2_move: &Id,
    config: &BranchConfig,
    p1_extra_fractional: f32,
    p2_extra_fractional: f32,
    combo_weight: f32,
    result: &mut Vec<StateInstructions>,
) {
    let (p1_order, p2_order) = singles_move_order_keys_with_extras(
        battle,
        p1_attacker,
        p1_move,
        p2_attacker,
        p2_move,
        config,
        p1_extra_fractional,
        p2_extra_fractional,
    );

    if singles_move_order_tie(p1_order, p2_order) {
        generate_ordered_singles_move_pair_outcomes(
            battle,
            ordered_singles_move_pair(
                p1_attacker,
                p1_move,
                p2_attacker,
                p2_move,
                0.5 * combo_weight,
            ),
            config,
            result,
        );
        generate_ordered_singles_move_pair_outcomes(
            battle,
            ordered_singles_move_pair(
                p2_attacker,
                p2_move,
                p1_attacker,
                p1_move,
                0.5 * combo_weight,
            ),
            config,
            result,
        );
    } else if singles_move_order_prefers_first(p1_order, p2_order) {
        generate_ordered_singles_move_pair_outcomes(
            battle,
            ordered_singles_move_pair(p1_attacker, p1_move, p2_attacker, p2_move, combo_weight),
            config,
            result,
        );
    } else {
        generate_ordered_singles_move_pair_outcomes(
            battle,
            ordered_singles_move_pair(p2_attacker, p2_move, p1_attacker, p1_move, combo_weight),
            config,
            result,
        );
    }
}
