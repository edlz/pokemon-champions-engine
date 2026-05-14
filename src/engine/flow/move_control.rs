use super::*;

pub(crate) fn first_turn_only_move_unusable(battle: &Battle, pokemon: &Pokemon) -> bool {
    pokemon.active_move_actions > 0 || battle.turn != pokemon.active_turn_started
}

pub(crate) fn forced_move_id(battle: &Battle, handle: PokemonHandle) -> Option<Id> {
    let pkmn = battle.get_pokemon(handle);
    for vol_id in [&*ID_ENCORE, &*ID_LOCKEDMOVE] {
        if let Some(state) = pkmn.get_volatile(vol_id) {
            if let Some(crate::effect::EffectValue::Str(forced)) = state.get("move") {
                return Some(Id::new(forced));
            }
        }
    }
    None
}

pub(crate) fn forced_move_slot_unusable(
    battle: &Battle,
    handle: PokemonHandle,
    forced_id: &Id,
) -> bool {
    let pkmn = battle.get_pokemon(handle);
    let move_slot_unusable = |forced_id: &Id| -> bool {
        if matches!(forced_id.as_str(), "fakeout" | "firstimpression")
            && first_turn_only_move_unusable(battle, pkmn)
        {
            return true;
        }
        let disabled_forced = pkmn
            .volatiles
            .get(&*ID_DISABLE)
            .and_then(|state| state.get("move"))
            .and_then(|value| value.as_str())
            .is_some_and(|disabled_move| disabled_move == forced_id.as_str());
        let slot_unusable = pkmn.move_slots.iter().any(|slot| {
            slot.id == *forced_id
                && (slot.disabled
                    || slot.pp == 0
                    || move_data_for_slot(battle, slot).is_some_and(|move_data| {
                        move_data.flags.cantusetwice
                            && pkmn.last_move.as_ref().is_some_and(|last| last == &slot.id)
                    }))
        });
        disabled_forced || slot_unusable
    };
    move_slot_unusable(forced_id)
}

pub(crate) fn redirect_forced_move_choice(
    battle: &Battle,
    handle: PokemonHandle,
    move_id: &Id,
) -> Id {
    if let Some(forced_id) = forced_move_id(battle, handle) {
        if move_id == &forced_id {
            let forced_has_pp = battle
                .get_pokemon(handle)
                .move_slots
                .iter()
                .any(|slot| slot.id == forced_id && slot.pp > 0);
            if forced_has_pp && !move_blocked_by_disable(battle, handle, &forced_id) {
                return forced_id;
            }
        }
        if forced_move_slot_unusable(battle, handle, &forced_id) {
            ID_STRUGGLE.clone()
        } else {
            forced_id
        }
    } else {
        move_id.clone()
    }
}

pub(crate) fn move_blocked_by_disable(
    battle: &Battle,
    handle: PokemonHandle,
    move_id: &Id,
) -> bool {
    // Pseudo-moves `recharge` and `struggle` aren't in the dex; a stale
    // Disable pointing at them would panic the dex lookup downstream.
    if matches!(move_id.as_str(), "recharge" | "struggle") {
        return false;
    }
    battle
        .get_pokemon(handle)
        .volatiles
        .get(&*ID_DISABLE)
        .and_then(|state| state.get("move"))
        .and_then(|value| value.as_str())
        .is_some_and(|disabled_move| disabled_move == move_id.as_str())
}

pub(crate) fn move_blocked_by_imprison(
    battle: &Battle,
    handle: PokemonHandle,
    move_id: &Id,
) -> bool {
    if !battle
        .get_pokemon(handle)
        .move_slots
        .iter()
        .any(|slot| slot.id == *move_id)
    {
        return false;
    }

    let foe_side = 1 - handle.side;
    battle.sides[foe_side]
        .active
        .iter()
        .filter_map(|idx| idx.map(|i| PokemonHandle::new(foe_side, i)))
        .any(|foe_handle| {
            let foe = battle.get_pokemon(foe_handle);
            !foe.fainted
                && foe.hp > 0
                && foe.has_volatile(&ID_IMPRISON)
                && foe.move_slots.iter().any(|slot| slot.id == *move_id)
        })
}

pub(crate) fn is_stall_move_id(move_id: &str) -> bool {
    // Mat Block is also a stalling move but is gated at the side-
    // condition path; including it here would double-gate.
    matches!(
        move_id,
        "protect"
            | "detect"
            | "endure"
            | "kingsshield"
            | "spikyshield"
            | "banefulbunker"
            | "obstruct"
            | "silktrap"
            | "burningbulwark"
            | "maxguard"
    )
}

pub(crate) fn move_requires_later_action(move_id: &str) -> bool {
    is_stall_move_id(move_id) || matches!(move_id, "wideguard" | "quickguard" | "matblock")
}

/// Current `stall` counter. Returns 1 when absent (next stall move
/// always succeeds: counter divisor = 1).
pub(crate) fn current_stall_counter(
    battle: &Battle,
    si: &StateInstructions,
    pokemon: PokemonHandle,
) -> i64 {
    simulate_volatile_after(battle, si, pokemon, &ID_STALL)
        .and_then(|state| state.get_int("counter"))
        .unwrap_or(1)
        .max(1)
}

/// Stall move failed the consecutive-Protect roll: delete the stall
/// volatile and resolve the move as failed.
pub(crate) fn append_stall_fail_instructions(
    battle: &Battle,
    si: &mut StateInstructions,
    pokemon: PokemonHandle,
    move_id: &Id,
) {
    push_remove_volatile_if_present(battle, si, pokemon, ID_STALL.clone());
    let pkmn = battle.get_pokemon(pokemon);
    crate::engine::flow::status_move_effects::append_failed_executed_move_result(
        si, pokemon, pkmn, move_id,
    );
}

pub(crate) fn add_or_refresh_stall_volatile(
    battle: &Battle,
    si: &mut StateInstructions,
    pokemon: PokemonHandle,
) {
    if let Some(old_state) = simulate_volatile_after(battle, si, pokemon, &ID_STALL) {
        let counter = old_state.get_int("counter").unwrap_or(3);
        let mut new_state = old_state.clone();
        new_state.set(
            "counter",
            crate::effect::EffectValue::Int((counter * 3).min(729)),
        );
        new_state.duration = Some(2);
        si.push(Instruction::RemoveVolatile {
            pokemon,
            id: ID_STALL.clone(),
            state: old_state,
        });
        si.push(Instruction::AddVolatile {
            pokemon,
            id: ID_STALL.clone(),
            state: new_state,
        });
    } else {
        let mut stall_state = crate::effect::EffectState::new(ID_STALL.clone());
        stall_state.set("counter", crate::effect::EffectValue::Int(3));
        stall_state.duration = Some(2);
        si.push(Instruction::AddVolatile {
            pokemon,
            id: ID_STALL.clone(),
            state: stall_state,
        });
    }
}

pub(crate) fn force_max_fractional_priority(
    battle: &Battle,
    handle: PokemonHandle,
    move_id: &Id,
    config: &BranchConfig,
) -> f32 {
    if !config.force_max_damage {
        return 0.0;
    }

    let move_is_status = battle
        .dex
        .get_move(move_id)
        .is_some_and(|move_data| move_data.category == Category::Status);
    let mut priority = 0.0;
    if battle.get_pokemon(handle).ability.as_str() == "quickdraw" && !move_is_status {
        priority += 0.1;
    }
    if battle.get_pokemon(handle).ability.as_str() == "stall" {
        priority -= 0.1;
    }
    if battle.get_pokemon(handle).ability.as_str() == "myceliummight" && move_is_status {
        priority -= 0.1;
    }

    if item_is_suppressed_now(battle, handle) {
        return priority;
    }

    match battle.get_pokemon(handle).item.as_str() {
        // Under force-max-damage, the Quick Claw roll collapses to success.
        "quickclaw" => priority += 0.1,
        "custapberry" if custap_berry_fractional_priority_applies(battle, handle, config) => {
            priority += 0.1
        }
        "fullincense" | "laggingtail" => priority -= 0.1,
        _ => {}
    }
    priority
}

/// Whether the 1/5 Quick Claw roll is even taken. Skipped when the
/// holder has Mycelium Might + status move, or when effective priority
/// is already > 0 (Quick Claw only bumps within/below the 0 bracket).
pub(crate) fn quick_claw_roll_eligible(
    battle: &Battle,
    handle: PokemonHandle,
    move_id: &Id,
    config: &BranchConfig,
) -> bool {
    if config.force_max_damage {
        return false;
    }
    let pokemon = battle.get_pokemon(handle);
    if pokemon.item.as_str() != "quickclaw" {
        return false;
    }
    if pokemon.fainted || pokemon.hp == 0 {
        return false;
    }
    if item_is_suppressed_now(battle, handle) {
        return false;
    }
    let Some(move_data) = battle.dex.get_move(move_id) else {
        return false;
    };
    if move_data.category == Category::Status && pokemon.ability.as_str() == "myceliummight" {
        return false;
    }
    if effective_priority(battle, move_id, pokemon) > 0 {
        return false;
    }
    true
}

pub(crate) fn custap_berry_fractional_priority_applies(
    battle: &Battle,
    handle: PokemonHandle,
    config: &BranchConfig,
) -> bool {
    if !config.force_max_damage || item_is_suppressed_now(battle, handle) {
        return false;
    }
    let pokemon = battle.get_pokemon(handle);
    if pokemon.item.as_str() != "custapberry" || pokemon.fainted || pokemon.hp == 0 {
        return false;
    }
    if opponent_has_unnerve(battle, handle.side) {
        return false;
    }
    if pokemon.ability.as_str() == "gluttony" {
        pokemon.hp * 2 <= pokemon.maxhp
    } else {
        pokemon.hp * 4 <= pokemon.maxhp
    }
}

pub(crate) fn custap_berry_activation_instructions(
    battle: &Battle,
    handle: PokemonHandle,
    config: &BranchConfig,
) -> StateInstructions {
    let mut si = StateInstructions::new();
    if !custap_berry_fractional_priority_applies(battle, handle, config) {
        return si;
    }
    let pokemon = battle.get_pokemon(handle);
    let item = pokemon.item.clone();
    si.push(Instruction::consume_item(
        handle,
        item.clone(),
        pokemon.last_item.clone(),
    ));
    append_symbiosis_after_item_use(battle, &mut si, handle, &item);
    si
}

pub(crate) fn default_target_loc_for_forced_move(
    battle: &Battle,
    source: PokemonHandle,
    move_id: &Id,
    current_target_loc: i8,
) -> i8 {
    let Some(move_data) = battle.dex.get_move(move_id) else {
        return current_target_loc;
    };

    match move_data.target {
        MoveTarget::Normal
        | MoveTarget::AdjacentFoe
        | MoveTarget::Any
        | MoveTarget::RandomNormal => {
            let foe_side = 1 - source.side;
            battle.sides[foe_side]
                .active
                .iter()
                .enumerate()
                .find_map(|(slot, active)| {
                    active
                        .map(|idx| PokemonHandle::new(foe_side, idx))
                        .filter(|handle| {
                            let p = battle.get_pokemon(*handle);
                            !p.fainted && p.hp > 0
                        })
                        .map(|_| (slot as i8) + 1)
                })
                .unwrap_or(current_target_loc)
        }
        _ => current_target_loc,
    }
}
