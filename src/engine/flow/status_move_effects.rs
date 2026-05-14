use super::spread::{
    append_spread_target_branches, apply_deferred_spread_effects, collect_spread_hit_context,
    finish_spread_working_branches, initial_spread_working_branches, spread_hit_short_circuit,
};
use super::*;

#[allow(invalid_reference_casting)]
#[inline(always)]
fn with_mut_battle<T>(battle: &Battle, f: impl FnOnce(&mut Battle) -> T) -> T {
    // SAFETY: `f` must apply and fully reverse every instruction it
    // touches; the public API stays immutable and a clone of the battle
    // state would be prohibitively expensive.
    let mutable_battle = unsafe { &mut *(battle as *const Battle as *mut Battle) };
    f(mutable_battle)
}

struct InstructedMoveContext {
    copied_move_id: Id,
    copied_move_data: MoveData,
    target_loc: i8,
    targets: Vec<PokemonHandle>,
    before_move_fails: bool,
    side_or_field_status: bool,
}

pub(crate) fn generate_instructed_multi_target_hit_outcomes(
    battle: &Battle,
    source: PokemonHandle,
    targets: &[PokemonHandle],
    move_id: &Id,
    config: &BranchConfig,
) -> Vec<StateInstructions> {
    with_mut_battle(battle, |battle| {
        generate_instructed_multi_target_hit_outcomes_impl(battle, source, targets, move_id, config)
    })
}

fn generate_instructed_multi_target_hit_outcomes_impl(
    battle: &mut Battle,
    source: PokemonHandle,
    targets: &[PokemonHandle],
    move_id: &Id,
    config: &BranchConfig,
) -> Vec<StateInstructions> {
    generate_multi_target_hit_outcomes_with_gem_tracking(
        battle, source, targets, move_id, config, None, false,
    )
}

pub(crate) fn generate_multi_target_hit_outcomes_with_gem_tracking(
    battle: &mut Battle,
    source: PokemonHandle,
    targets: &[PokemonHandle],
    move_id: &Id,
    config: &BranchConfig,
    same_move_gem_type: Option<PokemonType>,
    track_gem_from_previous_branches: bool,
) -> Vec<StateInstructions> {
    if let Some(outcomes) = spread_hit_short_circuit(battle, source, targets, move_id, config) {
        return outcomes;
    }

    let spread_context = collect_spread_hit_context(battle, move_id);
    let mut working = initial_spread_working_branches();
    if let Some(move_data) = battle.dex.get_move(move_id) {
        let attacker = battle.get_pokemon(source);
        let metronome_instructions =
            metronome_state_update_instructions(source, attacker, move_data, battle.turn);
        if !metronome_instructions.is_empty() {
            for (branch, _) in working.iter_mut() {
                prepend_instruction_slice(branch, &metronome_instructions);
            }
        }
    }

    for &tgt in targets {
        let mut next: Vec<SpreadWorkingBranch> = Vec::with_capacity(working.len() * 2);
        for (base, deferred_spicy_spray_burn) in &working {
            let gem_type = if let Some(gem_type) = same_move_gem_type {
                Some(gem_type)
            } else if track_gem_from_previous_branches {
                source_consumed_gem_type_in_branch(base, source)
            } else {
                None
            };

            battle.apply_instructions(&base.instruction_list);
            let tgt_branches = generate_hit_outcomes_with_spread_modifier(
                battle,
                source,
                tgt,
                move_id,
                config,
                Some(spread_context.damage_modifier),
                Some(&spread_context.friend_guard_allies),
                Some(spread_context.aura_state),
                false,
                gem_type,
            );
            battle.reverse_instructions(&base.instruction_list);
            append_spread_target_branches(
                battle,
                source,
                tgt,
                base,
                *deferred_spicy_spray_burn,
                &tgt_branches,
                &mut next,
            );
        }
        working = next;
    }

    working = apply_deferred_spread_effects(battle, source, targets, move_id, config, working);

    finish_spread_working_branches(working)
}

pub(crate) fn append_instructed_move_effects(
    battle: &Battle,
    instruct_user: PokemonHandle,
    target: PokemonHandle,
    si: &mut StateInstructions,
    config: &BranchConfig,
) {
    with_mut_battle(battle, |battle| {
        append_instructed_move_effects_impl(battle, instruct_user, target, si, config)
    })
}

fn append_instructed_move_effects_impl(
    battle: &mut Battle,
    instruct_user: PokemonHandle,
    target: PokemonHandle,
    si: &mut StateInstructions,
    config: &BranchConfig,
) {
    let instructed_target = battle.get_pokemon(target).clone();
    let Some(context) = instructed_move_context(battle, target, config, &instructed_target) else {
        return;
    };
    let outcomes = instructed_move_outcomes(battle, target, &context, config);
    if !context.before_move_fails {
        append_instructed_move_bookkeeping(&instructed_target, target, &context, si);
    }

    let mut best = best_deterministic_branch(&outcomes);
    if config.force_max_damage {
        for copied_target in &context.targets {
            append_forced_instruct_status_secondaries(
                battle,
                si,
                instruct_user,
                target,
                *copied_target,
                &context.copied_move_data,
                &mut best,
            );
        }
    }
    si.instruction_list.extend(best.instruction_list);
}

fn instructed_move_context(
    battle: &mut Battle,
    target: PokemonHandle,
    config: &BranchConfig,
    instructed_target: &Pokemon,
) -> Option<InstructedMoveContext> {
    let copied_move_id = instructed_target.last_move.clone()?;
    if copied_move_id.as_str() == "instruct" {
        return None;
    }

    let copied_move_data = battle.dex.get_move(&copied_move_id).cloned()?;
    if copied_move_data.flags.failinstruct {
        return None;
    }

    let copied_priority_counter_fails = matches!(
        copied_move_id.as_str(),
        "suckerpunch" | "thunderclap" | "upperhand"
    );
    let before_move_fails = copied_priority_counter_fails
        || move_fails_before_targeting_force_max(
            battle,
            target,
            instructed_target,
            &copied_move_data,
            config,
        );
    let target_loc = stored_charge_target_loc(battle, target, &copied_move_id)
        .unwrap_or(instructed_target.last_move_target_loc.unwrap_or(0));
    let mut targets =
        resolve_scripted_targets_for_move(battle, target, &copied_move_id, target_loc)
            .unwrap_or_else(|| {
                resolve_targets(battle, target, copied_move_data.target, target_loc)
            });

    if targets.len() == 1 {
        let redirected = redirect_target(
            battle,
            target,
            targets[0],
            copied_move_data.move_type,
            &copied_move_data,
        );
        targets = vec![redirected];
    }

    targets.retain(|handle| {
        let pokemon = battle.get_pokemon(*handle);
        !pokemon.fainted && pokemon.hp > 0
    });

    let side_or_field_status = copied_move_data.category == Category::Status
        && matches!(
            copied_move_data.target,
            MoveTarget::FoeSide
                | MoveTarget::AllySide
                | MoveTarget::AllyTeam
                | MoveTarget::All
                | MoveTarget::Scripted
        );

    Some(InstructedMoveContext {
        copied_move_id,
        copied_move_data,
        target_loc,
        targets,
        before_move_fails,
        side_or_field_status,
    })
}

fn instructed_move_outcomes(
    battle: &Battle,
    target: PokemonHandle,
    context: &InstructedMoveContext,
    config: &BranchConfig,
) -> Vec<StateInstructions> {
    if context.before_move_fails {
        return generate_before_move_only_outcomes(
            battle,
            MoveExecutionContext::new(target, &context.copied_move_data, 0, config),
            true,
        );
    }

    if context.side_or_field_status {
        let canonical_target = match context.copied_move_data.target {
            MoveTarget::FoeSide => context.targets.first().copied().unwrap_or_else(|| {
                let foe_side = 1 - target.side;
                let foe_idx = battle.sides[foe_side]
                    .active
                    .iter()
                    .flatten()
                    .copied()
                    .next()
                    .unwrap_or(0);
                PokemonHandle::new(foe_side, foe_idx)
            }),
            _ => target,
        };
        return generate_hit_outcomes(
            battle,
            target,
            canonical_target,
            &context.copied_move_id,
            config,
        );
    }

    if matches!(context.copied_move_data.target, MoveTarget::Self_) || context.targets.is_empty() {
        return generate_hit_outcomes(battle, target, target, &context.copied_move_id, config);
    }

    if context.targets.len() == 1 {
        return generate_hit_outcomes(
            battle,
            target,
            context.targets[0],
            &context.copied_move_id,
            config,
        );
    }

    if context.copied_move_data.category != Category::Status {
        return generate_instructed_multi_target_hit_outcomes(
            battle,
            target,
            &context.targets,
            &context.copied_move_id,
            config,
        );
    }

    generate_hit_outcomes(
        battle,
        target,
        context.targets[0],
        &context.copied_move_id,
        config,
    )
}

fn append_instructed_move_bookkeeping(
    instructed_target: &Pokemon,
    target: PokemonHandle,
    context: &InstructedMoveContext,
    si: &mut StateInstructions,
) {
    if context.copied_move_id.as_str() != "struggle" {
        if let Some(move_index) = instructed_target
            .move_slots
            .iter()
            .position(|slot| slot.id == context.copied_move_id)
        {
            si.push(Instruction::DeductPP {
                pokemon: target,
                move_index,
                amount: 1,
            });
            if !instructed_target.move_slots[move_index].used {
                si.push(Instruction::SetMoveSlotUsed {
                    pokemon: target,
                    move_index,
                    old: false,
                    new: true,
                });
            }
        }
    }
    if instructed_target.move_this_turn_result != Some(true) {
        si.push(Instruction::SetMoveThisTurnResult {
            pokemon: target,
            old: instructed_target.move_this_turn_result,
            new: Some(true),
        });
    }
    if instructed_target.last_move != Some(context.copied_move_id.clone()) {
        si.push(Instruction::SetLastMove {
            pokemon: target,
            old: instructed_target.last_move.clone(),
            new: Some(context.copied_move_id.clone()),
        });
    }
    if instructed_target.last_move_target_loc != Some(context.target_loc) {
        si.push(Instruction::SetLastMoveTargetLoc {
            pokemon: target,
            old: instructed_target.last_move_target_loc,
            new: Some(context.target_loc),
        });
    }
}

fn append_forced_instruct_status_secondaries(
    battle: &Battle,
    outer: &StateInstructions,
    instruct_user: PokemonHandle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_data: &MoveData,
    branch: &mut StateInstructions,
) {
    if !branch_has_direct_damage_to(branch, target) {
        return;
    }

    let attacker = battle.get_pokemon(source);
    let sheer_force_active = attacker.ability.as_str() == "sheerforce"
        && (move_data
            .secondaries
            .as_ref()
            .map(|ss| !ss.is_empty())
            .unwrap_or(false)
            || move_data.secondary.is_some()
            || move_data.has_sheer_force_boost);

    for sec in collect_move_secondaries(move_data, sheer_force_active) {
        let Some(status_str) = &sec.status else {
            continue;
        };
        let Some(status) = parse_status(status_str) else {
            continue;
        };
        if branch.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                Instruction::SetStatus {
                    pokemon,
                    new_status,
                    ..
                } if *pokemon == target && *new_status == status
            )
        }) {
            continue;
        }

        let mut combined = StateInstructions::new();
        if target == instruct_user {
            let target_pokemon = battle.get_pokemon(target);
            if target_pokemon.status == StatusCondition::Frz {
                combined.push(Instruction::SetStatus {
                    pokemon: target,
                    old_status: StatusCondition::Frz,
                    new_status: StatusCondition::None,
                    old_status_state: target_pokemon.status_state.clone(),
                    new_status_state: crate::effect::EffectState::default(),
                });
            }
        }
        combined
            .instruction_list
            .extend(outer.instruction_list.iter().cloned());
        combined
            .instruction_list
            .extend(branch.instruction_list.iter().cloned());

        let (current_status, current_status_state) =
            simulate_status_after(battle, &combined, target);
        if current_status != StatusCondition::None {
            continue;
        }

        let target_ability = simulate_ability_after(battle, &combined, target);
        let target_item = simulate_item_after(battle, &combined, target).0.clone();
        if source != target
            && (target_item.as_str() == "covertcloak"
                || (target_ability.as_str() == "shielddust"
                    && !attacker_mold_breaks_defender(battle.get_pokemon(source), move_data)))
        {
            continue;
        }

        if simulate_side_condition_after(battle, &combined, target.side, &ID_SAFEGUARD).is_some() {
            continue;
        }
        let blocked_by_sub = simulate_volatile_after(battle, &combined, target, &ID_SUBSTITUTE)
            .is_some()
            && !move_bypasses_target_substitute(battle, source, &move_data.id, move_data)
            && source != target;
        let terrain = simulate_terrain_kind_after(battle, &combined);
        if blocked_by_sub
            || status_blocked_by_ally_abilities(battle, target, source, status)
            || status_blocked_by_terrain_at(battle, target, status, terrain)
        {
            continue;
        }

        let mut effective_target = battle.get_pokemon(target).clone();
        effective_target.status = current_status;
        effective_target.status_state = current_status_state.clone();
        effective_target.ability = target_ability.clone();
        effective_target.item = target_item.clone();
        let source_ability_after = simulate_ability_after(battle, &combined, source);
        let source_has_corrosion = source_ability_after.as_str() == "corrosion";
        let mold_break = matches!(
            source_ability_after.as_str(),
            "moldbreaker" | "turboblaze" | "teravolt"
        );
        let weather = simulate_weather_kind_after(battle, &combined);
        if status_target_immune_full(
            &effective_target,
            status,
            move_data.move_type,
            weather,
            source_has_corrosion,
            mold_break,
        ) {
            continue;
        }

        branch.push(Instruction::SetStatus {
            pokemon: target,
            old_status: current_status,
            new_status: status,
            old_status_state: current_status_state,
            new_status_state: crate::engine::effects::status::fresh_status_state(status_str),
        });
        append_synchronize_after_status(battle, branch, source, target);
        apply_status_based_item_triggers(battle, branch);
    }
}

pub(crate) fn append_stockpile_effects(
    battle: &Battle,
    source: PokemonHandle,
    si: &mut StateInstructions,
) {
    let source_pokemon = battle.get_pokemon(source);
    let old_state = source_pokemon.get_volatile(&ID_STOCKPILE).cloned();
    let old_layers = old_state
        .as_ref()
        .and_then(|state| state.get_int("layers"))
        .unwrap_or(0);
    if old_layers >= 3 {
        return;
    }

    let before_len = si.instruction_list.len();
    let boosts = crate::stats::BoostsTable {
        def: 1,
        spd: 1,
        ..Default::default()
    };
    emit_boost_instruction(battle, source, source, &boosts, si);
    let mut def_changed = false;
    let mut spd_changed = false;
    for inst in &si.instruction_list[before_len..] {
        if let Instruction::SetBoosts { pokemon, old, new } = inst {
            if *pokemon == source {
                def_changed |= old.def != new.def;
                spd_changed |= old.spd != new.spd;
            }
        }
    }

    let mut new_state = old_state
        .as_ref()
        .cloned()
        .unwrap_or_else(|| crate::effect::EffectState::new(ID_STOCKPILE.clone()));
    new_state.set(
        "layers",
        crate::effect::EffectValue::Int((old_layers + 1).max(1)),
    );
    let old_def_counter = old_state
        .as_ref()
        .and_then(|state| state.get_int("def"))
        .unwrap_or(0);
    let old_spd_counter = old_state
        .as_ref()
        .and_then(|state| state.get_int("spd"))
        .unwrap_or(0);
    new_state.set(
        "def",
        crate::effect::EffectValue::Int(old_def_counter - if def_changed { 1 } else { 0 }),
    );
    new_state.set(
        "spd",
        crate::effect::EffectValue::Int(old_spd_counter - if spd_changed { 1 } else { 0 }),
    );

    if let Some(old_state) = old_state {
        si.push(Instruction::RemoveVolatile {
            pokemon: source,
            id: ID_STOCKPILE.clone(),
            state: old_state,
        });
        si.push(Instruction::AddVolatile {
            pokemon: source,
            id: ID_STOCKPILE.clone(),
            state: new_state,
        });
    } else {
        si.push(Instruction::AddVolatile {
            pokemon: source,
            id: ID_STOCKPILE.clone(),
            state: new_state,
        });
    }
}

fn transform_move_slots_from_target(
    target: &crate::pokemon::Pokemon,
) -> (Vec<crate::pokemon::MoveSlot>, Vec<Id>) {
    let move_slots = target
        .move_slots
        .iter()
        .map(|slot| crate::pokemon::MoveSlot {
            id: slot.id.clone(),
            move_index: slot.move_index,
            move_name: slot.move_name.clone(),
            pp: 5,
            maxpp: 5,
            target: slot.target.clone(),
            disabled: false,
            disabled_source: None,
            used: false,
        })
        .collect::<Vec<_>>();
    let base_moves = move_slots.iter().map(|slot| slot.id.clone()).collect();
    (move_slots, base_moves)
}

pub(crate) fn append_transform_effects(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    si: &mut StateInstructions,
) {
    if source == target {
        return;
    }
    let src = battle.get_pokemon(source);
    let tgt = battle.get_pokemon(target);
    if src.transformed || tgt.fainted || tgt.hp == 0 {
        return;
    }

    if src.species.id != tgt.species.id {
        si.push(Instruction::SetSpecies {
            pokemon: source,
            old_species: src.species.id.clone(),
            new_species: tgt.species.id.clone(),
        });
    }

    let mut copied_stats = tgt.stats;
    copied_stats.hp = src.stats.hp;
    if src.stats != copied_stats {
        si.push(Instruction::SetStats {
            pokemon: source,
            old: src.stats,
            new: copied_stats,
        });
    }
    if src.speed != tgt.speed {
        si.push(Instruction::SetSpeed {
            pokemon: source,
            old: src.speed,
            new: tgt.speed,
        });
    }
    if src.boosts != tgt.boosts {
        si.push(Instruction::SetBoosts {
            pokemon: source,
            old: src.boosts,
            new: tgt.boosts,
        });
    }
    if src.types != tgt.types {
        si.push(Instruction::SetTypes {
            pokemon: source,
            old: src.types.clone(),
            new: tgt.types.clone(),
        });
    }
    if src.added_type != tgt.added_type {
        si.push(Instruction::SetAddedType {
            pokemon: source,
            old: src.added_type,
            new: tgt.added_type,
        });
    }
    if src.ability != tgt.ability {
        si.push(Instruction::SetAbility {
            pokemon: source,
            old: src.ability.clone(),
            new: tgt.ability.clone(),
        });
    }

    let (new_move_slots, new_base_moves) = transform_move_slots_from_target(tgt);
    si.push(Instruction::SetMoveSlots {
        pokemon: source,
        old_move_slots: src.move_slots.clone(),
        new_move_slots,
        old_base_moves: src.base_moves.clone(),
        new_base_moves,
    });
    si.push(Instruction::SetTransformed {
        pokemon: source,
        old: src.transformed,
        new: true,
    });
}

pub(crate) fn append_failed_executed_move_result(
    si: &mut StateInstructions,
    source: PokemonHandle,
    pokemon: &Pokemon,
    move_id: &Id,
) {
    if pokemon.last_move.as_ref() != Some(move_id) {
        si.push(Instruction::SetLastMove {
            pokemon: source,
            old: pokemon.last_move.clone(),
            new: Some(move_id.clone()),
        });
    }
    append_pre_execution_failure(si, source, pokemon);
}

fn pure_self_boost_failure_marks_failed(move_data: &MoveData) -> bool {
    move_data.category == Category::Status
        && matches!(move_data.target, MoveTarget::Self_)
        && move_data.status.is_none()
        && move_data.volatile_status.is_none()
        && move_data.side_condition.is_none()
        && move_data.slot_condition.is_none()
        && move_data.pseudo_weather.is_none()
        && move_data.terrain.is_none()
        && move_data.weather.is_none()
        && move_data.heal.is_none()
        && !move_data.force_switch
        && move_data.self_switch.is_none()
        && move_data.selfdestruct.is_none()
}

fn mixed_boost_status_failure_marks_failed(move_data: &MoveData) -> bool {
    move_data.category == Category::Status
        && move_data.boosts.is_some()
        && (move_data.status.is_some() || move_data.volatile_status.is_some())
        && move_data.side_condition.is_none()
        && move_data.slot_condition.is_none()
        && move_data.pseudo_weather.is_none()
        && move_data.terrain.is_none()
        && move_data.weather.is_none()
        && move_data.heal.is_none()
        && !move_data.force_switch
        && move_data.self_switch.is_none()
        && move_data.selfdestruct.is_none()
}

fn existing_volatile_status_failure_marks_failed(move_data: &MoveData) -> bool {
    move_data.category == Category::Status
        && move_data.boosts.is_none()
        && move_data.status.is_none()
        && move_data.volatile_status.is_some()
        && move_data.side_condition.is_none()
        && move_data.slot_condition.is_none()
        && move_data.pseudo_weather.is_none()
        && move_data.terrain.is_none()
        && move_data.weather.is_none()
        && move_data.heal.is_none()
        && !move_data.force_switch
        && move_data.self_switch.is_none()
        && move_data.selfdestruct.is_none()
}

fn pure_weather_setter_failure_marks_failed(move_data: &MoveData) -> bool {
    move_data.category == Category::Status
        && move_data.weather.is_some()
        && move_data.boosts.is_none()
        && move_data.status.is_none()
        && move_data.volatile_status.is_none()
        && move_data.side_condition.is_none()
        && move_data.slot_condition.is_none()
        && move_data.pseudo_weather.is_none()
        && move_data.terrain.is_none()
        && move_data.heal.is_none()
        && !move_data.force_switch
        && move_data.self_switch.is_none()
        && move_data.selfdestruct.is_none()
}

pub(crate) fn apply_status_move_effects(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_data: &crate::dex::moves::MoveData,
    si: &mut StateInstructions,
    config: &BranchConfig,
    reflected_target_current_move: Option<&Id>,
) {
    if battle.game_type == crate::types::GameType::Singles
        && matches!(
            move_data.id.as_str(),
            "followme" | "ragepowder" | "spotlight"
        )
    {
        return;
    }

    if move_data.id.as_str() == "transform" {
        append_transform_effects(battle, source, target, si);
        return;
    }

    if move_data.id.as_str() == "painsplit" {
        let src = battle.get_pokemon(source);
        let tgt = battle.get_pokemon(target);
        if !tgt.fainted && tgt.hp > 0 {
            let avg = ((src.hp as u64 + tgt.hp as u64) / 2).max(1) as u32;
            let src_new = avg.min(src.maxhp);
            let tgt_new = avg.min(tgt.maxhp);
            if src_new != src.hp {
                si.push(Instruction::SetHp {
                    pokemon: source,
                    old: src.hp,
                    new: src_new,
                });
            }
            if tgt_new != tgt.hp {
                si.push(Instruction::SetHp {
                    pokemon: target,
                    old: tgt.hp,
                    new: tgt_new,
                });
            }
            apply_hp_based_item_triggers(battle, si);
        }
        return;
    }

    if move_data.id.as_str() == "destinybond" {
        if let Some(state) = battle.get_pokemon(source).volatiles.get(&*ID_DESTINYBOND).cloned() {
            si.push(Instruction::RemoveVolatile {
                pokemon: source,
                id: ID_DESTINYBOND.clone(),
                state,
            });
        } else {
            si.push(Instruction::AddVolatile {
                pokemon: source,
                id: ID_DESTINYBOND.clone(),
                state: crate::effect::EffectState::new(ID_DESTINYBOND.clone()),
            });
        }
        return;
    }

    if move_data.id.as_str() == "perishsong" {
        for (side_idx, side) in battle.sides.iter().enumerate() {
            for active_idx in &side.active {
                let Some(idx) = active_idx else { continue };
                let handle = PokemonHandle::new(side_idx, *idx);
                let pkmn = battle.get_pokemon(handle);
                if pkmn.fainted || pkmn.hp == 0 {
                    continue;
                }
                if pkmn.has_volatile(&ID_PERISHSONG) {
                    continue;
                }
                if pkmn.ability.as_str() == "soundproof" {
                    continue;
                }
                let mut state = crate::effect::EffectState::new(ID_PERISHSONG.clone());
                state.duration = Some(4);
                si.push(Instruction::AddVolatile {
                    pokemon: handle,
                    id: ID_PERISHSONG.clone(),
                    state,
                });
            }
        }
        return;
    }

    if matches!(move_data.target, crate::types::MoveTarget::AdjacentAlly) {
        let src_side = source.side;
        let has_ally = battle.sides[src_side]
            .active
            .iter()
            .filter_map(|a| *a)
            .any(|idx| idx != source.index);
        if !has_ally {
            return;
        }
    }
    // Howl / Life Dew etc. are pre-expanded into one execution per
    // recipient, so the live `target` is kept; only Self_ routes
    // generic effects back to `source`.
    let target_is_self = matches!(move_data.target, crate::types::MoveTarget::Self_);
    let effect_target = if target_is_self
        || (battle.game_type == crate::types::GameType::Singles
            && matches!(
                move_data.target,
                crate::types::MoveTarget::AdjacentAllyOrSelf
            )) {
        source
    } else {
        target
    };

    if move_data.id.as_str() == "acupressure" {
        let current_boosts = simulate_boosts_after(battle, si, effect_target);
        if let Some(boosts) = acupressure_boosts_for_first_uncapped_stat(current_boosts) {
            emit_boost_instruction(battle, effect_target, effect_target, &boosts, si);
        }
        return;
    }

    if move_data.id.as_str() == "roost" {
        let user = battle.get_pokemon(source);
        if user.hp >= user.maxhp {
            return;
        }
    }

    // onHit-only effects not captured in `move_data` fields.
    match move_data.id.as_str() {
        "defog" => {
            append_defog_effects(battle, source, target, si);
            finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
            return;
        }
        "block" | "meanlook" | "spiderweb" => {
            append_trapped_trapper_volatiles(battle, si, source, target);
            finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
            return;
        }
        "rest" => {
            let user = battle.get_pokemon(source);
            let mut effective_status = user.status;
            let mut effective_status_state = user.status_state.clone();
            if user.status == crate::types::StatusCondition::Slp
                && sleep_turns_after_before_move(user) <= 0 {
                    effective_status = crate::types::StatusCondition::None;
                    effective_status_state = crate::effect::EffectState::default();
                }
            // Rest fails at full HP BEFORE curing any non-sleep status.
            if effective_status == crate::types::StatusCondition::Slp || user.hp == user.maxhp {
                return;
            }
            let grounded = is_grounded(user);
            let terrain_blocks_sleep = grounded
                && matches!(
                    battle.field.terrain,
                    crate::types::Terrain::ElectricTerrain | crate::types::Terrain::MistyTerrain
                );
            let self_blocked = matches!(
                user.ability.as_str(),
                "insomnia" | "vitalspirit" | "sweetveil" | "comatose" | "purifyingsalt"
            );
            let ally_blocked = status_blocked_by_ally_abilities(
                battle,
                source,
                source,
                crate::types::StatusCondition::Slp,
            );
            // Uproar locks every active out of sleep while the move resolves.
            let uproar_active = any_active_uproar(battle);
            if terrain_blocks_sleep || self_blocked || ally_blocked || uproar_active {
                return;
            }

            let sleep_state = rest_sleep_status_state();
            si.push(Instruction::SetStatus {
                pokemon: source,
                old_status: effective_status,
                new_status: crate::types::StatusCondition::Slp,
                old_status_state: effective_status_state,
                new_status_state: sleep_state,
            });
            if user.hp < user.maxhp {
                si.push(Instruction::Heal {
                    pokemon: source,
                    amount: user.maxhp - user.hp,
                });
            }
            finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
            return;
        }
        "strengthsap" => {
            let tgt = battle.get_pokemon(target);
            // Fails outright (no heal) when target Atk is already at -6.
            if tgt.boosts.atk <= -6 {
                return;
            }
            let atk_drop = crate::stats::BoostsTable {
                atk: -1,
                ..Default::default()
            };
            emit_boost_instruction(battle, target, source, &atk_drop, si);
            let tgt = battle.get_pokemon(target);
            let atk_stat = current_unboosted_battle_stat(tgt, StatName::Atk) as u32;
            let atk_boosted = apply_stat_stage(atk_stat, tgt.boosts.atk);
            let src = battle.get_pokemon(source);
            if src.hp < src.maxhp {
                let cap = src.maxhp - src.hp;
                si.push(Instruction::Heal {
                    pokemon: source,
                    amount: atk_boosted.min(cap),
                });
            }
            finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
            return;
        }
        "spite" => {
            let target_pokemon = battle.get_pokemon(target);
            let Some(last_move) = target_pokemon.last_move.as_ref() else {
                append_pre_execution_failure(si, source, battle.get_pokemon(source));
                return;
            };
            if last_move.as_str() == "struggle" {
                append_pre_execution_failure(si, source, battle.get_pokemon(source));
                return;
            }
            let Some(move_index) = target_pokemon
                .move_slots
                .iter()
                .position(|slot| slot.id == *last_move && slot.pp > 0)
            else {
                append_pre_execution_failure(si, source, battle.get_pokemon(source));
                return;
            };
            let amount = target_pokemon.move_slots[move_index].pp.min(4) as u8;
            si.push(Instruction::DeductPP {
                pokemon: target,
                move_index,
                amount,
            });
            finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
            return;
        }
        "tidyup" => {
            append_tidy_up_effects(battle, source, si);
            return;
        }
        "skillswap" => {
            let src_ability = battle.get_pokemon(source).ability.clone();
            let tgt_ability = battle.get_pokemon(target).ability.clone();
            let src_flags = battle
                .dex
                .get_ability(&src_ability)
                .map(|a| a.flags.clone())
                .unwrap_or_default();
            let tgt_flags = battle
                .dex
                .get_ability(&tgt_ability)
                .map(|a| a.flags.clone())
                .unwrap_or_default();
            if src_flags.failskillswap
                || tgt_flags.failskillswap
                || src_flags.cantsuppress
                || tgt_flags.cantsuppress
            {
                return;
            }

            si.push(Instruction::SetAbility {
                pokemon: source,
                old: src_ability.clone(),
                new: tgt_ability.clone(),
            });
            append_libero_marker_clear_on_ability_loss(
                battle,
                si,
                source,
                &src_ability,
                &tgt_ability,
                !protean_instructions_for_move_use(battle, source, &move_data.id, move_data)
                    .is_empty(),
            );
            si.push(Instruction::SetAbility {
                pokemon: target,
                old: tgt_ability.clone(),
                new: src_ability.clone(),
            });
            append_libero_marker_clear_on_ability_loss(
                battle,
                si,
                target,
                &tgt_ability,
                &src_ability,
                false,
            );

            let mut source_after = battle.get_pokemon(source).clone();
            source_after.ability = tgt_ability;
            apply_switch_in_ability(battle, source.side, source, &source_after, si);

            let mut target_after = battle.get_pokemon(target).clone();
            target_after.ability = src_ability;
            apply_switch_in_ability(battle, target.side, target, &target_after, si);

            apply_boost_and_volatile_item_triggers(battle, si, Some(&move_data.id));
            apply_unburden_item_trigger(battle, si);
            return;
        }
        "entrainment" => {
            if source == target {
                return;
            }
            let src_ability = battle.get_pokemon(source).ability.clone();
            let tgt_ability = battle.get_pokemon(target).ability.clone();
            let src_flags = battle
                .dex
                .get_ability(&src_ability)
                .map(|a| a.flags.clone())
                .unwrap_or_default();
            let tgt_flags = battle
                .dex
                .get_ability(&tgt_ability)
                .map(|a| a.flags.clone())
                .unwrap_or_default();
            if src_ability == tgt_ability
                || src_flags.noentrain
                || src_flags.cantsuppress
                || tgt_flags.cantsuppress
                || tgt_ability.as_str() == "truant"
            {
                return;
            }

            si.push(Instruction::SetAbility {
                pokemon: target,
                old: tgt_ability,
                new: src_ability.clone(),
            });

            let mut target_after = battle.get_pokemon(target).clone();
            target_after.ability = src_ability;
            apply_switch_in_ability(battle, target.side, target, &target_after, si);
            apply_boost_and_volatile_item_triggers(battle, si, Some(&move_data.id));
            apply_unburden_item_trigger(battle, si);
            return;
        }
        "worryseed" | "simplebeam" => {
            let new_ability_id = if move_data.id.as_str() == "worryseed" {
                Id::new("insomnia")
            } else {
                Id::new("simple")
            };
            let tgt_ability = battle.get_pokemon(target).ability.clone();
            let tgt_flags = battle
                .dex
                .get_ability(&tgt_ability)
                .map(|a| a.flags.clone())
                .unwrap_or_default();
            if tgt_ability == new_ability_id
                || tgt_flags.cantsuppress
                || tgt_ability.as_str() == "truant"
            {
                return;
            }

            si.push(Instruction::SetAbility {
                pokemon: target,
                old: tgt_ability.clone(),
                new: new_ability_id.clone(),
            });

            let mut target_after = battle.get_pokemon(target).clone();
            target_after.ability = new_ability_id;
            apply_switch_in_ability(battle, target.side, target, &target_after, si);
            apply_boost_and_volatile_item_triggers(battle, si, Some(&move_data.id));
            apply_unburden_item_trigger(battle, si);
            return;
        }
        "roleplay" => {
            let src_ability = battle.get_pokemon(source).ability.clone();
            let tgt_ability = battle.get_pokemon(target).ability.clone();
            let tgt_flags = battle
                .dex
                .get_ability(&tgt_ability)
                .map(|a| a.flags.clone())
                .unwrap_or_default();
            let src_flags = battle
                .dex
                .get_ability(&src_ability)
                .map(|a| a.flags.clone())
                .unwrap_or_default();
            if src_ability == tgt_ability || tgt_flags.failroleplay || src_flags.cantsuppress {
                return;
            }

            si.push(Instruction::SetAbility {
                pokemon: source,
                old: src_ability,
                new: tgt_ability.clone(),
            });

            let mut source_after = battle.get_pokemon(source).clone();
            source_after.ability = tgt_ability;
            apply_switch_in_ability(battle, source.side, source, &source_after, si);
            apply_boost_and_volatile_item_triggers(battle, si, Some(&move_data.id));
            apply_unburden_item_trigger(battle, si);
            return;
        }
        "partingshot" => {
            // Switch-out fires only if at least one stat drop landed.
            let before_len = si.instruction_list.len();
            let drops = crate::stats::BoostsTable {
                atk: -1,
                spa: -1,
                ..Default::default()
            };
            emit_boost_instruction(battle, target, source, &drops, si);
            if si.instruction_list.len() == before_len {
                return;
            }
            finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
            return;
        }
        "healingwish" | "lunardance" => {
            if !can_self_switch(battle, source) {
                return;
            }
            let slot = battle.sides[source.side]
                .current_slot(source.index)
                .unwrap_or(0);
            let slot_condition_id = move_data.id.clone();
            let old = battle.sides[source.side]
                .get_slot_condition(slot, &slot_condition_id)
                .cloned();
            if old.is_some() {
                return;
            }
            let state = crate::effect::EffectState::new(slot_condition_id.clone());
            si.push(Instruction::SetSlotCondition {
                side: source.side,
                slot,
                id: slot_condition_id,
                old: None,
                new: Some(state),
            });

            let (hp, _, fainted) = simulate_hp_after(battle, si, source);
            if hp > 0 && !fainted {
                si.push(Instruction::Damage {
                    pokemon: source,
                    amount: hp,
                });
                si.push(Instruction::faint(
                    source,
                    battle.sides[source.side].current_slot(source.index),
                    battle.get_pokemon(source).boosts,
                ));
            }
            finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
            return;
        }
        "wish" => {
            // Slot condition fires at the end of NEXT turn (duration 2)
            // and heals whichever Pokemon occupies the slot then.
            let src = battle.get_pokemon(source);
            let wish_hp = (src.maxhp / 2).max(1);
            let slot = battle.sides[source.side]
                .current_slot(source.index)
                .unwrap_or(0);
            let old = battle.sides[source.side]
                .get_slot_condition(slot, &ID_WISH)
                .cloned();
            if old.is_some() {
                return;
            }
            let mut state = crate::effect::EffectState::new(ID_WISH.clone());
            state.duration = Some(2);
            state.set("hp", crate::effect::EffectValue::Int(wish_hp as i64));
            si.push(Instruction::SetSlotCondition {
                side: source.side,
                slot,
                id: ID_WISH.clone(),
                old: None,
                new: Some(state),
            });
            finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
            return;
        }
        "soak" => {
            let tgt = battle.get_pokemon(target);
            let already_water = tgt.types.len() == 1
                && tgt.types[0] == crate::types::PokemonType::Water;
            if already_water {
                return;
            }
            si.push(Instruction::SetTypes {
                pokemon: target,
                old: tgt.types.clone(),
                new: smallvec::smallvec![crate::types::PokemonType::Water],
            });
            finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
            return;
        }
        "magicpowder" => {
            let tgt = battle.get_pokemon(target);
            let new_types: crate::types::PokemonTypes =
                smallvec::smallvec![crate::types::PokemonType::Psychic];
            if tgt.types.as_slice() == new_types.as_slice() {
                return;
            }
            si.push(Instruction::SetTypes {
                pokemon: target,
                old: tgt.types.clone(),
                new: new_types,
            });
            finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
            return;
        }
        "reflecttype" => {
            let src = battle.get_pokemon(source);
            if matches!(src.species.name.as_str(), "Arceus" | "Silvally")
                || src.terastallized.is_some()
            {
                return;
            }

            let tgt = battle.get_pokemon(target);
            let mut new_types: crate::types::PokemonTypes = tgt
                .types
                .iter()
                .copied()
                .filter(|typing| *typing != crate::types::PokemonType::Unknown)
                .collect();
            if new_types.is_empty() {
                if tgt.added_type.is_some() {
                    new_types.push(crate::types::PokemonType::Normal);
                } else {
                    return;
                }
            }

            if src.types.as_slice() != new_types.as_slice() {
                si.push(Instruction::SetTypes {
                    pokemon: source,
                    old: src.types.clone(),
                    new: new_types,
                });
            }
            if src.added_type != tgt.added_type {
                si.push(Instruction::SetAddedType {
                    pokemon: source,
                    old: src.added_type,
                    new: tgt.added_type,
                });
            }
            finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
            return;
        }
        "substitute" => {
            let src = battle.get_pokemon(source);
            let cost = src.maxhp / 4;
            if src.hp <= cost || src.has_volatile(&ID_SUBSTITUTE) {
                if src.last_move.as_ref() != Some(&move_data.id) {
                    si.push(Instruction::SetLastMove {
                        pokemon: source,
                        old: src.last_move.clone(),
                        new: Some(move_data.id.clone()),
                    });
                }
                append_pre_execution_failure(si, source, src);
                return;
            }
            si.push(Instruction::Damage {
                pokemon: source,
                amount: cost,
            });
            let mut state = crate::effect::EffectState::new(ID_SUBSTITUTE.clone());
            state.set("hp", crate::effect::EffectValue::Int(cost as i64));
            si.push(Instruction::AddVolatile {
                pokemon: source,
                id: ID_SUBSTITUTE.clone(),
                state,
            });
            append_partial_trap_cleanup_after_substitute_start(battle, source, si);
            finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
            return;
        }
        "shedtail" => {
            // Shed Tail costs 50% max HP (not 25%) and forces a self-
            // switch; the incoming Pokemon inherits the substitute.
            if !can_self_switch(battle, source) {
                return;
            }
            let src = battle.get_pokemon(source);
            // `ceil(maxhp/2)` so odd max HP crosses the berry threshold
            // (matters for Sitrus/Gluttony on e.g. 397-HP Orthworm).
            let cost = src.maxhp.div_ceil(2);
            if src.hp <= cost || src.has_volatile(&ID_SUBSTITUTE) {
                return;
            }
            si.push(Instruction::Damage {
                pokemon: source,
                amount: cost,
            });
            // Substitute HP is the standard maxhp/4, not the 50% cost.
            let sub_hp = src.maxhp / 4;
            let mut state = crate::effect::EffectState::new(ID_SUBSTITUTE.clone());
            state.set("hp", crate::effect::EffectValue::Int(sub_hp as i64));
            si.push(Instruction::AddVolatile {
                pokemon: source,
                id: ID_SUBSTITUTE.clone(),
                state,
            });
            append_partial_trap_cleanup_after_substitute_start(battle, source, si);
            finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
            return;
        }
        "curse" => {
            let src = battle.get_pokemon(source);
            if src
                .types.contains(&crate::types::PokemonType::Ghost)
            {
                let tgt = battle.get_pokemon(target);
                if tgt.has_volatile(&ID_CURSE) {
                    return;
                }
                // Ghost Curse: 50% maxhp cost, applies curse volatile.
                let cost = (src.maxhp / 2).max(1);
                let actual = cost.min(src.hp);
                si.push(Instruction::Damage {
                    pokemon: source,
                    amount: actual,
                });
                if actual >= src.hp {
                    si.push(Instruction::faint(
                        source,
                        battle.sides[source.side].current_slot(source.index),
                        src.boosts,
                    ));
                }
                let mut state = crate::effect::EffectState::default();
                state.id = ID_CURSE.clone();
                si.push(Instruction::AddVolatile {
                    pokemon: target,
                    id: ID_CURSE.clone(),
                    state,
                });
                finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
                return;
            }
            // Non-Ghost Curse: +1 Atk / +1 Def / -1 Spe. Returning here
            // skips the generic `volatileStatus='curse'` path below.
            let boosts = crate::stats::BoostsTable {
                atk: 1,
                def: 1,
                spe: -1,
                ..Default::default()
            };
            emit_boost_instruction(battle, source, source, &boosts, si);
            finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
            return;
        }
        "lifedew" => {
            // MoveTarget::Allies pre-expands one execution per ally; heal
            // only the current target.
            if source != target
                && !move_hits_semi_invulnerable_target(battle, source, target, &move_data.id)
            {
                finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
                return;
            }
            let recipient = battle.get_pokemon(target);
            if !recipient.fainted && recipient.hp < recipient.maxhp {
                let heal = ((recipient.maxhp as u64 + 2) / 4) as u32;
                let actual = heal.min(recipient.maxhp - recipient.hp);
                si.push(Instruction::Heal {
                    pokemon: target,
                    amount: actual,
                });
            }
            finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
            return;
        }
        "lockon" | "mindreader" => {
            let vol_id = Id::new("lockon");
            let src = battle.get_pokemon(source);
            if src.has_volatile(&vol_id) {
                return;
            }
            let mut state = crate::effect::EffectState::default();
            state.id = vol_id.clone();
            state.duration = Some(2);
            state.set(
                "source_side",
                crate::effect::EffectValue::Int(target.side as i64),
            );
            state.set(
                "source_index",
                crate::effect::EffectValue::Int(target.index as i64),
            );
            si.push(Instruction::AddVolatile {
                pokemon: source,
                id: vol_id,
                state,
            });
            finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
            return;
        }
        "healpulse" => {
            let recipient = battle.get_pokemon(target);
            if !recipient.fainted && recipient.hp < recipient.maxhp {
                let source_pokemon = battle.get_pokemon(source);
                let heal = if source_pokemon.ability.as_str() == "megalauncher" {
                    battle.modify_rational(recipient.maxhp, 3, 4)
                } else {
                    recipient.maxhp.div_ceil(2)
                };
                let actual = heal.min(recipient.maxhp - recipient.hp);
                si.push(Instruction::Heal {
                    pokemon: target,
                    amount: actual,
                });
            }
            finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
            return;
        }
        "allyswitch" => {
            add_or_refresh_ally_switch_volatile(battle, source, si);
            let active = &battle.sides[source.side].active;
            let source_slot = battle.sides[source.side].current_slot(source.index);
            let ally_slot = source_slot.and_then(|source_slot| {
                active.iter().enumerate().find_map(|(slot, occupant)| {
                    if slot != source_slot && occupant.is_some() {
                        Some(slot)
                    } else {
                        None
                    }
                })
            });
            if let (Some(source_slot), Some(ally_slot)) = (source_slot, ally_slot) {
                if source_slot != ally_slot {
                    si.push(Instruction::SetActiveSlot {
                        side: source.side,
                        slot: source_slot,
                        old: active[source_slot],
                        new: active[ally_slot],
                        old_outgoing_state: None,
                        old_incoming_state: None,
                        set_switch_state: false,
                    });
                    si.push(Instruction::SetActiveSlot {
                        side: source.side,
                        slot: ally_slot,
                        old: active[ally_slot],
                        new: active[source_slot],
                        old_outgoing_state: None,
                        old_incoming_state: None,
                        set_switch_state: false,
                    });
                }
            }
            finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
            return;
        }
        "corrosivegas" => {
            let (target_item, target_last_item) = { let r = simulate_item_after(battle, si, target); (r.0.clone(), r.1.clone()) };
            if !target_item.is_empty() && item_can_be_taken_from_target_flat(battle, source, target)
            {
                si.push(Instruction::take_item(target, target_item.clone(), target_last_item.clone()));
            }
            finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
            return;
        }
        "trick" | "switcheroo" => {
            let src = battle.get_pokemon(source);
            let tgt = battle.get_pokemon(target);

            if tgt.ability.as_str() == "stickyhold" {
                return;
            }

            if src.item.is_empty() && tgt.item.is_empty() {
                return;
            }
            if (!src.item.is_empty() && !item_can_be_taken_flat(battle, source))
                || (!tgt.item.is_empty() && !item_can_be_taken_flat(battle, target))
            {
                return;
            }

            let src_item = src.item.clone();
            let tgt_item = tgt.item.clone();
            let src_last = src.last_item.clone();
            let tgt_last = tgt.last_item.clone();

            // Trick isn't a "consumption" — last_item stays unchanged.
            si.push(Instruction::SetItem {
                pokemon: source,
                old_item: src_item.clone(),
                new_item: tgt_item.clone(),
                old_last_item: src_last.clone(),
                new_last_item: src_last,
            });
            si.push(Instruction::SetItem {
                pokemon: target,
                old_item: tgt_item.clone(),
                new_item: src_item.clone(),
                old_last_item: tgt_last.clone(),
                new_last_item: tgt_last,
            });
            finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
            return;
        }
        "haze" => {
            let default_boosts = crate::stats::BoostsTable::default();
            for side_idx in 0..battle.sides.len() {
                for &maybe_idx in &battle.sides[side_idx].active {
                    if let Some(pi) = maybe_idx {
                        let handle = PokemonHandle::new(side_idx, pi);
                        let pkmn = &battle.sides[side_idx].pokemon[pi];
                        if !pkmn.fainted && pkmn.hp > 0 && pkmn.boosts != default_boosts {
                            si.push(Instruction::SetBoosts {
                                pokemon: handle,
                                old: pkmn.boosts,
                                new: default_boosts,
                            });
                        }
                    }
                }
            }
            finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
            return;
        }
        "instruct" => {
            append_instructed_move_effects(battle, source, target, si, config);
            return;
        }
        "stockpile" => {
            append_stockpile_effects(battle, source, si);
            finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
            return;
        }
        "swallow" => {
            let source_pokemon = battle.get_pokemon(source);
            let layers = source_pokemon
                .volatiles
                .get(&*ID_STOCKPILE)
                .and_then(|state| state.get_int("layers"))
                .unwrap_or(1)
                .clamp(1, 3);
            let heal_amount = match layers {
                1 => battle.modify(source_pokemon.maxhp, 0.25),
                2 => battle.modify(source_pokemon.maxhp, 0.5),
                _ => source_pokemon.maxhp,
            }
            .max(1);
            push_capped_heal_if_alive(battle, si, source, heal_amount);
            append_stockpile_consumption_after_move(battle, source, si);
            finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
            return;
        }
        _ => {}
    }

    // HP-cost self-boost fail check: Belly Drum / Fillet Away fail at
    // <=50% HP; Clangorous Soul at <=33% HP. The move emits no boost
    // and no HP cost on failure.
    let hp_cost_fails = match move_data.id.as_str() {
        "bellydrum" => {
            let pkmn = battle.get_pokemon(source);
            pkmn.hp <= pkmn.maxhp / 2 || pkmn.boosts.atk >= 6
        }
        "filletaway" => {
            let pkmn = battle.get_pokemon(source);
            pkmn.hp <= pkmn.maxhp / 2
        }
        "clangoroussoul" => {
            let pkmn = battle.get_pokemon(source);
            pkmn.hp <= pkmn.maxhp * 33 / 100 || pkmn.maxhp == 1
        }
        _ => false,
    };
    if hp_cost_fails {
        return;
    }

    if move_data.id.as_str() == "stuffcheeks" {
        let (item, last_item) = { let r = simulate_item_after(battle, si, source); (r.0.clone(), r.1.clone()) };
        let is_berry = battle
            .dex
            .get_item(&item)
            .is_some_and(|item| item.is_berry);
        if !is_berry {
            return;
        }

        let before = simulate_boosts_after(battle, si, source);
        let def_boost = crate::stats::BoostsTable {
            def: 2,
            ..Default::default()
        };
        emit_boost_instruction(battle, source, source, &def_boost, si);
        let after = simulate_boosts_after(battle, si, source);
        if after == before {
            return;
        }

        si.push(Instruction::consume_item(source, item.clone(), last_item.clone()));
        append_stolen_berry_eat(battle, si, source, &item);
        append_symbiosis_after_item_use(battle, si, source, &item);
        return;
    }

    // Self-boost moves whose stat changes only live in scripted onHit
    // logic. Belly Drum SETS atk to +6, so we emit a +12 delta and let
    // the standard clamp land it at +6 from any current stage.
    let scripted_self_boosts = match move_data.id.as_str() {
        "bellydrum" => Some(crate::stats::BoostsTable {
            atk: 12,
            ..Default::default()
        }),
        "growth"
            if matches!(
                effective_weather_for_current_move_user(battle, source),
                Weather::SunnyDay | Weather::DesolateLand
            ) =>
        {
            Some(crate::stats::BoostsTable {
                atk: 2,
                spa: 2,
                ..Default::default()
            })
        }
        _ => None,
    };

    let mut boost_changed = false;
    if let Some(boosts) = scripted_self_boosts.or(move_data.boosts) {
        let boost_source = if target_is_self {
            effect_target
        } else {
            source
        };
        let before_len = si.instruction_list.len();
        emit_boost_instruction(battle, effect_target, boost_source, &boosts, si);
        boost_changed = si.instruction_list.len() > before_len;
        if !boost_changed && pure_self_boost_failure_marks_failed(move_data) {
            append_failed_executed_move_result(
                si,
                source,
                battle.get_pokemon(source),
                &move_data.id,
            );
        }
        if move_data.id.as_str() == "memento" {
            // `selfdestruct: "ifHit"` — user faints on any connect, even
            // if stat drops were blocked by Clear Amulet/Body/Substitute.
            let user = battle.get_pokemon(source);
            if !user.fainted && user.hp > 0 {
                si.push(Instruction::Damage {
                    pokemon: source,
                    amount: user.hp,
                });
                si.push(Instruction::faint(
                    source,
                    battle.sides[source.side].current_slot(source.index),
                    user.boosts,
                ));
            }
        }
    }

    // HP cost emitted separately from the stat boost. Belly Drum and
    // Fillet Away cost 50%; Clangorous Soul costs 33%.
    let hp_cost_frac: Option<(u32, u32)> = match move_data.id.as_str() {
        "bellydrum" => Some((1, 2)),
        "clangoroussoul" => Some((33, 100)),
        "filletaway" => Some((1, 2)),
        "stuffcheeks" => None,
        _ => None,
    };
    if let Some((num, den)) = hp_cost_frac {
        let pkmn = battle.get_pokemon(source);
        let move_failed = si.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                Instruction::SetMoveThisTurnResult {
                    pokemon,
                    new: Some(false),
                    ..
                } if *pokemon == source
            )
        });
        if !move_failed && !pkmn.fainted && pkmn.hp > 0 {
            let cost = ((pkmn.maxhp as u64 * num as u64 / den as u64) as u32).max(1);
            let actual = cost.min(pkmn.hp);
            si.push(Instruction::Damage {
                pokemon: source,
                amount: actual,
            });
            if actual >= pkmn.hp {
                si.push(Instruction::faint(
                    source,
                    battle.sides[source.side].current_slot(source.index),
                    pkmn.boosts,
                ));
            }
        }
    }

    let mut status_changed = false;
    if let Some(status_str) = &move_data.status {
        if let Some(s) = parse_status(status_str) {
            let blocked_by_safeguard = battle.sides[effect_target.side]
                .side_conditions
                .contains_key(&ID_SAFEGUARD);
            let pkmn = battle.get_pokemon(effect_target);
            let blocked_by_terrain = status_blocked_by_terrain(battle, effect_target, s);
            let blocked_by_ally =
                status_blocked_by_ally_abilities(battle, effect_target, source, s);
            let src_corrosion = battle.get_pokemon(source).ability.as_str() == "corrosion";
            if !blocked_by_safeguard
                && !blocked_by_terrain
                && !blocked_by_ally
                && !status_target_immune_full(
                    pkmn,
                    s,
                    move_data.move_type,
                    battle.field.weather,
                    src_corrosion,
                    matches!(
                        battle.get_pokemon(source).ability.as_str(),
                        "moldbreaker" | "turboblaze" | "teravolt"
                    ),
                )
            {
                let state = crate::engine::effects::status::fresh_status_state(status_str);
                si.push(Instruction::SetStatus {
                    pokemon: effect_target,
                    old_status: pkmn.status,
                    new_status: s,
                    old_status_state: pkmn.status_state.clone(),
                    new_status_state: state,
                });
                status_changed = true;
                if effect_target != source {
                    append_synchronize_after_status(battle, si, source, effect_target);
                }
            }
        }
    }

    let mut volatile_changed = false;
    if let Some(vol_str) = &move_data.volatile_status {
        let vol_id = Id::new(vol_str);
        let pkmn = battle.get_pokemon(effect_target);
        let yawn_blocked = vol_str == "yawn"
            && (pkmn.status != crate::types::StatusCondition::None
                || battle.sides[effect_target.side]
                    .side_conditions
                    .contains_key(&ID_SAFEGUARD)
                || (matches!(
                    battle.field.terrain,
                    crate::types::Terrain::ElectricTerrain | crate::types::Terrain::MistyTerrain
                ) && is_grounded(pkmn))
                || status_target_immune_full(
                    pkmn,
                    crate::types::StatusCondition::Slp,
                    move_data.move_type,
                    battle.field.weather,
                    false,
                    false,
                )
                || status_blocked_by_ally_abilities(
                    battle,
                    effect_target,
                    source,
                    crate::types::StatusCondition::Slp,
                ));
        let blocked_by_ally = volatile_blocked_by_ally_abilities(battle, effect_target, &vol_id);
        let leech_seed_blocked_by_type = vol_str == "leechseed"
            && pkmn
                .get_effective_types().contains(&PokemonType::Grass);
        let safeguard_blocks_confusion = vol_str == "confusion"
            && battle.get_pokemon(source).ability.as_str() != "infiltrator"
            && battle.sides[effect_target.side]
                .side_conditions
                .contains_key(&ID_SAFEGUARD);
        let roost_blocked_by_full_hp = vol_str == "roost" && {
            let source_pokemon = battle.get_pokemon(source);
            source_pokemon.hp >= source_pokemon.maxhp
        };
        let attract_gender_blocked =
            vol_str == "attract" && attract_blocked_by_gender(battle.get_pokemon(source), pkmn);
        let mold_break = matches!(
            battle.get_pokemon(source).ability.as_str(),
            "moldbreaker" | "turboblaze" | "teravolt"
        );
        let oblivious_blocked = !mold_break
            && pkmn.ability.as_str() == "oblivious"
            && matches!(move_data.id.as_str(), "attract" | "captivate" | "taunt");
        let already_has_volatile = pkmn.has_volatile(&vol_id);
        if !already_has_volatile
            && !yawn_blocked
            && !blocked_by_ally
            && !leech_seed_blocked_by_type
            && !safeguard_blocks_confusion
            && !roost_blocked_by_full_hp
            && !attract_gender_blocked
            && !oblivious_blocked
        {
            let mut state = crate::effect::EffectState::default();
            state.id = vol_id.clone();
            let mut should_add =
                !(vol_str == "confusion" && move_target_blocks_confusion(battle, pkmn));
            if vol_str == "leechseed" {
                state.set(
                    "source_side",
                    crate::effect::EffectValue::Int(source.side as i64),
                );
                state.set(
                    "source_index",
                    crate::effect::EffectValue::Int(source.index as i64),
                );
                if let Some(src_slot) = battle.sides[source.side].current_slot(source.index) {
                    state.set(
                        "source_slot",
                        crate::effect::EffectValue::Int(src_slot as i64),
                    );
                }
            }
            match vol_str.as_str() {
                "encore" => {
                    let no_encore = [
                        "assist",
                        "copycat",
                        "encore",
                        "mefirst",
                        "metronome",
                        "mimic",
                        "mirrormove",
                        "naturespower",
                        "sketch",
                        "sleeptalk",
                        "struggle",
                        "transform",
                    ];
                    let last_move = reflected_target_current_move
                        .filter(|_| vol_str == "encore")
                        .or(pkmn.last_move.as_ref())
                        .map(|m| m.as_str().to_string());
                    let move_ok = last_move
                        .as_deref()
                        .map(|m| {
                            let mid = Id::new(m);
                            let slot = pkmn.move_slots.iter().find(|s| s.id == mid);
                            let has_pp = slot.map(|s| s.pp > 0).unwrap_or(false);
                            let failencore = slot
                                .and_then(|slot| move_data_for_slot(battle, slot))
                                .or_else(|| battle.dex.get_move(&mid))
                                .map(|md| md.flags.failencore)
                                .unwrap_or(false);
                            has_pp && !failencore
                        })
                        .unwrap_or(false);
                    let should_lock = last_move
                        .as_deref()
                        .map(|m| !no_encore.contains(&m) && !m.is_empty())
                        .unwrap_or(false)
                        && move_ok;
                    if let Some(forced_move) = last_move.filter(|_| should_lock) {
                        state.set("move", crate::effect::EffectValue::Str(forced_move));
                    } else {
                        should_add = false;
                    }
                }
                "disable" => {
                    let last_move = reflected_target_current_move
                        .map(|m| m.as_str().to_string())
                        .or_else(|| pkmn.last_move.as_ref().map(|m| m.as_str().to_string()));
                    let has_valid_last = last_move
                        .as_deref()
                        .map(|m| !m.is_empty() && m != "struggle")
                        .unwrap_or(false);
                    let last_move_has_pp = last_move
                        .as_deref()
                        .map(|m| move_slot_has_pp(pkmn, m))
                        .unwrap_or(false);
                    if let Some(disabled_move) =
                        last_move.filter(|_| has_valid_last && last_move_has_pp)
                    {
                        state.set("move", crate::effect::EffectValue::Str(disabled_move));
                    } else {
                        should_add = false;
                    }
                }
                "lockedmove" => {
                    state.set(
                        "move",
                        crate::effect::EffectValue::Str(move_data.id.as_str().to_string()),
                    );
                }
                _ => {}
            }
            let late_turn_bonus = singles_late_turn_volatile_bonus(pkmn)
                .max(u32::from(reflected_target_current_move.is_some()));
            state.duration = match vol_str.as_str() {
                "yawn" => Some(2),
                "taunt" => Some(3 + late_turn_bonus),
                "encore" => Some(3 + late_turn_bonus),
                "disable" => Some(4 + late_turn_bonus),
                "lockedmove" => Some(2),
                "endure" => Some(1),
                "healblock" => Some(5),
                "embargo" => Some(5),
                "telekinesis" => Some(3),
                "throatchop" => Some(2),
                "perishsong" => Some(4),
                "syrupbomb" => Some(4),
                "magnetrise" => Some(5),
                _ => None,
            };
            if should_add {
                if vol_str == "attract" {
                    state.set(
                        "source_side",
                        crate::effect::EffectValue::Int(source.side as i64),
                    );
                    state.set(
                        "source_index",
                        crate::effect::EffectValue::Int(source.index as i64),
                    );
                }
                if vol_str == "syrupbomb" {
                    state.set(
                        "source_side",
                        crate::effect::EffectValue::Int(source.side as i64),
                    );
                    state.set(
                        "source_index",
                        crate::effect::EffectValue::Int(source.index as i64),
                    );
                }
                si.push(Instruction::AddVolatile {
                    pokemon: effect_target,
                    id: vol_id,
                    state,
                });
                if vol_str == "attract" {
                    append_destiny_knot_reciprocal_attract(battle, si, effect_target, source);
                }
                volatile_changed = true;
                if is_stall_move_id(move_data.id.as_str()) {
                    add_or_refresh_stall_volatile(battle, si, effect_target);
                }
            }
        } else if already_has_volatile && existing_volatile_status_failure_marks_failed(move_data) {
            append_failed_executed_move_result(
                si,
                source,
                battle.get_pokemon(source),
                &move_data.id,
            );
        } else if vol_str == "attract" && attract_gender_blocked {
            append_pre_execution_failure(si, source, battle.get_pokemon(source));
        }
    }

    if !boost_changed
        && !status_changed
        && !volatile_changed
        && mixed_boost_status_failure_marks_failed(move_data)
    {
        append_failed_executed_move_result(si, source, battle.get_pokemon(source), &move_data.id);
    }

    // King's Shield reverts Aegislash-Blade to Shield forme.
    if move_data.id.as_str() == "kingsshield" {
        let src = battle.get_pokemon(source);
        if src.ability.as_str() == "stancechange"
            && (src.species.id.as_str() == "aegislashblade" || src.species.name.contains("Blade"))
        {
            let shield_id = Id::new("aegislash");
            if let Some(shield_species) = battle.dex.get_species(&shield_id) {
                let new_stats = if battle.use_vanilla_stats {
                    crate::stats::calc_all_stats_vanilla(
                        &shield_species.base_stats,
                        &src.set.evs,
                        &src.set.ivs,
                        src.set.nature,
                        battle.vanilla_level,
                    )
                } else {
                    crate::stats::calc_all_stats(
                        &shield_species.base_stats,
                        &src.set.evs,
                        src.set.nature,
                        false,
                    )
                };
                let mut updated = src.stats;
                updated.atk = new_stats.atk;
                updated.def = new_stats.def;
                updated.spa = new_stats.spa;
                updated.spd = new_stats.spd;
                updated.spe = new_stats.spe;
                if updated != src.stats {
                    si.push(Instruction::SetStats {
                        pokemon: source,
                        old: src.stats,
                        new: updated,
                    });
                    if updated.spe != src.stats.spe {
                        si.push(Instruction::SetSpeed {
                            pokemon: source,
                            old: src.stats.spe as u32,
                            new: updated.spe as u32,
                        });
                    }
                }
                si.push(Instruction::SetSpecies {
                    pokemon: source,
                    old_species: src.species.id.clone(),
                    new_species: shield_id,
                });
            }
        }
    }

    if let Some(heal_amount) = weather_recovery_heal_amount(battle, source, move_data.id.as_str()) {
        let pkmn = battle.get_pokemon(source);
        let cap = pkmn.maxhp.saturating_sub(pkmn.hp);
        let actual = heal_amount.min(cap);
        if actual > 0 {
            si.push(Instruction::Heal {
                pokemon: source,
                amount: actual,
            });
        }
    }

    // `move_data.heal` is [num, den]. Gen 5+ uses round, not floor.
    if let Some([n, d]) = move_data.heal {
        let pkmn = battle.get_pokemon(source);
        if d > 0 && pkmn.hp < pkmn.maxhp {
            let raw = pkmn.maxhp as u64 * n as u64;
            let heal_amount = ((raw + d as u64 / 2) / d as u64) as u32;
            let cap = pkmn.maxhp - pkmn.hp;
            let actual = heal_amount.min(cap);
            if actual > 0 {
                si.push(Instruction::Heal {
                    pokemon: source,
                    amount: actual,
                });
            }
        }
    }

    if let Some(sc_str) = &move_data.side_condition {
        let side_condition_allowed = sc_str != "auroraveil"
            || matches!(battle.effective_weather(), Weather::Hail | Weather::Snow);
        if !side_condition_allowed {
            append_pre_execution_failure(si, source, battle.get_pokemon(source));
            return;
        }
        let side_idx = match move_data.target {
            crate::types::MoveTarget::FoeSide => target.side,
            crate::types::MoveTarget::AllySide => source.side,
            _ => source.side,
        };
        let id = Id::new(sc_str);
        let mut side_condition_changed = false;
        if !battle.sides[side_idx].side_conditions.contains_key(&id) {
            let mut state = crate::effect::EffectState::default();
            state.id = id.clone();
            // Light Clay extends Reflect/Light Screen/Aurora Veil to 8 turns.
            let dur = match sc_str.as_str() {
                "stealthrock" | "spikes" | "toxicspikes" | "stickyweb" => None,
                "wideguard" | "quickguard" => Some(1),
                "tailwind" => Some(4),
                "reflect" | "lightscreen" | "auroraveil" => {
                    if battle.get_pokemon(source).item.as_str() == "lightclay" {
                        Some(8)
                    } else {
                        Some(5)
                    }
                }
                "safeguard" | "mist" | "luckychant" => Some(5),
                _ => Some(5),
            };
            state.duration = dur;
            if matches!(sc_str.as_str(), "spikes" | "toxicspikes") {
                state
                    .data_mut()
                    .insert("layers".to_string(), crate::effect::EffectValue::Int(1));
            }
            si.push(Instruction::SetSideCondition {
                side: side_idx,
                id,
                old: None,
                new: Some(state),
            });
            side_condition_changed = true;
            // Wide Guard / Quick Guard bump the stall counter only on a
            // fresh add. Mat Block is `stallingMove` but deliberately
            // excluded — including it would make Mat-Block-then-Protect
            // roll the 1/3 second-Protect chance.
            if matches!(move_data.id.as_str(), "wideguard" | "quickguard") {
                add_or_refresh_stall_volatile(battle, si, source);
            }
        } else if matches!(sc_str.as_str(), "spikes" | "toxicspikes") {
            let cap = if sc_str == "spikes" { 3 } else { 2 };
            let old_state = battle.sides[side_idx]
                .side_conditions
                .get(&id)
                .unwrap()
                .clone();
            let layers = old_state
                .get("layers")
                .and_then(|v| v.as_int())
                .unwrap_or(1);
            if (layers as u32) < cap {
                let mut new_state = old_state.clone();
                new_state.data_mut().insert(
                    "layers".to_string(),
                    crate::effect::EffectValue::Int(layers + 1),
                );
                si.push(Instruction::SetSideCondition {
                    side: side_idx,
                    id,
                    old: Some(old_state),
                    new: Some(new_state),
                });
                side_condition_changed = true;
            }
        }
        if !side_condition_changed {
            append_pre_execution_failure(si, source, battle.get_pokemon(source));
        }
    }

    // Move data uses camelCase ("RainDance"); normalize to lowercase id form.
    if let Some(w_str) = &move_data.weather {
        let normalized = w_str.to_lowercase();
        let normalized = normalized
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect::<String>();
        let new_weather = match normalized.as_str() {
            "sunnyday" => Weather::SunnyDay,
            "raindance" => Weather::RainDance,
            "sandstorm" => Weather::Sandstorm,
            "snow" | "snowscape" | "chillyreception" => Weather::Snow,
            "hail" => Weather::Hail,
            _ => Weather::None,
        };
        let (current_weather, current_weather_state) = simulate_weather_after(battle, si);
        let mut weather_changed = false;
        if new_weather != Weather::None
            && current_weather != new_weather
            && !weather_change_blocked_by_strong_weather(current_weather, new_weather)
        {
            let src_item = battle.get_pokemon(source).item.as_str();
            let state = weather_state_for(new_weather, w_str, src_item, Some(source));
            si.push(Instruction::SetWeather {
                old_weather: current_weather,
                new_weather,
                old_state: current_weather_state,
                new_state: state,
            });
            apply_forecast_for_weather_change(battle, new_weather, si);
            weather_changed = true;
        }
        if new_weather != Weather::None
            && !weather_changed
            && pure_weather_setter_failure_marks_failed(move_data)
        {
            append_failed_executed_move_result(
                si,
                source,
                battle.get_pokemon(source),
                &move_data.id,
            );
        }
    }

    if let Some(t_str) = &move_data.terrain {
        let normalized = t_str.to_lowercase();
        let normalized = normalized
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect::<String>();
        let new_terrain = match normalized.as_str() {
            "electricterrain" => Terrain::ElectricTerrain,
            "grassyterrain" => Terrain::GrassyTerrain,
            "mistyterrain" => Terrain::MistyTerrain,
            "psychicterrain" => Terrain::PsychicTerrain,
            _ => Terrain::None,
        };
        if new_terrain != Terrain::None && battle.field.terrain != new_terrain {
            let mut state = crate::effect::EffectState::default();
            state.id = Id::new(t_str);
            // Terrain Extender extends to 8 turns.
            let src_item = battle.get_pokemon(source).item.as_str();
            state.duration = Some(if src_item == "terrainextender" { 8 } else { 5 });
            si.push(Instruction::SetTerrain {
                old_terrain: battle.field.terrain,
                new_terrain,
                old_state: battle.field.terrain_state.clone(),
                new_state: state,
            });
        }
    }

    if let Some(pw_str) = &move_data.pseudo_weather {
        let id = Id::new(pw_str);
        if let Some(existing) = battle.field.pseudo_weather.get(&id) {
            let toggles_off = matches!(pw_str.as_str(), "trickroom" | "magicroom" | "wonderroom");
            if toggles_off {
                si.push(Instruction::SetPseudoWeather {
                    id,
                    old: Some(existing.clone()),
                    new: None,
                });
            }
        } else {
            let mut state = crate::effect::EffectState::default();
            state.id = id.clone();
            state.duration = Some(match pw_str.as_str() {
                "fairylock" => 2,
                "iondeluge" => 1,
                _ => 5,
            });
            si.push(Instruction::SetPseudoWeather {
                id,
                old: None,
                new: Some(state),
            });
        }
        apply_start_update_items(battle, si);
        // Magic Room ending re-enables items, so re-check pinch berries
        // for every active holder.
        if matches!(pw_str.as_str(), "magicroom") {
            crate::engine::effects::item_triggers::apply_hp_threshold_items_for_all_active(
                battle, si,
            );
        }
        apply_unburden_item_trigger(battle, si);
    }

    finalize_status_move_effects(battle, source, target, target_is_self, move_data, si);
}

pub(crate) fn append_tidy_up_effects(
    battle: &Battle,
    source: PokemonHandle,
    si: &mut StateInstructions,
) {
    for (side_idx, side) in battle.sides.iter().enumerate() {
        for active_idx in &side.active {
            let Some(idx) = active_idx else { continue };
            let handle = PokemonHandle::new(side_idx, *idx);
            let pokemon = battle.get_pokemon(handle);
            if let Some(state) = pokemon.get_volatile(&ID_SUBSTITUTE).cloned() {
                si.push(Instruction::RemoveVolatile {
                    pokemon: handle,
                    id: ID_SUBSTITUTE.clone(),
                    state,
                });
            }
        }
    }

    for (side_idx, side) in battle.sides.iter().enumerate() {
        for condition in [
            "spikes",
            "toxicspikes",
            "stealthrock",
            "stickyweb",
            "gmaxsteelsurge",
        ] {
            let id = Id::new(condition);
            if let Some(old) = side.side_conditions.get(&id).cloned() {
                si.push(Instruction::SetSideCondition {
                    side: side_idx,
                    id,
                    old: Some(old),
                    new: None,
                });
            }
        }
    }

    emit_boost_instruction(
        battle,
        source,
        source,
        &crate::stats::BoostsTable {
            atk: 1,
            spe: 1,
            ..Default::default()
        },
        si,
    );
}

pub(crate) fn append_defog_effects(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    si: &mut StateInstructions,
) {
    if !battle.get_pokemon(target).has_volatile(&ID_SUBSTITUTE) {
        emit_boost_instruction(
            battle,
            target,
            source,
            &crate::stats::BoostsTable {
                evasion: -1,
                ..Default::default()
            },
            si,
        );
    }

    for condition in [
        "reflect",
        "lightscreen",
        "auroraveil",
        "safeguard",
        "mist",
        "spikes",
        "toxicspikes",
        "stealthrock",
        "stickyweb",
        "gmaxsteelsurge",
    ] {
        let id = Id::new(condition);
        if let Some(old) = battle.sides[target.side].side_conditions.get(&id).cloned() {
            si.push(Instruction::SetSideCondition {
                side: target.side,
                id,
                old: Some(old),
                new: None,
            });
        }
    }

    for condition in [
        "spikes",
        "toxicspikes",
        "stealthrock",
        "stickyweb",
        "gmaxsteelsurge",
    ] {
        let id = Id::new(condition);
        if let Some(old) = battle.sides[source.side].side_conditions.get(&id).cloned() {
            si.push(Instruction::SetSideCondition {
                side: source.side,
                id,
                old: Some(old),
                new: None,
            });
        }
    }

    let (terrain, terrain_state) = simulate_terrain_after(battle, si);
    if terrain != Terrain::None {
        si.push(Instruction::SetTerrain {
            old_terrain: terrain,
            new_terrain: Terrain::None,
            old_state: terrain_state,
            new_state: crate::effect::EffectState::default(),
        });
    }
}

pub(crate) fn acupressure_boosts_for_first_uncapped_stat(
    boosts: BoostsTable,
) -> Option<BoostsTable> {
    for &stat in BoostName::all() {
        if boosts.get(stat) < 6 {
            let mut delta = BoostsTable::default();
            delta.set(stat, 2);
            return Some(delta);
        }
    }
    None
}

pub(crate) fn finalize_status_move_effects(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    target_is_self: bool,
    move_data: &crate::dex::moves::MoveData,
    si: &mut StateInstructions,
) {
    match move_data.id.as_str() {
        "speedswap" if !target_is_self => {
            let src = battle.get_pokemon(source);
            let tgt = battle.get_pokemon(target);
            if src.stats.spe != tgt.stats.spe {
                let mut src_stats = src.stats;
                let mut tgt_stats = tgt.stats;
                src_stats.spe = tgt.stats.spe;
                tgt_stats.spe = src.stats.spe;
                si.push(Instruction::SetStats {
                    pokemon: source,
                    old: src.stats,
                    new: src_stats,
                });
                si.push(Instruction::SetSpeed {
                    pokemon: source,
                    old: src.speed,
                    new: tgt.stats.spe as u32,
                });
                si.push(Instruction::SetStats {
                    pokemon: target,
                    old: tgt.stats,
                    new: tgt_stats,
                });
                si.push(Instruction::SetSpeed {
                    pokemon: target,
                    old: tgt.speed,
                    new: src.stats.spe as u32,
                });
            }
        }
        "psychup" if !target_is_self => {
            let src = battle.get_pokemon(source);
            let tgt = battle.get_pokemon(target);
            if src.boosts != tgt.boosts {
                si.push(Instruction::SetBoosts {
                    pokemon: source,
                    old: src.boosts,
                    new: tgt.boosts,
                });
            }
        }
        "powerswap" | "guardswap" if !target_is_self => {
            let src = battle.get_pokemon(source);
            let tgt = battle.get_pokemon(target);
            let mut src_boosts = src.boosts;
            let mut tgt_boosts = tgt.boosts;

            if move_data.id.as_str() == "powerswap" {
                src_boosts.atk = tgt.boosts.atk;
                src_boosts.spa = tgt.boosts.spa;
                tgt_boosts.atk = src.boosts.atk;
                tgt_boosts.spa = src.boosts.spa;
            } else {
                src_boosts.def = tgt.boosts.def;
                src_boosts.spd = tgt.boosts.spd;
                tgt_boosts.def = src.boosts.def;
                tgt_boosts.spd = src.boosts.spd;
            }

            if src_boosts != src.boosts {
                si.push(Instruction::SetBoosts {
                    pokemon: source,
                    old: src.boosts,
                    new: src_boosts,
                });
            }
            if tgt_boosts != tgt.boosts {
                si.push(Instruction::SetBoosts {
                    pokemon: target,
                    old: tgt.boosts,
                    new: tgt_boosts,
                });
            }
        }
        "guardsplit" | "powersplit" if !target_is_self => {
            let src = battle.get_pokemon(source);
            let tgt = battle.get_pokemon(target);
            let mut src_stats = src.stats;
            let mut tgt_stats = tgt.stats;

            if move_data.id.as_str() == "guardsplit" {
                let avg_def = ((current_unboosted_battle_stat(src, StatName::Def) as u32
                    + current_unboosted_battle_stat(tgt, StatName::Def) as u32)
                    / 2) as u16;
                let avg_spd = ((current_unboosted_battle_stat(src, StatName::SpD) as u32
                    + current_unboosted_battle_stat(tgt, StatName::SpD) as u32)
                    / 2) as u16;
                src_stats.def = avg_def;
                src_stats.spd = avg_spd;
                tgt_stats.def = avg_def;
                tgt_stats.spd = avg_spd;
            } else {
                let avg_atk = ((current_unboosted_battle_stat(src, StatName::Atk) as u32
                    + current_unboosted_battle_stat(tgt, StatName::Atk) as u32)
                    / 2) as u16;
                let avg_spa = ((current_unboosted_battle_stat(src, StatName::SpA) as u32
                    + current_unboosted_battle_stat(tgt, StatName::SpA) as u32)
                    / 2) as u16;
                src_stats.atk = avg_atk;
                src_stats.spa = avg_spa;
                tgt_stats.atk = avg_atk;
                tgt_stats.spa = avg_spa;
            }

            if src_stats != src.stats {
                si.push(Instruction::SetStats {
                    pokemon: source,
                    old: src.stats,
                    new: src_stats,
                });
            }
            if tgt_stats != tgt.stats {
                si.push(Instruction::SetStats {
                    pokemon: target,
                    old: tgt.stats,
                    new: tgt_stats,
                });
            }
        }
        _ => {}
    }

    apply_hp_based_item_triggers(battle, si);

    if let Some(self_sec) = &move_data.self_effect {
        apply_secondary_effect(battle, source, source, self_sec, move_data, si);
    }

    apply_status_based_item_triggers(battle, si);

    // Force switch / phazing must land BEFORE Throat Spray's hit check,
    // because the switch sets `move.hit` that the spray reads.
    if move_data.force_switch && !target_is_self && can_force_switch_target(battle, target) {
        force_switch_one(battle, target, si);
    }

    append_throat_spray_after_sound_move(battle, source, move_data, si);

    if move_data.self_switch.is_some() && can_self_switch(battle, source) {
        match self_switch_transfer_mode(&move_data.self_switch) {
            SelfSwitchTransfer::BatonPass => {
                force_switch_one_baton_pass_with_triggering_move(
                    battle,
                    source,
                    si,
                    Some(&move_data.id),
                );
            }
            SelfSwitchTransfer::ShedTail => {
                force_switch_one_shed_tail_with_triggering_move(
                    battle,
                    source,
                    si,
                    Some(&move_data.id),
                );
            }
            SelfSwitchTransfer::None => {
                force_switch_one_with_triggering_move(battle, source, si, Some(&move_data.id));
            }
        }
    }

    apply_boost_and_volatile_item_triggers(battle, si, Some(&move_data.id));
    apply_unburden_item_trigger(battle, si);
}
