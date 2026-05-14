use super::*;
use crate::engine::core::ids::ID_UPROAR;

/// True if any on-field, non-fainted Pokemon has the Uproar volatile.
/// Uproar globally blocks sleep on all active Pokemon while it's up.
pub(crate) fn any_active_uproar(battle: &Battle) -> bool {
    battle.sides.iter().any(|side| {
        side.active.iter().filter_map(|idx| *idx).any(|active_idx| {
            let pkmn = &side.pokemon[active_idx];
            !pkmn.fainted && pkmn.hp > 0 && pkmn.has_volatile(&ID_UPROAR)
        })
    })
}

/// Allocation-free version of `active_holders_after`: invokes `f` for
/// each active pokemon handle in canonical order.
pub(crate) fn for_each_active_after(
    battle: &Battle,
    si: &StateInstructions,
    mut f: impl FnMut(PokemonHandle),
) {
    let any_slot_change = si
        .instruction_list
        .iter()
        .any(|i| matches!(i, Instruction::SetActiveSlot { .. }));
    if !any_slot_change {
        for (side_idx, side) in battle.sides.iter().enumerate() {
            for idx in side.active.iter().flatten() {
                f(PokemonHandle::new(side_idx, *idx));
            }
        }
        return;
    }

    let mut active = battle
        .sides
        .iter()
        .map(|side| side.active.clone())
        .collect::<Vec<_>>();
    for inst in &si.instruction_list {
        if let Instruction::SetActiveSlot {
            side, slot, new, ..
        } = inst
        {
            active[*side][*slot] = *new;
        }
    }
    for (side_idx, slots) in active.iter().enumerate() {
        for idx in slots.iter().flatten() {
            f(PokemonHandle::new(side_idx, *idx));
        }
    }
}

pub(crate) fn active_holders_after(battle: &Battle, si: &StateInstructions) -> Vec<PokemonHandle> {
    // Fast path: when the instruction list has no SetActiveSlot
    // mutation, skip the per-side Vec clones and read battle.sides
    // directly.
    let any_slot_change = si
        .instruction_list
        .iter()
        .any(|i| matches!(i, Instruction::SetActiveSlot { .. }));
    if !any_slot_change {
        let mut holders = Vec::with_capacity(4);
        for (side_idx, side) in battle.sides.iter().enumerate() {
            for idx in side.active.iter().flatten() {
                holders.push(PokemonHandle::new(side_idx, *idx));
            }
        }
        return holders;
    }

    let mut active = battle
        .sides
        .iter()
        .map(|side| side.active.clone())
        .collect::<Vec<_>>();
    for inst in &si.instruction_list {
        if let Instruction::SetActiveSlot {
            side, slot, new, ..
        } = inst
        {
            active[*side][*slot] = *new;
        }
    }

    let mut holders = Vec::with_capacity(4);
    for (side_idx, slots) in active.iter().enumerate() {
        for idx in slots.iter().flatten() {
            holders.push(PokemonHandle::new(side_idx, *idx));
        }
    }
    holders
}

pub(crate) fn active_handle_at_slot_after(
    battle: &Battle,
    si: &StateInstructions,
    side: usize,
    slot: usize,
) -> Option<PokemonHandle> {
    let mut active = battle.sides.get(side)?.active.get(slot).copied().flatten();
    for inst in &si.instruction_list {
        if let Instruction::SetActiveSlot {
            side: inst_side,
            slot: inst_slot,
            new,
            ..
        } = inst
        {
            if *inst_side == side && *inst_slot == slot {
                active = *new;
            }
        }
    }
    active.map(|index| PokemonHandle::new(side, index))
}

pub(crate) fn live_active_holders_on_side_after(
    battle: &Battle,
    si: &StateInstructions,
    side: usize,
) -> Vec<PokemonHandle> {
    active_holders_after(battle, si)
        .into_iter()
        .filter(|handle| handle.side == side)
        .filter(|&handle| {
            let (hp, _, fainted) = simulate_hp_after(battle, si, handle);
            !fainted && hp > 0
        })
        .collect()
}

pub(crate) fn can_switch_to_bench_after(
    battle: &Battle,
    si: &StateInstructions,
    holder: PokemonHandle,
) -> bool {
    let active_after = active_holders_after(battle, si)
        .into_iter()
        .filter(|h| h.side == holder.side)
        .map(|h| h.index)
        .collect::<Vec<_>>();
    if !active_after.contains(&holder.index) {
        return false;
    }
    (0..battle.sides[holder.side].pokemon.len()).any(|pi| {
        pi != holder.index
            && !battle.sides[holder.side].pokemon[pi].fainted
            && !active_after.contains(&pi)
    })
}
