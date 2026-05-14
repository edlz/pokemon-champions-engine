use super::*;
use crate::engine::combat::protect::append_break_protection_effects;
use crate::engine::effects::suppression::active_effective_ability_exists;

pub(crate) fn generate_selected_or_called_move_outcomes(
    battle: &Battle,
    context: MoveExecutionContext<'_>,
    target: PokemonHandle,
    called_move_id: Option<&Id>,
) -> Vec<StateInstructions> {
    let source = context.source;
    let config = context.config;

    if let Some(called_move_id) = called_move_id {
        generate_sleep_talk_called_move_outcomes(battle, source, target, called_move_id, config)
    } else {
        generate_hit_outcomes(battle, source, target, &context.move_data.id, config)
    }
}

pub(crate) fn generate_before_move_only_outcomes(
    battle: &Battle,
    context: MoveExecutionContext<'_>,
    consume_pp_on_final_fail: bool,
) -> Vec<StateInstructions> {
    let source = context.source;
    let move_data = context.move_data;
    let config = context.config;

    if let Some(recharge) = generate_mustrecharge_outcome(battle, source) {
        return vec![recharge];
    }

    let mut out: Vec<StateInstructions> = Vec::new();
    let attacker = battle.get_pokemon(source);
    let pre_move_destiny_bond_clear = destiny_bond_clear_for_move_attempt(attacker, source);
    let pre_execution_destiny_bond_clear = pre_move_destiny_bond_clear.clone();
    let mut execute_prob: f32 = 1.0;
    let force_max = config.force_max_damage;
    let sleep_usable = move_data.sleep_usable;
    let mut pre_move_sleep_wake: Option<Instruction> = None;

    if attacker.status == crate::types::StatusCondition::Slp {
        if force_max {
            match deterministic_sleep_before_move_update(source, attacker) {
                PreMoveSleepUpdate::Wake(wake) => pre_move_sleep_wake = Some(wake),
                PreMoveSleepUpdate::StayAsleep(sleep_tick) => {
                    if sleep_usable {
                        pre_move_sleep_wake = Some(sleep_tick);
                    } else {
                        let mut stay_asleep = branch_with_percentage(1.0);
                        stay_asleep.push(sleep_tick);
                        append_optional_instruction(&mut stay_asleep, &pre_move_destiny_bond_clear);
                        append_pre_execution_failure(&mut stay_asleep, source, attacker);
                        return vec![stay_asleep];
                    }
                }
            }
        } else if !sleep_usable {
            let wake_prob = crate::engine::flow::pre_execution::sleep_wake_probability(attacker);
            if wake_prob < 1.0 {
                let mut stay = branch_with_percentage((1.0 - wake_prob) * execute_prob);
                stay.push(
                    crate::engine::flow::pre_execution::sleep_stay_asleep_decrement(
                        source, attacker,
                    ),
                );
                append_optional_instruction(&mut stay, &pre_move_destiny_bond_clear);
                append_pre_execution_failure(&mut stay, source, attacker);
                out.push(stay);
            }
            execute_prob *= wake_prob;
        }
    }

    let mut pre_move_cure: Option<Instruction> = None;
    if attacker.status == crate::types::StatusCondition::Frz {
        if force_max {
            pre_move_cure = Some(freeze_cure_instruction(source, attacker));
        } else {
            let thaw_prob = 0.20;
            let mut stay_frozen = branch_with_percentage((1.0 - thaw_prob) * execute_prob);
            append_pre_execution_failure(&mut stay_frozen, source, attacker);
            out.push(stay_frozen);
            execute_prob *= thaw_prob;
        }
    }

    if attacker.has_volatile(&ID_FLINCH) {
        let mut fail = pre_execution_fail_branch(
            execute_prob,
            source,
            attacker,
            &pre_move_cure,
            &pre_move_sleep_wake,
            &pre_move_destiny_bond_clear,
        );
        append_steadfast_on_flinch(battle, source, &mut fail);
        append_charge_consumption_after_electric_move(
            battle,
            source,
            &move_data.id,
            move_data,
            &mut fail,
        );
        return vec![fail];
    }

    if move_blocked_by_throat_chop(attacker, move_data) {
        let mut fail = pre_execution_fail_branch(
            execute_prob,
            source,
            attacker,
            &pre_move_cure,
            &pre_move_sleep_wake,
            &pre_move_destiny_bond_clear,
        );
        append_charge_consumption_after_electric_move(
            battle,
            source,
            &move_data.id,
            move_data,
            &mut fail,
        );
        return vec![fail];
    }

    if attacker.has_volatile(&ID_TAUNT) && move_data.category == crate::types::Category::Status {
        let mut fail = pre_execution_fail_branch(
            execute_prob,
            source,
            attacker,
            &pre_move_cure,
            &pre_move_sleep_wake,
            &pre_move_destiny_bond_clear,
        );
        append_charge_consumption_after_electric_move(
            battle,
            source,
            &move_data.id,
            move_data,
            &mut fail,
        );
        return vec![fail];
    }

    if move_blocked_by_heal_block(attacker, move_data) {
        return vec![generate_heal_block_fail_outcome(
            battle,
            source,
            move_data,
            execute_prob,
            pre_move_cure.clone(),
            pre_move_sleep_wake.clone(),
            pre_move_destiny_bond_clear.clone(),
        )];
    }

    if move_blocked_by_imprison(battle, source, &move_data.id) {
        let mut fail = pre_execution_fail_branch(
            execute_prob,
            source,
            attacker,
            &pre_move_cure,
            &pre_move_sleep_wake,
            &pre_move_destiny_bond_clear,
        );
        append_charge_consumption_after_electric_move(
            battle,
            source,
            &move_data.id,
            move_data,
            &mut fail,
        );
        return vec![fail];
    }

    if attacker.has_volatile(&ID_CONFUSION) {
        let self_hit_prob = if force_max { 1.0 } else { 0.33 };
        let self_hit = confusion_self_hit_branch(
            battle,
            source,
            &move_data.id,
            move_data,
            self_hit_prob * execute_prob,
            force_max,
        );
        out.push(self_hit);
        execute_prob *= 1.0 - self_hit_prob;
        if force_max {
            prepend_pre_execution_status_updates(
                &mut out,
                &pre_move_cure,
                &pre_move_sleep_wake,
                &pre_execution_destiny_bond_clear,
            );
            return out;
        }
    }

    if attacker.status == crate::types::StatusCondition::Par {
        if force_max {
            let mut full_para = branch_with_percentage(1.0);
            append_pre_execution_failure(&mut full_para, source, attacker);
            out.push(full_para);
            prepend_pre_execution_status_updates(
                &mut out,
                &pre_move_cure,
                &pre_move_sleep_wake,
                &pre_execution_destiny_bond_clear,
            );
            return out;
        }
        let fp_prob = 0.25;
        out.push(branch_with_percentage(fp_prob * execute_prob));
        execute_prob *= 1.0 - fp_prob;
    }

    if execute_prob > 0.0 {
        let mut fail = branch_with_percentage(execute_prob);
        append_pre_move_fail_updates(
            &mut fail,
            &pre_move_cure,
            &pre_move_sleep_wake,
            &pre_move_destiny_bond_clear,
        );
        if consume_pp_on_final_fail {
            append_move_pp_use_instructions(&mut fail, attacker, source, &move_data.id);
            append_pre_execution_failure(&mut fail, source, attacker);
        }
        out.push(fail);
    }

    out
}

pub(crate) fn generate_disabled_move_fail_outcomes(
    battle: &Battle,
    context: MoveExecutionContext<'_>,
) -> Vec<StateInstructions> {
    let source = context.source;
    let move_data = context.move_data;
    let config = context.config;

    if let Some(recharge) = generate_mustrecharge_outcome(battle, source) {
        return vec![recharge];
    }

    let attacker = battle.get_pokemon(source);
    if config.force_max_damage {
        let mut prefix = Vec::new();
        if attacker.status == crate::types::StatusCondition::Slp {
            match deterministic_sleep_before_move_update(source, attacker) {
                PreMoveSleepUpdate::Wake(wake) => prefix.push(wake),
                PreMoveSleepUpdate::StayAsleep(sleep_tick) => {
                    let mut stay_asleep = branch_with_percentage(1.0);
                    stay_asleep.push(sleep_tick);
                    if move_data.id.as_str() != "destinybond" {
                        if let Some(clear) = destiny_bond_clear_for_move_attempt(attacker, source) {
                            stay_asleep.push(clear);
                        }
                    }
                    append_pre_execution_failure(&mut stay_asleep, source, attacker);
                    return vec![stay_asleep];
                }
            }
        }
        if attacker.status == crate::types::StatusCondition::Frz {
            prefix.push(freeze_cure_instruction(source, attacker));
        }
        if attacker.has_volatile(&ID_FLINCH) {
            return generate_before_move_only_outcomes(battle, context, false);
        }

        let mut fail = branch_with_prefix(1.0, &prefix);
        if move_data.id.as_str() != "destinybond" {
            if let Some(clear) = destiny_bond_clear_for_move_attempt(attacker, source) {
                fail.push(clear);
            }
        }
        append_pre_execution_failure(&mut fail, source, attacker);
        return vec![fail];
    }

    let mut outcomes = generate_before_move_only_outcomes(battle, context, false);
    for outcome in outcomes.iter_mut() {
        let already_failed = outcome.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                Instruction::SetMoveThisTurnResult {
                    pokemon,
                    new: Some(false),
                    ..
                } if *pokemon == source
            )
        });
        if !already_failed {
            append_pre_execution_failure(outcome, source, attacker);
        }
    }
    outcomes
}

pub(crate) fn partial_trap_duration(source: &Pokemon, config: &BranchConfig) -> u32 {
    if source.item.as_str() == "gripclaw" {
        return 8;
    }
    if config.force_max_damage {
        0
    } else {
        5
    }
}

pub(crate) fn ruin_offensive_stat_modifier(
    battle: &Battle,
    source: PokemonHandle,
    category: Category,
) -> (u64, u64) {
    match category {
        Category::Physical
            if !pokemon_has_effective_ability(battle, source, "tabletsofruin")
                && active_effective_ability_exists(battle, "tabletsofruin") =>
        {
            (3, 4)
        }
        Category::Special
            if !pokemon_has_effective_ability(battle, source, "vesselofruin")
                && active_effective_ability_exists(battle, "vesselofruin") =>
        {
            (3, 4)
        }
        _ => (1, 1),
    }
}

pub(crate) fn ruin_defensive_stat_modifier(
    battle: &Battle,
    target: PokemonHandle,
    defensive_stat: StatName,
) -> (u64, u64) {
    match defensive_stat {
        StatName::Def
            if !pokemon_has_effective_ability(battle, target, "swordofruin")
                && active_effective_ability_exists(battle, "swordofruin") =>
        {
            (3, 4)
        }
        StatName::SpD
            if !pokemon_has_effective_ability(battle, target, "beadsofruin")
                && active_effective_ability_exists(battle, "beadsofruin") =>
        {
            (3, 4)
        }
        _ => (1, 1),
    }
}

pub(crate) fn apply_scripted_damaging_move_effects(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_data: &MoveData,
    sheer_force_active: bool,
    actual_damage: u32,
    direct_hit_landed_on_target: bool,
    si: &mut StateInstructions,
) {
    if actual_damage == 0 && !(move_data.id.as_str() == "throatchop" && direct_hit_landed_on_target)
    {
        return;
    }

    if move_data.breaks_protect {
        append_break_protection_effects(battle, target, si);
    }

    match move_data.id.as_str() {
        "alluringvoice" => {
            let target_pkmn = battle.get_pokemon(target);
            let secondary_blocked = sheer_force_active
                || target_secondary_effect_blocked(battle, source, target, move_data);
            if !secondary_blocked && simulate_stats_raised_this_turn_after(battle, si, target) {
                push_confusion_volatile_if_allowed(battle, target, target_pkmn, si);
            }
        }
        "burningjealousy" => {
            if !sheer_force_active && simulate_stats_raised_this_turn_after(battle, si, target) {
                let burn = crate::dex::moves::SecondaryEffect {
                    chance: Some(100),
                    status: Some("brn".to_string()),
                    ..Default::default()
                };
                apply_secondary_effect(battle, target, source, &burn, move_data, si);
                append_synchronize_after_status(battle, si, source, target);
                apply_status_based_item_triggers(battle, si);
            }
        }
        "burnup" | "doubleshock" => {
            let stripped_type = if move_data.id.as_str() == "burnup" {
                PokemonType::Fire
            } else {
                PokemonType::Electric
            };
            let source_pkmn = battle.get_pokemon(source);
            if source_pkmn.types.contains(&stripped_type) {
                let new_types = source_pkmn
                    .types
                    .iter()
                    .map(|&t| {
                        if t == stripped_type {
                            PokemonType::Unknown
                        } else {
                            t
                        }
                    })
                    .collect();
                si.push(Instruction::SetTypes {
                    pokemon: source,
                    old: source_pkmn.types.clone(),
                    new: new_types,
                });
            }
        }
        "anchorshot" | "spiritshackle" | "thousandwaves" => {
            append_trapped_trapper_volatiles(battle, si, source, target);
        }
        "jawlock" => {
            append_trapped_trapper_volatiles(battle, si, source, target);
            append_trapped_trapper_volatiles(battle, si, target, source);
        }
        "throatchop" => {
            let target_pkmn = battle.get_pokemon(target);
            let secondary_blocked = sheer_force_active
                || target_secondary_effect_blocked(battle, source, target, move_data);
            if secondary_blocked || target_pkmn.has_volatile(&ID_THROATCHOP) {
                return;
            }

            let mut state = crate::effect::EffectState::new(ID_THROATCHOP.clone());
            state.duration = Some(2);
            si.push(Instruction::AddVolatile {
                pokemon: target,
                id: ID_THROATCHOP.clone(),
                state,
            });
        }
        "icespinner" | "steelroller" => {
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
        _ => {}
    }
    apply_basic_max_move_field_effects(battle, source, move_data, si);
}

pub(crate) fn apply_basic_max_move_field_effects(
    battle: &Battle,
    source: PokemonHandle,
    move_data: &MoveData,
    si: &mut StateInstructions,
) {
    if !move_data.is_max.is_truthy() {
        return;
    }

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
        let (current_weather, current_state) = simulate_weather_after(battle, si);
        if new_weather != Weather::None
            && current_weather != new_weather
            && !weather_change_blocked_by_strong_weather(current_weather, new_weather)
        {
            let source_item = battle.get_pokemon(source).item.as_str();
            let state = weather_state_for(new_weather, w_str, source_item, Some(source));
            si.push(Instruction::SetWeather {
                old_weather: current_weather,
                new_weather,
                old_state: current_state,
                new_state: state,
            });
            apply_forecast_for_weather_change(battle, new_weather, si);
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
        let (current_terrain, current_state) = simulate_terrain_after(battle, si);
        if new_terrain != Terrain::None && current_terrain != new_terrain {
            let mut state = crate::effect::EffectState::new(Id::new(t_str));
            let source_item = battle.get_pokemon(source).item.as_str();
            state.duration = Some(if source_item == "terrainextender" {
                8
            } else {
                5
            });
            si.push(Instruction::SetTerrain {
                old_terrain: current_terrain,
                new_terrain,
                old_state: current_state,
                new_state: state,
            });
        }
    }
}

pub(crate) fn apply_scripted_substitute_damage_effects(
    battle: &Battle,
    source: PokemonHandle,
    move_data: &MoveData,
    substitute_damage: u32,
    si: &mut StateInstructions,
) {
    if substitute_damage == 0 {
        return;
    }

    match move_data.id.as_str() {
        "burnup" | "doubleshock" => {
            let stripped_type = if move_data.id.as_str() == "burnup" {
                PokemonType::Fire
            } else {
                PokemonType::Electric
            };
            let source_pkmn = battle.get_pokemon(source);
            if source_pkmn.types.contains(&stripped_type) {
                let new_types = source_pkmn
                    .types
                    .iter()
                    .map(|&t| {
                        if t == stripped_type {
                            PokemonType::Unknown
                        } else {
                            t
                        }
                    })
                    .collect();
                si.push(Instruction::SetTypes {
                    pokemon: source,
                    old: source_pkmn.types.clone(),
                    new: new_types,
                });
            }
        }
        "steelroller" => {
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
        _ => {}
    }
}

pub(crate) fn protean_instructions_for_move_use(
    battle: &Battle,
    source: PokemonHandle,
    move_id: &Id,
    move_data: &MoveData,
) -> Vec<Instruction> {
    let attacker = battle.get_pokemon(source);
    if !matches!(attacker.ability.as_str(), "protean" | "libero")
        || attacker.has_volatile(&ID_LIBERO)
    {
        return Vec::new();
    }
    // Protean / Libero skips calls-another-move (Copycat, Metronome,
    // ...) and future/bounced/snatched moves — the dex omits the
    // `callsMove` flag so match ids directly.
    let calls_move = move_data.calls_move
        || matches!(
            move_id.as_str(),
            "copycat"
                | "assist"
                | "mefirst"
                | "metronome"
                | "mirrormove"
                | "naturepower"
                | "sleeptalk"
        );
    if calls_move || move_data.flags.futuremove {
        return Vec::new();
    }
    // onTry-fails never reach onPrepareHit where Protean/Libero fires.
    if move_id.as_str() == "rest"
        && (attacker.hp == attacker.maxhp
            || attacker.status == crate::types::StatusCondition::Slp)
    {
        return Vec::new();
    }
    if move_id.as_str() == "belch" && !pokemon_has_eaten_berry_for_belch(battle, attacker) {
        return Vec::new();
    }
    if move_id.as_str() == "lastresort" && !last_resort_requirements_met(attacker) {
        return Vec::new();
    }
    match move_id.as_str() {
        "counter" => {
            if attacker.physical_damage_this_turn == 0 {
                return Vec::new();
            }
        }
        "mirrorcoat" => {
            if attacker.special_damage_this_turn == 0 {
                return Vec::new();
            }
        }
        "metalburst" | "comeuppance" => {
            if attacker.physical_damage_this_turn == 0
                && attacker.special_damage_this_turn == 0
            {
                return Vec::new();
            }
        }
        "fakeout" | "firstimpression" => {
            if attacker.active_turn_started != battle.turn {
                return Vec::new();
            }
        }
        "focuspunch" => {
            if attacker.hurt_this_turn > 0 {
                return Vec::new();
            }
        }
        "fling" => {
            if !crate::engine::combat::attack_properties::fling_item_is_usable(battle, source) {
                return Vec::new();
            }
        }
        "poltergeist" => {
            let targets = crate::engine::combat::targeting::resolve_targets(
                battle,
                source,
                move_data.target,
                1,
            );
            let missing_item = targets
                .iter()
                .all(|target| battle.get_pokemon(*target).item.is_empty());
            if missing_item && !targets.is_empty() {
                return Vec::new();
            }
        }
        "stuffcheeks" => {
            let item_is_berry = battle
                .dex
                .get_item(&attacker.item)
                .is_some_and(|item| item.is_berry);
            if attacker.item.is_empty() || !item_is_berry {
                return Vec::new();
            }
        }
        _ => {}
    }

    let (ability_move_type, _) = override_move_type(attacker, move_data);
    let effective_type =
        move_specific_type_override(move_id.as_str(), ability_move_type, battle, attacker);
    if effective_type == PokemonType::Unknown {
        return Vec::new();
    }
    if attacker.types.len() == 1 && attacker.types[0] == effective_type {
        return Vec::new();
    }

    vec![
        Instruction::SetTypes {
            pokemon: source,
            old: attacker.types.clone(),
            new: smallvec::smallvec![effective_type],
        },
        Instruction::AddVolatile {
            pokemon: source,
            id: ID_LIBERO.clone(),
            state: crate::effect::EffectState::default(),
        },
    ]
}

pub(crate) fn last_resort_requirements_met(attacker: &Pokemon) -> bool {
    attacker.move_slots.len() >= 2
        && attacker
            .move_slots
            .iter()
            .all(|slot| slot.id.as_str() == "lastresort" || slot.used)
}

pub(crate) fn append_uproar_wake_instructions(battle: &Battle, si: &mut StateInstructions) {
    for (side_idx, side) in battle.sides.iter().enumerate() {
        for maybe_idx in &side.active {
            let Some(idx) = maybe_idx else {
                continue;
            };
            let handle = PokemonHandle::new(side_idx, *idx);
            let (status, status_state) = simulate_status_after(battle, si, handle);
            if status == StatusCondition::Slp {
                si.push(Instruction::SetStatus {
                    pokemon: handle,
                    old_status: status,
                    new_status: StatusCondition::None,
                    old_status_state: status_state,
                    new_status_state: crate::effect::EffectState::default(),
                });
            }
        }
    }
}

pub(crate) fn confusion_self_hit_branch(
    battle: &Battle,
    source: PokemonHandle,
    move_id: &Id,
    move_data: &MoveData,
    percentage: f32,
    force_max: bool,
) -> StateInstructions {
    let attacker = battle.get_pokemon(source);
    let mut self_hit = branch_with_percentage(percentage);
    // 40 BP typeless physical, no STAB. Wonder Room swaps the raw
    // defensive stat used here.
    let level = attacker.level as u32;
    let atk = apply_stat_stage(
        current_unboosted_battle_stat(attacker, StatName::Atk) as u32,
        attacker.boosts.atk,
    );
    let raw_def = if battle.field.has_pseudo_weather(&ID_WONDERROOM) {
        current_unboosted_battle_stat(attacker, StatName::SpD) as u32
    } else {
        current_unboosted_battle_stat(attacker, StatName::Def) as u32
    };
    let def = apply_stat_stage(raw_def, attacker.boosts.def);
    let lvl_term = (2u64 * level as u64 / 5 + 2) & 0xFFFF_FFFF;
    let s1 = (lvl_term * 40 * atk as u64) & 0xFFFF_FFFF;
    let s2 = (s1 / def.max(1) as u64) & 0xFFFF_FFFF;
    let s3 = (s2 / 50) & 0xFFFF_FFFF;
    let base = (s3 as u32).wrapping_add(2);
    let base16 = base & 0xFFFF;
    let dmg = if force_max {
        base16
    } else {
        (base16 as u64 * 925 / 1000) as u32
    };
    let mut actual = dmg.min(attacker.hp);
    let disguise_active = attacker.ability.as_str() == "disguise"
        && matches!(attacker.species.id.as_str(), "mimikyu" | "mimikyutotem");
    if disguise_active {
        let busted_id = if attacker.species.id.as_str() == "mimikyutotem" {
            Id::new("mimikyubustedtotem")
        } else {
            Id::new("mimikyubusted")
        };
        append_forme_change_instructions(battle, &mut self_hit, source, busted_id);
        actual = (attacker.maxhp / 8).max(1).min(attacker.hp);
    }
    // Confusion damage routes through the normal damage pipeline, so
    // Focus Sash / Sturdy save the user at full HP.
    let at_full_hp = attacker.hp == attacker.maxhp;
    let would_ko = actual >= attacker.hp && actual > 0;
    let mut focus_sash_consumed = false;
    if would_ko && at_full_hp && !disguise_active {
        let has_focus_sash = attacker.item.as_str() == "focussash"
            && !crate::engine::effects::suppression::item_is_suppressed_now(battle, source);
        let has_sturdy = attacker.ability.as_str() == "sturdy";
        if has_focus_sash {
            actual = attacker.hp.saturating_sub(1);
            focus_sash_consumed = true;
        } else if has_sturdy {
            actual = attacker.hp.saturating_sub(1);
        }
    }
    if actual > 0 {
        self_hit.push(Instruction::Damage {
            pokemon: source,
            amount: actual,
        });
        if actual == attacker.hp {
            self_hit.push(Instruction::SetFainted {
                pokemon: source,
                old_fainted: attacker.fainted,
                new_fainted: true,
                old_active_slot: battle.sides[source.side].current_slot(source.index),
                old_boosts: attacker.boosts,
            });
        }
    }
    if focus_sash_consumed {
        self_hit.push(Instruction::consume_item(
            source,
            attacker.item.clone(),
            attacker.last_item.clone(),
        ));
    }
    self_hit.push(Instruction::SetMoveThisTurnResult {
        pokemon: source,
        old: attacker.move_this_turn_result,
        new: Some(false),
    });
    append_charge_consumption_after_electric_move(
        battle,
        source,
        move_id,
        move_data,
        &mut self_hit,
    );
    apply_hp_based_item_triggers(battle, &mut self_hit);
    self_hit
}

/// Compute custom/fixed damage for moves that bypass the standard
/// formula. `None` → use standard formula; `Some(None)` → move fails
/// this hit; `Some(Some(n))` → use `n` as raw damage.
pub(crate) fn compute_custom_damage(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_data: &crate::dex::moves::MoveData,
    move_id: &Id,
) -> Option<Option<u32>> {
    use crate::dex::moves::{MoveDamage, Ohko};
    let attacker = battle.get_pokemon(source);
    let defender = battle.get_pokemon(target);
    let defender_types = defender.get_effective_types();

    let eff_mult = type_effectiveness_for_attack(
        battle,
        attacker,
        defender,
        move_id,
        move_data.move_type,
        &defender_types,
    );

    // OHKO moves: guaranteed KO on hit. Sheer Cold (`ohko='Ice'`) makes
    // Ice types immune in addition to type-chart immunity.
    if let Ohko::Bool(true) | Ohko::Type(_) = &move_data.ohko {
        if eff_mult == 0.0 {
            return Some(None);
        }
        if let Ohko::Type(ref t) = move_data.ohko {
            let typ = match t.as_str() {
                "Ice" => crate::types::PokemonType::Ice,
                _ => crate::types::PokemonType::Normal,
            };
            if defender.types.contains(&typ) {
                return Some(None);
            }
        }
        if defender.level > attacker.level {
            return Some(None);
        }
        if defender_breakable_ability_effective(attacker, defender, move_data)
            && defender.ability.as_str() == "sturdy"
        {
            return Some(None);
        }
        return Some(Some(65535));
    }

    match &move_data.damage {
        Some(MoveDamage::Fixed(n)) => {
            if eff_mult == 0.0 {
                return Some(None);
            }
            return Some(Some(*n));
        }
        Some(MoveDamage::Level) => {
            if eff_mult == 0.0 {
                return Some(None);
            }
            return Some(Some(attacker.level as u32));
        }
        Some(MoveDamage::Fail) => return Some(None),
        None => {}
    }
    if move_data.damage_callback.as_deref() == Some("level")
        || matches!(move_id.as_str(), "nightshade" | "seismictoss")
    {
        if eff_mult == 0.0 {
            return Some(None);
        }
        return Some(Some(attacker.level as u32));
    }

    match move_id.as_str() {
        "endeavor" => {
            if eff_mult == 0.0 {
                return Some(None);
            }
            if attacker.hp >= defender.hp {
                return Some(None);
            }
            return Some(Some(defender.hp - attacker.hp));
        }
        "superfang" => {
            if eff_mult == 0.0 {
                return Some(None);
            }
            return Some(Some((defender.hp / 2).max(1)));
        }
        "psywave" => {
            // Random 50-150% collapsed to the level value.
            if eff_mult == 0.0 {
                return Some(None);
            }
            return Some(Some(attacker.level as u32));
        }
        "counter" => {
            if eff_mult == 0.0 {
                return Some(None);
            }
            let recorded = attacker.physical_damage_this_turn;
            if recorded == 0 {
                return Some(None);
            }
            return Some(Some(recorded.saturating_mul(2).max(1)));
        }
        "mirrorcoat" => {
            if eff_mult == 0.0 {
                return Some(None);
            }
            let recorded = attacker.special_damage_this_turn;
            if recorded == 0 {
                return Some(None);
            }
            return Some(Some(recorded.saturating_mul(2).max(1)));
        }
        "metalburst" => {
            if eff_mult == 0.0 {
                return Some(None);
            }
            let recorded = attacker.last_damage;
            if recorded == 0 {
                return Some(None);
            }
            let scaled = (recorded as u64 * 3 / 2) as u32;
            return Some(Some(scaled.max(1)));
        }
        "comeuppance" => {
            if eff_mult == 0.0 {
                return Some(None);
            }
            let recorded = attacker.last_damage;
            if recorded == 0 {
                return Some(None);
            }
            let scaled = (recorded as u64 * 3 / 2) as u32;
            return Some(Some(scaled.max(1)));
        }
        "finalgambit" => {
            if eff_mult == 0.0 {
                return Some(None);
            }
            return Some(Some(attacker.hp));
        }
        _ => {}
    }

    None
}

fn shell_side_arm_prefers_physical(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
) -> bool {
    let attacker = battle.get_pokemon(source);
    let defender = battle.get_pokemon(target);
    let level = attacker.level as u32;
    let atk = apply_stat_stage(
        current_unboosted_battle_stat(attacker, StatName::Atk) as u32,
        attacker.boosts.atk,
    );
    let spa = apply_stat_stage(
        current_unboosted_battle_stat(attacker, StatName::SpA) as u32,
        attacker.boosts.spa,
    );
    let def = apply_stat_stage(
        current_unboosted_battle_stat(defender, StatName::Def) as u32,
        defender.boosts.def,
    );
    let spd = apply_stat_stage(
        current_unboosted_battle_stat(defender, StatName::SpD) as u32,
        defender.boosts.spd,
    );

    let pre_damage = |offense: u32, defense: u32| -> u32 {
        let level_term = 2 * level / 5 + 2;
        ((level_term * 90 * offense) / defense.max(1)) / 50
    };
    let physical = pre_damage(atk, def);
    let special = pre_damage(spa, spd);

    // Exact ties resolve to Physical in the deterministic mode.
    physical >= special
}

pub(crate) fn current_unboosted_battle_stat(pokemon: &Pokemon, stat_name: StatName) -> u16 {
    let power_trick_active = pokemon.has_volatile(&ID_POWERTRICK);
    match stat_name {
        StatName::Hp => pokemon.stats.hp,
        StatName::Atk if power_trick_active => pokemon.stats.def,
        StatName::Def if power_trick_active => pokemon.stats.atk,
        StatName::Atk => pokemon.stats.atk,
        StatName::Def => pokemon.stats.def,
        StatName::SpA => pokemon.stats.spa,
        StatName::SpD => pokemon.stats.spd,
        StatName::Spe => pokemon.stats.spe,
    }
}

pub(crate) fn dynamic_move_data_for_target(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_id: &Id,
    base: &MoveData,
) -> Option<MoveData> {
    match move_id.as_str() {
        "shellsidearm" => {
            let mut move_data = base.clone();
            move_data.category = Category::Special;
            move_data.flags.contact = false;
            if shell_side_arm_prefers_physical(battle, source, target) {
                move_data.category = Category::Physical;
                move_data.flags.contact = true;
            }
            Some(move_data)
        }
        // Tera Blast: Physical when terastallized and boosted Atk > SpA.
        "terablast" => {
            let attacker = battle.get_pokemon(source);
            attacker.terastallized?;
            let atk_boosted = crate::engine::combat::attack_properties::apply_stat_stage(
                attacker.stats.atk as u32,
                attacker.boosts.atk,
            );
            let spa_boosted = crate::engine::combat::attack_properties::apply_stat_stage(
                attacker.stats.spa as u32,
                attacker.boosts.spa,
            );
            if atk_boosted > spa_boosted {
                let mut move_data = base.clone();
                move_data.category = Category::Physical;
                Some(move_data)
            } else {
                None
            }
        }
        _ => None,
    }
}

pub(crate) fn metronome_state_after_move_attempt(
    attacker: &Pokemon,
    move_data: &MoveData,
    battle_turn: u32,
) -> Option<(String, i64)> {
    if attacker.item.as_str() != "metronome" {
        return None;
    }

    let previous_state = attacker.get_volatile(&ID_METRONOMEITEM);
    let previous_move = previous_state
        .and_then(|state| state.get("lastMove"))
        .and_then(crate::effect::EffectValue::as_str)
        .unwrap_or("");
    let previous_count = previous_state
        .and_then(|state| state.get("numConsecutive"))
        .and_then(crate::effect::EffectValue::as_int)
        .unwrap_or(0);
    let updated_turn = previous_state
        .and_then(|state| state.get("updatedTurn"))
        .and_then(crate::effect::EffectValue::as_int)
        .unwrap_or(-1);

    if updated_turn == battle_turn as i64 {
        return Some((previous_move.to_string(), previous_count));
    }

    if move_data.calls_move {
        return Some((previous_move.to_string(), previous_count));
    }

    let count =
        if previous_move == move_data.id.as_str() && attacker.move_last_turn_result == Some(true) {
            previous_count + 1
        } else if attacker.has_volatile(&ID_TWOTURNMOVE) {
            if previous_move == move_data.id.as_str() {
                previous_count + 1
            } else {
                1
            }
        } else {
            0
        };

    Some((move_data.id.as_str().to_string(), count))
}

pub(crate) fn apply_metronome_state_to_attacker(
    attacker: &Pokemon,
    move_data: &MoveData,
    battle_turn: u32,
) -> Option<Pokemon> {
    let Some((last_move, num_consecutive)) =
        metronome_state_after_move_attempt(attacker, move_data, battle_turn)
    else {
        return None;
    };

    let mut attacker = attacker.clone();
    let state = attacker
        .volatiles
        .entry(ID_METRONOMEITEM.clone())
        .or_insert_with(|| crate::effect::EffectState::new(ID_METRONOMEITEM.clone()));
    state.set("lastMove", crate::effect::EffectValue::Str(last_move));
    state.set(
        "numConsecutive",
        crate::effect::EffectValue::Int(num_consecutive),
    );
    state.set(
        "updatedTurn",
        crate::effect::EffectValue::Int(battle_turn as i64),
    );
    Some(attacker)
}

pub(crate) fn metronome_state_update_instructions(
    source: PokemonHandle,
    attacker: &Pokemon,
    move_data: &MoveData,
    battle_turn: u32,
) -> Vec<Instruction> {
    let Some((last_move, num_consecutive)) =
        metronome_state_after_move_attempt(attacker, move_data, battle_turn)
    else {
        return Vec::new();
    };

    let mut instructions = Vec::new();
    if let Some(existing) = attacker.get_volatile(&ID_METRONOMEITEM) {
        let old_move = existing
            .get("lastMove")
            .and_then(crate::effect::EffectValue::as_str);
        if old_move != Some(last_move.as_str()) {
            instructions.push(Instruction::SetVolatileData {
                pokemon: source,
                volatile_id: ID_METRONOMEITEM.clone(),
                key: "lastMove".to_string(),
                old_val: existing.get("lastMove").cloned(),
                new_val: Some(crate::effect::EffectValue::Str(last_move)),
            });
        }

        let old_count = existing
            .get("numConsecutive")
            .and_then(crate::effect::EffectValue::as_int);
        if old_count != Some(num_consecutive) {
            instructions.push(Instruction::SetVolatileData {
                pokemon: source,
                volatile_id: ID_METRONOMEITEM.clone(),
                key: "numConsecutive".to_string(),
                old_val: existing.get("numConsecutive").cloned(),
                new_val: Some(crate::effect::EffectValue::Int(num_consecutive)),
            });
        }
        let old_updated_turn = existing
            .get("updatedTurn")
            .and_then(crate::effect::EffectValue::as_int);
        if old_updated_turn != Some(battle_turn as i64) {
            instructions.push(Instruction::SetVolatileData {
                pokemon: source,
                volatile_id: ID_METRONOMEITEM.clone(),
                key: "updatedTurn".to_string(),
                old_val: existing.get("updatedTurn").cloned(),
                new_val: Some(crate::effect::EffectValue::Int(battle_turn as i64)),
            });
        }
    } else {
        let mut state = crate::effect::EffectState::new(ID_METRONOMEITEM.clone());
        state.set("lastMove", crate::effect::EffectValue::Str(last_move));
        state.set(
            "numConsecutive",
            crate::effect::EffectValue::Int(num_consecutive),
        );
        state.set(
            "updatedTurn",
            crate::effect::EffectValue::Int(battle_turn as i64),
        );
        instructions.push(Instruction::AddVolatile {
            pokemon: source,
            id: ID_METRONOMEITEM.clone(),
            state,
        });
    }

    instructions
}

pub(crate) fn append_faint_restored_ability(
    battle: &Battle,
    si: &mut StateInstructions,
    handle: PokemonHandle,
) {
    let pokemon = battle.get_pokemon(handle);
    let restored_ability = switch_out_restored_ability(pokemon);
    let current_ability = simulate_ability_after(battle, si, handle);
    if *current_ability != restored_ability {
        si.push(Instruction::SetAbility {
            pokemon: handle,
            old: current_ability.clone(),
            new: restored_ability,
        });
    }
}
