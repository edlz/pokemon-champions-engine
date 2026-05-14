use super::*;

pub(crate) fn move_data_for_slot<'a>(battle: &'a Battle, slot: &MoveSlot) -> Option<&'a MoveData> {
    slot.move_index
        .and_then(|index| battle.dex.get_move_by_index(index))
        .or_else(|| battle.dex.get_move(&slot.id))
}

pub(crate) fn append_move_pp_use_instructions(
    si: &mut StateInstructions,
    pokemon: &Pokemon,
    handle: PokemonHandle,
    move_id: &Id,
) {
    if move_id.as_str() == "struggle" {
        return;
    }
    let Some(move_index) = pokemon
        .move_slots
        .iter()
        .position(|slot| slot.id == *move_id)
    else {
        return;
    };
    si.push(Instruction::DeductPP {
        pokemon: handle,
        move_index,
        amount: 1,
    });
    if !pokemon.move_slots[move_index].used {
        si.push(Instruction::SetMoveSlotUsed {
            pokemon: handle,
            move_index,
            old: false,
            new: true,
        });
    }
}

pub(crate) fn selected_move_has_no_pp(pokemon: &Pokemon, move_id: &Id) -> bool {
    if move_id.as_str() == "struggle" {
        return false;
    }
    pokemon
        .move_slots
        .iter()
        .find(|slot| slot.id == *move_id)
        .is_some_and(|slot| slot.pp == 0)
}

pub(crate) fn move_slot_has_pp(pokemon: &Pokemon, move_id: &str) -> bool {
    pokemon
        .move_slots
        .iter()
        .find(|slot| slot.id.as_str() == move_id)
        .is_none_or(|slot| slot.pp > 0)
}
