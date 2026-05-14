use super::*;

pub(crate) fn instruction_list_switches_out(
    instructions: &[Instruction],
    source: PokemonHandle,
) -> bool {
    // Ally Switch and similar same-side slot swaps are not switch-outs:
    // the source pokemon is still active, just in a different slot.
    let ends_on_field = instructions.iter().any(|inst| {
        matches!(
            inst,
            Instruction::SetActiveSlot {
                side,
                new: Some(new_idx),
                ..
            } if *side == source.side && *new_idx == source.index
        )
    });
    if ends_on_field {
        return false;
    }
    instructions.iter().any(|inst| {
        matches!(
            inst,
            Instruction::SetActiveSlot {
                side,
                old: Some(old),
                new,
                ..
            } if *side == source.side && *old == source.index && *new != Some(source.index)
        )
    })
}

fn instruction_list_sets_move_result(instructions: &[Instruction], source: PokemonHandle) -> bool {
    instructions.iter().any(|inst| {
        matches!(
            inst,
            Instruction::SetMoveThisTurnResult { pokemon, .. } if *pokemon == source
        )
    })
}

fn instruction_list_sets_failed_move_result(
    instructions: &[Instruction],
    source: PokemonHandle,
) -> bool {
    instructions.iter().any(|inst| {
        matches!(
            inst,
            Instruction::SetMoveThisTurnResult {
                pokemon,
                new: Some(false),
                ..
            } if *pokemon == source
        )
    })
}

fn instruction_list_sets_last_move(instructions: &[Instruction], source: PokemonHandle) -> bool {
    instructions.iter().any(|inst| {
        matches!(
            inst,
            Instruction::SetLastMove { pokemon, .. } if *pokemon == source
        )
    })
}

fn instruction_list_sets_last_move_target_loc(
    instructions: &[Instruction],
    source: PokemonHandle,
) -> bool {
    instructions.iter().any(|inst| {
        matches!(
            inst,
            Instruction::SetLastMoveTargetLoc { pokemon, .. } if *pokemon == source
        )
    })
}

fn instruction_list_deducts_pp(instructions: &[Instruction], source: PokemonHandle) -> bool {
    instructions.iter().any(|inst| {
        matches!(
            inst,
            Instruction::DeductPP { pokemon, .. } if *pokemon == source
        )
    })
}

/// Only computes `failed_against_damage_immunity` if the cheap
/// instruction-list checks make it relevant — the damage-immunity check
/// runs the full damage formula.
pub(crate) fn instruction_list_marks_pre_execution_failure_lazy(
    instructions: &[Instruction],
    source: PokemonHandle,
    failed_against_damage_immunity: impl FnOnce() -> bool,
) -> bool {
    if !instruction_list_sets_failed_move_result(instructions, source) {
        return false;
    }
    if instruction_list_sets_last_move(instructions, source) {
        return false;
    }
    if instruction_list_deducts_pp(instructions, source) {
        return false;
    }
    !failed_against_damage_immunity()
}

pub(crate) fn move_bookkeeping_instructions(
    existing_instructions: &[Instruction],
    pokemon: &Pokemon,
    handle: PokemonHandle,
    move_id: &Id,
    target_loc: i8,
    result: Option<bool>,
) -> Vec<Instruction> {
    let mut instructions = Vec::new();
    if pokemon.last_move.as_ref() != Some(move_id)
        && !instruction_list_sets_last_move(existing_instructions, handle)
    {
        instructions.push(Instruction::SetLastMove {
            pokemon: handle,
            old: pokemon.last_move.clone(),
            new: Some(move_id.clone()),
        });
    }
    if pokemon.last_move_target_loc != Some(target_loc)
        && !instruction_list_sets_last_move_target_loc(existing_instructions, handle)
    {
        instructions.push(Instruction::SetLastMoveTargetLoc {
            pokemon: handle,
            old: pokemon.last_move_target_loc,
            new: Some(target_loc),
        });
    }
    match result {
        Some(false) => {
            if pokemon.move_this_turn_result != Some(false)
                && !instruction_list_sets_move_result(existing_instructions, handle)
            {
                instructions.push(Instruction::SetMoveThisTurnResult {
                    pokemon: handle,
                    old: pokemon.move_this_turn_result,
                    new: Some(false),
                });
            }
        }
        Some(true) => {
            if pokemon.move_this_turn_result != Some(false)
                && pokemon.move_this_turn_result != Some(true)
                && !instruction_list_sets_move_result(existing_instructions, handle)
            {
                instructions.push(Instruction::SetMoveThisTurnResult {
                    pokemon: handle,
                    old: pokemon.move_this_turn_result,
                    new: Some(true),
                });
            }
        }
        None => {}
    }
    if let Some(state) = pokemon.get_volatile(&ID_MICLEBERRY) {
        instructions.push(Instruction::RemoveVolatile {
            pokemon: handle,
            id: ID_MICLEBERRY.clone(),
            state: state.clone(),
        });
    }
    instructions
}

pub(crate) type MoveTurnState = (Option<Id>, Option<i8>, Option<bool>);

pub(crate) fn move_turn_state(pokemon: &Pokemon) -> MoveTurnState {
    (
        pokemon.last_move.clone(),
        pokemon.last_move_target_loc,
        pokemon.move_this_turn_result,
    )
}

pub(crate) fn restore_move_turn_state(
    battle: &mut Battle,
    pokemon: PokemonHandle,
    state: MoveTurnState,
) {
    let (last_move, last_move_target_loc, move_this_turn_result) = state;
    let pokemon = battle.get_pokemon_mut(pokemon);
    pokemon.last_move = last_move;
    pokemon.last_move_target_loc = last_move_target_loc;
    pokemon.move_this_turn_result = move_this_turn_result;
}

pub(crate) fn apply_move_turn_success_state(
    battle: &mut Battle,
    pokemon: PokemonHandle,
    move_id: &Id,
) {
    let pokemon = battle.get_pokemon_mut(pokemon);
    pokemon.last_move = Some(move_id.clone());
    pokemon.last_move_target_loc = Some(0);
    if pokemon.move_this_turn_result != Some(false) {
        pokemon.move_this_turn_result = Some(true);
    }
}
