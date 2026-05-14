use super::*;

pub(crate) fn spread_damage_modifier(move_id: &Id) -> (u64, u64) {
    if move_id.as_str() == "dragondarts" {
        (4096, 4096)
    } else {
        (3072, 4096)
    }
}

pub(crate) fn collect_spread_friend_guard_allies(battle: &Battle) -> Vec<PokemonHandle> {
    battle
        .sides
        .iter()
        .enumerate()
        .flat_map(|(side_idx, side)| {
            side.active.iter().filter_map(move |slot| {
                let idx = (*slot)?;
                let ally = &side.pokemon[idx];
                (!ally.fainted && ally.hp > 0 && ally.ability.as_str() == "friendguard")
                    .then_some(PokemonHandle::new(side_idx, idx))
            })
        })
        .collect()
}

pub(crate) fn collect_spread_hit_context(battle: &Battle, move_id: &Id) -> SpreadHitContext {
    SpreadHitContext {
        damage_modifier: spread_damage_modifier(move_id),
        friend_guard_allies: collect_spread_friend_guard_allies(battle),
        aura_state: collect_spread_aura_state(battle),
    }
}

pub(crate) fn sound_move_blocked_by_soundproof(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_data: &crate::dex::moves::MoveData,
) -> bool {
    if source == target || !move_data.flags.sound {
        return false;
    }
    if matches!(
        battle.get_pokemon(source).ability.as_str(),
        "moldbreaker" | "turboblaze" | "teravolt"
    ) {
        return false;
    }
    battle.get_pokemon(target).ability.as_str() == "soundproof"
}

pub(crate) fn apply_deferred_spread_effects(
    battle: &Battle,
    source: PokemonHandle,
    targets: &[PokemonHandle],
    move_id: &Id,
    config: &BranchConfig,
    mut working: Vec<SpreadWorkingBranch>,
) -> Vec<SpreadWorkingBranch> {
    let Some(move_data) = battle.dex.get_move(move_id) else {
        return working;
    };

    let attacker = battle.get_pokemon(source);
    let sheer_force_active = attacker.ability.as_str() == "sheerforce"
        && (move_data
            .secondaries
            .as_ref()
            .map(|ss| !ss.is_empty())
            .unwrap_or(false)
            || move_data.secondary.is_some()
            || move_data.has_sheer_force_boost);
    let deferred_secondaries: Vec<crate::dex::moves::SecondaryEffect> =
        collect_move_secondaries(move_data, sheer_force_active)
            .into_iter()
            .filter(|sec| secondary_is_deferred_after_spread(sec))
            .cloned()
            .collect();

    for sec in &deferred_secondaries {
        let raw_chance = sec.chance.unwrap_or(100).min(100) as f32 / 100.0;
        let chance = if config.force_max_damage {
            1.0
        } else {
            raw_chance
        };
        for &target in targets {
            let mut next: Vec<SpreadWorkingBranch> = Vec::with_capacity(working.len() * 2);
            for (base, deferred_spicy_spray_burn) in working {
                let (hp, _, fainted) = simulate_hp_after(battle, &base, target);
                if fainted || hp == 0 || !branch_has_direct_damage_to(&base, target) {
                    next.push((base, deferred_spicy_spray_burn));
                    continue;
                }
                // Eject Button / Red Card may have switched the target out;
                // skip so the deferred boost/status doesn't land on the bench
                // replacement slot.
                let current_slot = battle.sides[target.side]
                    .current_slot(target.index)
                    .unwrap_or(0);
                let still_on_slot =
                    crate::engine::state::state_queries::active_handle_at_slot_after(
                        battle,
                        &base,
                        target.side,
                        current_slot,
                    )
                    .is_some_and(|handle| handle.index == target.index);
                if !still_on_slot {
                    next.push((base, deferred_spicy_spray_burn));
                    continue;
                }
                if chance < 1.0 {
                    let mut skip = base.clone();
                    skip.percentage *= 1.0 - chance;
                    next.push((skip, deferred_spicy_spray_burn));
                }
                let mut trigger = base;
                trigger.percentage *= chance;
                apply_secondary_effect(battle, target, source, sec, move_data, &mut trigger);
                append_synchronize_after_status(battle, &mut trigger, source, target);
                apply_status_based_item_triggers(battle, &mut trigger);
                apply_boost_and_volatile_item_triggers(battle, &mut trigger, Some(move_id));
                apply_unburden_item_trigger(battle, &mut trigger);
                next.push((trigger, deferred_spicy_spray_burn));
            }
            working = next;
        }
    }

    working = apply_deferred_spread_contact_reactions(
        battle, source, targets, move_id, move_data, config, working,
    );

    for (branch, _) in &mut working {
        append_deferred_ko_ability_effects_after_spread(battle, source, targets, branch);
        append_deferred_sand_spit_after_spread(battle, targets, branch);
        append_life_orb_after_spread_damage(battle, source, targets, move_data, branch);
        append_shell_bell_after_spread_damage(battle, source, targets, branch);
    }

    for (branch, deferred_spicy_spray_burn) in &mut working {
        if !branch.instruction_list.is_empty() {
            if *deferred_spicy_spray_burn {
                append_deferred_spicy_spray_burn_after_spread(battle, source, branch);
            }
            append_move_self_after_effects(battle, source, move_data, branch);
            append_throat_spray_after_sound_move(battle, source, move_data, branch);
        }
        append_charge_consumption_after_electric_move(battle, source, move_id, move_data, branch);
    }

    working
}

fn apply_deferred_spread_contact_reactions(
    battle: &Battle,
    source: PokemonHandle,
    targets: &[PokemonHandle],
    move_id: &Id,
    move_data: &crate::dex::moves::MoveData,
    config: &BranchConfig,
    mut working: Vec<SpreadWorkingBranch>,
) -> Vec<SpreadWorkingBranch> {
    for &target in targets {
        let mut next: Vec<SpreadWorkingBranch> = Vec::with_capacity(working.len() * 2);
        for (base, deferred_spicy_spray_burn) in working {
            if !branch_has_direct_damage_to(&base, target) {
                next.push((base, deferred_spicy_spray_burn));
                continue;
            }

            let mut branches = vec![base];
            if move_data.flags.contact {
                branches = apply_contact_status_ability_branches(
                    battle,
                    source,
                    target,
                    move_data,
                    branches,
                    config.force_max_damage,
                    None,
                );
                branches = apply_effect_spore_branches(
                    battle,
                    source,
                    target,
                    move_data,
                    branches,
                    config.force_max_damage,
                );
                branches = apply_cute_charm_branches(
                    battle,
                    source,
                    target,
                    branches,
                    config.force_max_damage,
                );
            }
            branches = apply_cursed_body_branches(
                battle,
                source,
                target,
                move_id,
                branches,
                config.force_max_damage,
            );
            for branch in branches.iter_mut() {
                apply_status_based_item_triggers(battle, branch);
            }
            for branch in branches {
                next.push((branch, deferred_spicy_spray_burn));
            }
        }
        working = next;
    }

    working
}

fn append_deferred_sand_spit_after_spread(
    battle: &Battle,
    targets: &[PokemonHandle],
    branch: &mut StateInstructions,
) {
    use crate::types::Weather;

    for &target in targets {
        if !branch_has_direct_damage_to(branch, target) {
            continue;
        }
        let pkmn = battle.get_pokemon(target);
        if pkmn.ability.as_str() != "sandspit" {
            continue;
        }
        let (current_weather, current_weather_state) =
            crate::engine::state::state_after::simulate_weather_after(battle, branch);
        if current_weather == Weather::Sandstorm {
            continue;
        }
        if crate::engine::combat::weather_terrain::weather_change_blocked_by_strong_weather(
            current_weather,
            Weather::Sandstorm,
        ) {
            continue;
        }
        let state = crate::engine::combat::weather_terrain::weather_state_for(
            Weather::Sandstorm,
            "sandstorm",
            pkmn.item.as_str(),
            Some(target),
        );
        branch.push(Instruction::SetWeather {
            old_weather: current_weather,
            new_weather: Weather::Sandstorm,
            old_state: current_weather_state,
            new_state: state,
        });
        crate::engine::combat::weather_terrain::apply_forecast_for_weather_change(
            battle,
            Weather::Sandstorm,
            branch,
        );
        break; // Only one Sand Storm set per spread — first Sand Spit holder wins.
    }
}

fn append_deferred_ko_ability_effects_after_spread(
    battle: &Battle,
    source: PokemonHandle,
    targets: &[PokemonHandle],
    branch: &mut StateInstructions,
) {
    let knocked_out_targets: Vec<PokemonHandle> = targets
        .iter()
        .copied()
        .filter(|target| {
            let (hp, _, fainted) = simulate_hp_after(battle, branch, *target);
            (fainted || hp == 0) && branch_has_direct_damage_to(branch, *target)
        })
        .collect();
    if knocked_out_targets.is_empty() {
        return;
    }

    let (atk_hp_now, _, atk_fainted_now) = simulate_hp_after(battle, branch, source);
    let attacker_alive = atk_hp_now > 0 && !atk_fainted_now;
    let foe_side_has_pokemon_left =
        side_has_available_pokemon_after(battle, branch, 1 - source.side);
    if attacker_alive && foe_side_has_pokemon_left {
        let atk_ability = battle.get_pokemon(source).ability.clone();
        let ko_boost: Option<crate::stats::BoostsTable> = match atk_ability.as_str() {
            "moxie" | "chillingneigh" | "asonechillingneigh" | "asoneglastrier" => {
                Some(crate::stats::BoostsTable {
                    atk: 1,
                    ..Default::default()
                })
            }
            "grimneigh" | "asonegrimneigh" | "asonespectrier" => Some(crate::stats::BoostsTable {
                spa: 1,
                ..Default::default()
            }),
            "beastboost" => {
                let pkmn = battle.get_pokemon(source);
                let stats_order = [
                    (
                        current_unboosted_battle_stat(pkmn, StatName::Atk),
                        crate::stats::BoostsTable {
                            atk: 1,
                            ..Default::default()
                        },
                    ),
                    (
                        current_unboosted_battle_stat(pkmn, StatName::Def),
                        crate::stats::BoostsTable {
                            def: 1,
                            ..Default::default()
                        },
                    ),
                    (
                        current_unboosted_battle_stat(pkmn, StatName::SpA),
                        crate::stats::BoostsTable {
                            spa: 1,
                            ..Default::default()
                        },
                    ),
                    (
                        current_unboosted_battle_stat(pkmn, StatName::SpD),
                        crate::stats::BoostsTable {
                            spd: 1,
                            ..Default::default()
                        },
                    ),
                    (
                        current_unboosted_battle_stat(pkmn, StatName::Spe),
                        crate::stats::BoostsTable {
                            spe: 1,
                            ..Default::default()
                        },
                    ),
                ];
                Some(
                    stats_order
                        .iter()
                        .max_by_key(|(value, _)| *value)
                        .unwrap()
                        .1,
                )
            }
            _ => None,
        };
        if let Some(boosts) = ko_boost {
            for _ in &knocked_out_targets {
                emit_boost_instruction(battle, source, source, &boosts, branch);
            }
        }
    }

    for knocked_out in &knocked_out_targets {
        for side_idx in 0..battle.sides.len() {
            for &slot in &battle.sides[side_idx].active {
                let Some(pi) = slot else {
                    continue;
                };
                let handle = PokemonHandle::new(side_idx, pi);
                if handle == *knocked_out {
                    continue;
                }
                let (hp, _, fainted) = simulate_hp_after(battle, branch, handle);
                if fainted || hp == 0 {
                    continue;
                }
                if battle.get_pokemon(handle).ability.as_str() == "soulheart" {
                    emit_boost_instruction(
                        battle,
                        handle,
                        handle,
                        &crate::stats::BoostsTable {
                            spa: 1,
                            ..Default::default()
                        },
                        branch,
                    );
                }
            }
        }
        apply_receiver_on_ally_faint(battle, branch, *knocked_out);
    }
}

pub(crate) fn append_spread_target_branches(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    base: &StateInstructions,
    deferred_spicy_spray_burn: bool,
    target_branches: &[StateInstructions],
    next: &mut Vec<SpreadWorkingBranch>,
) {
    for sub in target_branches {
        let mut combined = base.clone();
        combined.percentage *= sub.percentage;
        let (sub_instructions, sub_deferred_spicy_spray_burn) =
            remove_deferred_spicy_spray_burn_from_spread_branch(battle, source, target, sub);
        combined.instruction_list.extend(sub_instructions);
        next.push((
            combined,
            deferred_spicy_spray_burn || sub_deferred_spicy_spray_burn,
        ));
    }
}

fn branch_has_substitute_damage_to(branch: &StateInstructions, target: PokemonHandle) -> bool {
    branch.instruction_list.iter().any(|inst| match inst {
        Instruction::SetVolatileData {
            pokemon,
            volatile_id,
            key,
            old_val,
            new_val,
        } if *pokemon == target && *volatile_id == *ID_SUBSTITUTE && key == "hp" => {
            let old_hp = old_val
                .as_ref()
                .and_then(|value| value.as_int())
                .unwrap_or(0);
            let new_hp = new_val
                .as_ref()
                .and_then(|value| value.as_int())
                .unwrap_or(0);
            new_hp < old_hp
        }
        Instruction::RemoveVolatile { pokemon, id, .. }
            if *pokemon == target && *id == *ID_SUBSTITUTE =>
        {
            true
        }
        _ => false,
    })
}

fn append_life_orb_after_spread_damage(
    battle: &Battle,
    source: PokemonHandle,
    targets: &[PokemonHandle],
    move_data: &crate::dex::moves::MoveData,
    branch: &mut StateInstructions,
) {
    if move_data.category == Category::Status {
        return;
    }

    if !targets.iter().any(|&target| {
        target != source
            && (branch_has_direct_damage_to(branch, target)
                || branch_has_substitute_damage_to(branch, target))
    }) {
        return;
    }

    let source_item = simulate_item_after(battle, branch, source).0.clone();
    if source_item.as_str() != "lifeorb" || item_is_suppressed_after(battle, branch, source) {
        return;
    }

    let source_pokemon = battle.get_pokemon(source);
    let magic_guard = source_pokemon.ability.as_str() == "magicguard";
    let sheer_force_suppresses = source_pokemon.ability.as_str() == "sheerforce"
        && (move_data
            .secondaries
            .as_ref()
            .map(|secondaries| !secondaries.is_empty())
            .unwrap_or(false)
            || move_data.secondary.is_some());
    if magic_guard || sheer_force_suppresses {
        return;
    }

    let recoil = (source_pokemon.maxhp / 10).max(1);
    if branch.instruction_list.iter().any(|inst| {
        matches!(
            inst,
            Instruction::Damage { pokemon, amount } if *pokemon == source && *amount == recoil
        )
    }) {
        return;
    }
    push_self_damage_instruction_with_old_boosts(
        battle,
        branch,
        source,
        recoil,
        source_pokemon.boosts,
    );
}

pub(crate) fn initial_spread_working_branches() -> Vec<SpreadWorkingBranch> {
    vec![(
        StateInstructions {
            percentage: 1.0,
            ..Default::default()
        },
        false,
    )]
}

pub(crate) fn spread_hit_short_circuit(
    battle: &Battle,
    source: PokemonHandle,
    targets: &[PokemonHandle],
    move_id: &Id,
    config: &BranchConfig,
) -> Option<Vec<StateInstructions>> {
    if targets.is_empty() {
        return Some(vec![StateInstructions {
            percentage: 1.0,
            ..Default::default()
        }]);
    }

    if targets.len() == 1 {
        return Some(generate_hit_outcomes(
            battle, source, targets[0], move_id, config,
        ));
    }

    if let Some(move_data) = battle.dex.get_move(move_id) {
        let attacker = battle.get_pokemon(source);
        if move_fails_before_targeting_force_max(battle, source, attacker, move_data, config) {
            return Some(generate_before_move_only_outcomes(
                battle,
                MoveExecutionContext::new(source, move_data, 0, config),
                true,
            ));
        }
    }

    None
}

pub(crate) fn finish_spread_working_branches(
    working: Vec<SpreadWorkingBranch>,
) -> Vec<StateInstructions> {
    working
        .into_iter()
        .map(|(branch, _deferred_spicy_spray_burn)| branch)
        .collect()
}

pub(crate) fn apply_cursed_body_branches(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_id: &Id,
    mut working: Vec<StateInstructions>,
    force_max: bool,
) -> Vec<StateInstructions> {
    let defender_pkmn = battle.get_pokemon(target);
    let attacker = battle.get_pokemon(source);
    let already_disabled = attacker.has_volatile(&ID_DISABLE);
    // Cursed Body guards: skip if already disabled, skip Struggle, skip
    // future-move resolutions, skip Max moves.
    let move_data = battle.dex.get_move(move_id);
    let is_futuremove = move_data.is_some_and(|m| m.flags.futuremove);
    let is_max = move_data.map(|m| m.is_max.is_truthy()).unwrap_or(false);
    if already_disabled
        || defender_pkmn.ability.as_str() != "cursedbody"
        || move_id.as_str() == "struggle"
        || is_futuremove
        || is_max
        || volatile_blocked_by_ally_abilities(battle, source, &ID_DISABLE)
    {
        return working;
    }

    let mut next: Vec<StateInstructions> = Vec::with_capacity(working.len() * 2);
    let raw_chance = 30.0 / 100.0;
    let chance = if force_max { 1.0 } else { raw_chance };
    for base in working.drain(..) {
        if chance < 1.0 {
            let mut skip = base.clone();
            skip.percentage *= 1.0 - chance;
            next.push(skip);
        }
        let mut fire = base;
        fire.percentage *= chance;
        let mut state = crate::effect::EffectState::new(ID_DISABLE.clone());
        state.duration = Some(4);
        state.set(
            "move",
            crate::effect::EffectValue::Str(move_id.as_str().to_string()),
        );
        fire.push(Instruction::AddVolatile {
            pokemon: source,
            id: ID_DISABLE.clone(),
            state,
        });
        next.push(fire);
    }

    next
}
