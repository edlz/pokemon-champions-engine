use super::*;

pub(crate) fn append_trapped_trapper_volatiles(
    battle: &Battle,
    branch: &mut StateInstructions,
    source: PokemonHandle,
    target: PokemonHandle,
) {
    if source == target {
        return;
    }
    let (target_hp, _, target_fainted) = simulate_hp_after(battle, branch, target);
    if target_fainted || target_hp == 0 {
        return;
    }
    let (source_hp, _, source_fainted) = simulate_hp_after(battle, branch, source);
    if source_fainted || source_hp == 0 {
        return;
    }
    let target_pkmn = battle.get_pokemon(target);
    if target_pkmn
        .get_effective_types()
        .contains(&PokemonType::Ghost)
    {
        return;
    }

    if !simulate_volatile_present_after(battle, branch, target, &ID_TRAPPED) {
        let mut state = crate::effect::EffectState::new(ID_TRAPPED.clone());
        state.set(
            "source_side",
            crate::effect::EffectValue::Int(source.side as i64),
        );
        state.set(
            "source_index",
            crate::effect::EffectValue::Int(source.index as i64),
        );
        branch.push(Instruction::AddVolatile {
            pokemon: target,
            id: ID_TRAPPED.clone(),
            state,
        });
    }

    let existing_trapper = simulate_volatile_after(battle, branch, source, &ID_TRAPPER);
    let already_points_to_target = existing_trapper.as_ref().is_some_and(|state| {
        linked_trapper_target(state) == Some(target)
    });
    if !already_points_to_target {
        // Drop stale trapper before adding the new one so the end-of-turn
        // link-validity sweep does not tear down the freshly-added trapped.
        if let Some(state) = existing_trapper {
            branch.push(Instruction::RemoveVolatile {
                pokemon: source,
                id: ID_TRAPPER.clone(),
                state,
            });
        }
        let mut state = crate::effect::EffectState::new(ID_TRAPPER.clone());
        state.set(
            "target_side",
            crate::effect::EffectValue::Int(target.side as i64),
        );
        state.set(
            "target_index",
            crate::effect::EffectValue::Int(target.index as i64),
        );
        branch.push(Instruction::AddVolatile {
            pokemon: source,
            id: ID_TRAPPER.clone(),
            state,
        });
    }
}

pub(crate) fn linked_trapped_source(state: &crate::effect::EffectState) -> Option<PokemonHandle> {
    let side = state.get_int("source_side")? as usize;
    let index = state.get_int("source_index")? as usize;
    Some(PokemonHandle::new(side, index))
}

pub(crate) fn linked_trapper_target(state: &crate::effect::EffectState) -> Option<PokemonHandle> {
    let side = state.get_int("target_side")? as usize;
    let index = state.get_int("target_index")? as usize;
    Some(PokemonHandle::new(side, index))
}

pub(crate) fn pokemon_active_and_alive_after(
    battle: &Battle,
    si: &StateInstructions,
    active: &[PokemonHandle],
    handle: PokemonHandle,
) -> bool {
    if !active.contains(&handle) {
        return false;
    }
    if battle
        .sides
        .get(handle.side)
        .and_then(|side| side.pokemon.get(handle.index))
        .is_none()
    {
        return false;
    }
    let (hp, _, fainted) = simulate_hp_after(battle, si, handle);
    !fainted && hp > 0
}

pub(crate) fn trapped_link_is_valid(
    battle: &Battle,
    si: &StateInstructions,
    active: &[PokemonHandle],
    _target: PokemonHandle,
    trapped_state: &crate::effect::EffectState,
    _trapper_id: &Id,
) -> bool {
    // `trapped` survives as long as the source is on the field. A single
    // trapper can trap multiple targets across turns, so the back-pointer is
    // not required to match `target`.
    let Some(source) = linked_trapped_source(trapped_state) else {
        return false;
    };
    pokemon_active_and_alive_after(battle, si, active, source)
}

pub(crate) fn trapper_link_is_valid(
    battle: &Battle,
    si: &StateInstructions,
    active: &[PokemonHandle],
    source: PokemonHandle,
    trapper_state: &crate::effect::EffectState,
    trapped_id: &Id,
) -> bool {
    let Some(target) = linked_trapper_target(trapper_state) else {
        return false;
    };
    if !pokemon_active_and_alive_after(battle, si, active, target) {
        return false;
    }
    simulate_volatile_after(battle, si, target, trapped_id)
        .as_ref()
        .and_then(linked_trapped_source)
        == Some(source)
}

pub(crate) fn cleanup_broken_trapped_trapper_links(battle: &Battle, si: &mut StateInstructions) {
    // Fast path: skip allocating active-holder list + per-handle sims when
    // nothing on the field, and nothing pending in `si`, involves trap state.
    let any_active_trapped_or_trapper = battle.sides.iter().any(|side| {
        side.active.iter().any(|maybe| {
            maybe.is_some_and(|idx| {
                let p = &side.pokemon[idx];
                p.has_volatile(&ID_TRAPPED) || p.has_volatile(&ID_TRAPPER)
            })
        })
    });
    let any_branch_trapped_or_trapper = si.instruction_list.iter().any(|inst| {
        match inst {
            Instruction::AddVolatile { id, .. } | Instruction::RemoveVolatile { id, .. } => {
                id == &*ID_TRAPPED || id == &*ID_TRAPPER
            }
            Instruction::ClearVolatiles { .. } => true,
            _ => false,
        }
    });
    if !any_active_trapped_or_trapper && !any_branch_trapped_or_trapper {
        return;
    }

    let active = active_holders_after(battle, si);

    for &handle in active.iter() {
        let trapped_present =
            simulate_volatile_present_after(battle, si, handle, &ID_TRAPPED);
        let trapper_present =
            simulate_volatile_present_after(battle, si, handle, &ID_TRAPPER);
        if !trapped_present && !trapper_present {
            continue;
        }
        let holder_alive = pokemon_active_and_alive_after(battle, si, &active, handle);

        if trapped_present {
            if let Some(state) = simulate_volatile_after(battle, si, handle, &ID_TRAPPED) {
                if !holder_alive
                    || !trapped_link_is_valid(battle, si, &active, handle, &state, &ID_TRAPPER)
                {
                    si.push(Instruction::RemoveVolatile {
                        pokemon: handle,
                        id: ID_TRAPPED.clone(),
                        state,
                    });
                }
            }
        }

        if trapper_present {
            if let Some(state) = simulate_volatile_after(battle, si, handle, &ID_TRAPPER) {
                if !holder_alive
                    || !trapper_link_is_valid(battle, si, &active, handle, &state, &ID_TRAPPED)
                {
                    si.push(Instruction::RemoveVolatile {
                        pokemon: handle,
                        id: ID_TRAPPER.clone(),
                        state,
                    });
                }
            }
        }
    }
}

pub(crate) fn linked_attract_source(state: &crate::effect::EffectState) -> Option<PokemonHandle> {
    let side = state.get_int("source_side")? as usize;
    let index = state.get_int("source_index")? as usize;
    Some(PokemonHandle::new(side, index))
}

pub(crate) fn cleanup_broken_attract_links(battle: &Battle, si: &mut StateInstructions) {
    let any_active_attract = battle.sides.iter().any(|side| {
        side.active.iter().any(|maybe| {
            maybe.is_some_and(|idx| side.pokemon[idx].has_volatile(&ID_ATTRACT))
        })
    });
    let any_branch_attract = si.instruction_list.iter().any(|inst| {
        match inst {
            Instruction::AddVolatile { id, .. } | Instruction::RemoveVolatile { id, .. } => {
                id == &*ID_ATTRACT
            }
            Instruction::ClearVolatiles { .. } => true,
            _ => false,
        }
    });
    if !any_active_attract && !any_branch_attract {
        return;
    }

    let active = active_holders_after(battle, si);

    for &handle in active.iter() {
        if !simulate_volatile_present_after(battle, si, handle, &ID_ATTRACT) {
            continue;
        }
        let Some(state) = simulate_volatile_after(battle, si, handle, &ID_ATTRACT) else {
            continue;
        };
        let holder_alive = pokemon_active_and_alive_after(battle, si, &active, handle);
        let source_alive = linked_attract_source(&state)
            .is_some_and(|source| pokemon_active_and_alive_after(battle, si, &active, source));
        if !holder_alive || !source_alive {
            si.push(Instruction::RemoveVolatile {
                pokemon: handle,
                id: ID_ATTRACT.clone(),
                state,
            });
        }
    }
}
