use crate::instruction::{Instruction, StateInstructions};

/// Weighted-sample one branch from `outcomes` given a `unit` value in
/// `[0, 1)`. Falls back to the highest-probability branch on numerical
/// drift past the cumulative sum.
pub(crate) fn pick_branch_by_unit(
    outcomes: &[StateInstructions],
    unit: f32,
) -> StateInstructions {
    if outcomes.is_empty() {
        return StateInstructions::default();
    }
    let total: f32 = outcomes.iter().map(|o| o.percentage.max(0.0)).sum();
    if total <= 0.0 {
        return outcomes
            .iter()
            .max_by(|a, b| a.percentage.partial_cmp(&b.percentage).unwrap_or(std::cmp::Ordering::Equal))
            .cloned()
            .unwrap_or_default();
    }
    let target = unit.clamp(0.0, 1.0 - f32::EPSILON) * total;
    let mut acc = 0.0;
    for outcome in outcomes {
        acc += outcome.percentage.max(0.0);
        if target <= acc {
            return outcome.clone();
        }
    }
    outcomes
        .iter()
        .max_by(|a, b| a.percentage.partial_cmp(&b.percentage).unwrap_or(std::cmp::Ordering::Equal))
        .cloned()
        .unwrap_or_default()
}

pub(crate) fn best_deterministic_branch(outcomes: &[StateInstructions]) -> StateInstructions {
    let total_damage = |branch: &StateInstructions| -> u32 {
        branch
            .instruction_list
            .iter()
            .map(|inst| match inst {
                Instruction::Damage { amount, .. } => *amount,
                _ => 0,
            })
            .sum()
    };
    let faint_count = |branch: &StateInstructions| -> usize {
        branch
            .instruction_list
            .iter()
            .filter(|inst| {
                matches!(
                    inst,
                    Instruction::SetFainted {
                        new_fainted: true,
                        ..
                    }
                )
            })
            .count()
    };

    outcomes
        .iter()
        .filter(|branch| branch.percentage > 0.0)
        .max_by(|a, b| {
            let a_key = (
                faint_count(a),
                a.instruction_list.len(),
                a.percentage.to_bits(),
                total_damage(a),
            );
            let b_key = (
                faint_count(b),
                b.instruction_list.len(),
                b.percentage.to_bits(),
                total_damage(b),
            );
            a_key.cmp(&b_key)
        })
        .cloned()
        .unwrap_or_default()
}

pub(crate) fn append_optional_instruction(
    si: &mut StateInstructions,
    instruction: &Option<Instruction>,
) {
    if let Some(instruction) = instruction {
        si.push(instruction.clone());
    }
}

fn prepend_optional_update(branches: &mut [StateInstructions], instruction: &Option<Instruction>) {
    if let Some(instruction) = instruction {
        for branch in branches {
            branch.instruction_list.insert(0, instruction.clone());
        }
    }
}

pub(crate) fn prepend_pre_move_updates(
    branches: &mut [StateInstructions],
    pre_move_cure: &Option<Instruction>,
    defrost_move_cure: &Option<Instruction>,
    pre_move_sleep_wake: &Option<Instruction>,
    pre_move_destiny_bond_clear: &Option<Instruction>,
    protean_instructions: &[Instruction],
    skip_protean_branches: usize,
) {
    prepend_optional_update(branches, pre_move_cure);
    prepend_optional_update(branches, defrost_move_cure);
    prepend_optional_update(branches, pre_move_sleep_wake);
    prepend_optional_update(branches, pre_move_destiny_bond_clear);
    if !protean_instructions.is_empty() {
        for branch in branches.iter_mut().skip(skip_protean_branches) {
            for (i, inst) in protean_instructions.iter().enumerate() {
                branch.instruction_list.insert(i, inst.clone());
            }
        }
    }
}

pub(crate) fn prepend_pre_execution_status_updates(
    branches: &mut [StateInstructions],
    pre_move_cure: &Option<Instruction>,
    pre_move_sleep_wake: &Option<Instruction>,
    pre_execution_destiny_bond_clear: &Option<Instruction>,
) {
    prepend_optional_update(branches, pre_move_cure);
    prepend_optional_update(branches, pre_move_sleep_wake);
    prepend_optional_update(branches, pre_execution_destiny_bond_clear);
}

pub(crate) fn prepend_instruction_list(
    branch: &mut StateInstructions,
    mut prefix: Vec<Instruction>,
) {
    if prefix.is_empty() {
        return;
    }
    prefix.reserve(branch.instruction_list.len());
    prefix.append(&mut branch.instruction_list);
    branch.instruction_list = prefix;
}

pub(crate) fn prepend_instruction_slice(branch: &mut StateInstructions, prefix: &[Instruction]) {
    if prefix.is_empty() {
        return;
    }
    let mut instructions = Vec::with_capacity(prefix.len() + branch.instruction_list.len());
    instructions.extend(prefix.iter().cloned());
    instructions.append(&mut branch.instruction_list);
    branch.instruction_list = instructions;
}

pub(crate) fn insert_instruction_list_at(
    branch: &mut StateInstructions,
    insert_at: usize,
    instructions: &[Instruction],
) {
    if instructions.is_empty() {
        return;
    }
    let insert_at = insert_at.min(branch.instruction_list.len());
    for inst in instructions.iter().rev() {
        branch.instruction_list.insert(insert_at, inst.clone());
    }
}

pub(crate) fn branch_with_percentage(percentage: f32) -> StateInstructions {
    // `with_capacity` regresses the hot path: many short branches pay
    // an unconditional alloc up front. Lazy default + push doublings
    // are faster.
    let mut branch = StateInstructions::new();
    branch.percentage = percentage;
    branch
}

pub(crate) fn branch_with_prefix(
    percentage: f32,
    prefix_instructions: &[Instruction],
) -> StateInstructions {
    let mut branch = branch_with_percentage(percentage);
    branch
        .instruction_list
        .extend(prefix_instructions.iter().cloned());
    branch
}

#[cfg(test)]
mod tests {
    use super::*;

    fn branch(p: f32, marker: u32) -> StateInstructions {
        let mut b = branch_with_percentage(p);
        b.push(Instruction::SetTurn { old: 0, new: marker });
        b
    }

    fn marker(b: &StateInstructions) -> u32 {
        b.instruction_list
            .iter()
            .find_map(|inst| match inst {
                Instruction::SetTurn { new, .. } => Some(*new),
                _ => None,
            })
            .unwrap_or(0)
    }

    #[test]
    fn pick_branch_by_unit_threshold_at_branch_boundary() {
        let outcomes = vec![branch(0.3, 1), branch(0.7, 2)];
        // Just below 0.3 cumulative -> first branch
        assert_eq!(marker(&pick_branch_by_unit(&outcomes, 0.299)), 1);
        // Right at 0.3 -> still the first branch (target <= acc)
        assert_eq!(marker(&pick_branch_by_unit(&outcomes, 0.30)), 1);
        // Above 0.3 -> second branch
        assert_eq!(marker(&pick_branch_by_unit(&outcomes, 0.301)), 2);
        assert_eq!(marker(&pick_branch_by_unit(&outcomes, 0.999)), 2);
    }

    #[test]
    fn pick_branch_by_unit_empirical_distribution_matches_probabilities() {
        // Pick 10000 times with a deterministic LCG over a 10/30/60 split.
        // Empirical bin counts should track 1000/3000/6000 ± 200.
        let outcomes = vec![branch(0.1, 1), branch(0.3, 2), branch(0.6, 3)];
        let mut state: u64 = 0xC0FFEE;
        let mut counts = [0u32; 3];
        for _ in 0..10_000 {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let bits = (state >> 40) as u32;
            let unit = bits as f32 / (1u32 << 24) as f32;
            let picked = pick_branch_by_unit(&outcomes, unit);
            counts[(marker(&picked) - 1) as usize] += 1;
        }
        let total: u32 = counts.iter().sum();
        assert_eq!(total, 10_000);
        // Within 2.5% absolute of the expected probabilities.
        let expected = [1000.0, 3000.0, 6000.0];
        for (i, &count) in counts.iter().enumerate() {
            let diff = (count as f32 - expected[i]).abs();
            assert!(
                diff <= 250.0,
                "bin {i}: count={count}, expected ~{}, diff={diff}",
                expected[i]
            );
        }
    }

    #[test]
    fn pick_branch_by_unit_handles_zero_total_probability() {
        // When all branches have zero probability we still return a
        // branch (highest-prob breaks ties to the first), rather than
        // panicking or returning the default.
        let outcomes = vec![branch(0.0, 1), branch(0.0, 2)];
        let picked = pick_branch_by_unit(&outcomes, 0.5);
        let m = marker(&picked);
        assert!(m == 1 || m == 2);
    }

    #[test]
    fn pick_branch_by_unit_normalizes_against_total_above_one() {
        // Engine code occasionally produces branches whose `percentage`
        // values sum to slightly more than 1 (rounding). The picker
        // multiplies by `total` so the cutoff lands inside the same
        // proportional split — empirical distribution still tracks
        // the relative weights.
        let outcomes = vec![branch(0.55, 1), branch(0.55, 2)];
        let mut state: u64 = 0xDEADBEEF;
        let mut counts = [0u32; 2];
        for _ in 0..2000 {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let bits = (state >> 40) as u32;
            let unit = bits as f32 / (1u32 << 24) as f32;
            let picked = pick_branch_by_unit(&outcomes, unit);
            counts[(marker(&picked) - 1) as usize] += 1;
        }
        let diff = (counts[0] as i32 - counts[1] as i32).abs();
        assert!(
            diff < 200,
            "expected 50/50 split, got {}/{} (diff={diff})",
            counts[0],
            counts[1]
        );
    }
}
