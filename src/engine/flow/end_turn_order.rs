use super::*;

pub(crate) fn trick_room_applies_after(battle: &Battle, si: &StateInstructions) -> bool {
    simulate_pseudo_weather_after(battle, si, &ID_TRICKROOM)
        .and_then(|state| state.duration)
        .map(|duration| duration > 0)
        .unwrap_or(false)
}

/// Active handles in residual-event order: residualOrder ascending,
/// then speed (inverted under Trick Room), then insertion order.
pub(crate) fn active_handles_by_each_event_speed(
    battle: &Battle,
    si: &StateInstructions,
) -> Vec<PokemonHandle> {
    let mut handles: Vec<(usize, PokemonHandle, u8, u32)> = Vec::new();
    let trick_room = trick_room_applies_after(battle, si);
    for (side_idx, side) in battle.sides.iter().enumerate() {
        for maybe_active in &side.active {
            let Some(idx) = maybe_active else {
                continue;
            };
            let handle = PokemonHandle::new(side_idx, *idx);
            let (hp, _, fainted) = simulate_hp_after(battle, si, handle);
            if fainted || hp == 0 {
                continue;
            }
            let pokemon = battle.get_pokemon(handle);
            let status = simulate_status_kind_after(battle, si, handle);
            let residual_order = if pokemon
                .volatiles
                .contains_key(&*ID_LEECHSEED)
            {
                8
            } else {
                match status {
                    StatusCondition::Psn | StatusCondition::Tox => 9,
                    StatusCondition::Brn => 10,
                    _ => 10,
                }
            };
            handles.push((
                handles.len(),
                handle,
                residual_order,
                effective_speed_with_field(battle, pokemon, side_idx),
            ));
        }
    }

    handles.sort_by(
        |(left_insert_order, _, left_residual_order, left_speed),
         (right_insert_order, _, right_residual_order, right_speed)| {
            left_residual_order
                .cmp(right_residual_order)
                .then_with(|| {
                    if trick_room {
                        left_speed.cmp(right_speed)
                    } else {
                        right_speed.cmp(left_speed)
                    }
                })
                .then_with(|| left_insert_order.cmp(right_insert_order))
        },
    );
    handles
        .into_iter()
        .map(|(_, handle, _, _)| handle)
        .collect()
}

pub(crate) fn resolve_future_move_slot_conditions(battle: &Battle, si: &mut StateInstructions) {
    for (side_idx, side) in battle.sides.iter().enumerate() {
        for (slot, maybe_active) in side.active.iter().enumerate() {
            let Some(future_state) = side.get_slot_condition(slot, &ID_FUTUREMOVE).cloned() else {
                continue;
            };
            let dur = future_state.duration.unwrap_or(0);
            if dur > 1 {
                let mut new_state = future_state.clone();
                new_state.duration = Some(dur - 1);
                si.push(Instruction::SetSlotCondition {
                    side: side_idx,
                    slot,
                    id: ID_FUTUREMOVE.clone(),
                    old: Some(future_state),
                    new: Some(new_state),
                });
                continue;
            }

            si.push(Instruction::SetSlotCondition {
                side: side_idx,
                slot,
                id: ID_FUTUREMOVE.clone(),
                old: Some(future_state.clone()),
                new: None,
            });

            let Some(target_index) = maybe_active else {
                continue;
            };
            let target = PokemonHandle::new(side_idx, *target_index);
            let (target_hp, _, target_fainted) = simulate_hp_after(battle, si, target);
            let source_side = future_state
                .get_int("source_side")
                .map(|v| v as usize)
                .unwrap_or(side_idx ^ 1);
            let source_index = future_state
                .get_int("source_index")
                .map(|v| v as usize)
                .unwrap_or(0);
            let source = PokemonHandle::new(source_side, source_index);
            if target_fainted || target_hp == 0 || source == target {
                continue;
            }

            for (id, _) in active_protective_volatiles(battle.get_pokemon(target)) {
                push_remove_volatile_if_present(battle, si, target, id);
            }
            push_remove_volatile_if_present(battle, si, target, ID_ENDURE.clone());

            let move_id = future_state
                .get("move")
                .and_then(|value| value.as_str())
                .map(Id::new)
                .unwrap_or_else(|| Id::new("futuresight"));
            // Delayed Future Sight / Doom Desire still respects semi-
            // invulnerable targets and misses silently against them.
            if !crate::engine::flow::hit_helpers::move_hits_semi_invulnerable_target(
                battle, source, target, &move_id,
            ) {
                continue;
            }
            let Some((max_damage, max_crit_damage)) =
                calc_damage_range(battle, source, target, &move_id)
            else {
                continue;
            };
            let damage = if crit_rate(battle, source, target, &move_id) > 0.0 {
                max_crit_damage
            } else {
                max_damage
            };
            let actual = damage.min(target_hp);
            if actual == 0 {
                continue;
            }
            si.push(Instruction::Damage {
                pokemon: target,
                amount: actual,
            });
            if actual >= target_hp {
                si.push(Instruction::faint(
                    target,
                    battle.sides[target.side].current_slot(target.index),
                    battle.get_pokemon(target).boosts,
                ));
            }
        }
    }
}
