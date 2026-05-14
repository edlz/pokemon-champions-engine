use super::*;

/// Pre-Dynamax maxhp for residual heal/damage calculations: Dynamax
/// doubles `maxhp` but residual effects scale off the pre-Dynamax value.
pub(crate) fn base_maxhp(pkmn: &Pokemon) -> u32 {
    if let Some(state) = pkmn.get_volatile(&ID_DYNAMAX) {
        if let Some(orig) = state.get_int("original_maxhp") {
            if orig > 0 {
                return orig as u32;
            }
        }
    }
    pkmn.maxhp
}

/// Per-turn burn/poison residual. Toxic returns the flat 1/8 base; the
/// caller multiplies by stage after bumping the counter.
pub(crate) fn status_residual_damage(
    pkmn: &Pokemon,
    status: crate::types::StatusCondition,
    magic_guard: bool,
) -> u32 {
    if magic_guard {
        return 0;
    }
    let base = base_maxhp(pkmn);
    match status {
        crate::types::StatusCondition::Brn => {
            if pkmn.ability.as_str() == "heatproof" {
                base / 32
            } else {
                base / 16
            }
        }
        crate::types::StatusCondition::Psn | crate::types::StatusCondition::Tox => {
            if pkmn.ability.as_str() == "poisonheal" {
                0
            } else {
                base / 8
            }
        }
        _ => 0,
    }
}

/// Salt Cure: 1/8 maxhp on Water/Steel targets, 1/16 otherwise.
pub(crate) fn salt_cure_residual_damage(pkmn: &Pokemon, magic_guard: bool) -> u32 {
    if magic_guard || !pkmn.has_volatile(&ID_SALTCURE) {
        return 0;
    }
    let is_water_or_steel = pkmn
        .types
        .iter()
        .any(|&t| matches!(t, PokemonType::Water | PokemonType::Steel));
    let divisor = if is_water_or_steel { 8 } else { 16 };
    (pkmn.maxhp / divisor).max(1)
}

pub(crate) fn curse_residual_damage(pkmn: &Pokemon, magic_guard: bool) -> u32 {
    if magic_guard || !pkmn.has_volatile(&ID_CURSE) {
        return 0;
    }
    pkmn.maxhp / 4
}

/// Returns true when the trap source is still alive AFTER its own
/// pending status residual would resolve — partial-trap damage fires
/// after status damage, so a source about to KO from poison/burn can
/// no longer trap.
fn partial_trap_source_alive(
    battle: &Battle,
    si: &StateInstructions,
    src_side: usize,
    src_index: usize,
    status_residual_processed: &[PokemonHandle],
) -> bool {
    let Some(side) = battle.sides.get(src_side) else {
        return false;
    };
    let Some(src_slot) = side.pokemon.get(src_index) else {
        return false;
    };
    if !src_slot.is_active {
        return false;
    }
    let src_handle = PokemonHandle::new(src_side, src_index);
    let (src_hp_after, _src_max, src_fainted_after) = simulate_hp_after(battle, si, src_handle);
    if src_fainted_after || src_hp_after == 0 {
        return false;
    }
    if status_residual_processed.contains(&src_handle) {
        return true;
    }
    let src_pkmn = battle.get_pokemon(src_handle);
    let magic_guard = src_pkmn.ability.as_str() == "magicguard";
    if magic_guard {
        return true;
    }
    let src_status = simulate_status_kind_after(battle, si, src_handle);
    let predicted = status_residual_damage(src_pkmn, src_status, magic_guard);
    src_hp_after > predicted
}

pub(crate) fn decrement_pseudo_weather_durations(battle: &Battle, si: &mut StateInstructions) {
    for (id, state) in &battle.field.pseudo_weather {
        let Some(dur) = state.duration else {
            continue;
        };
        let new_dur = dur.saturating_sub(1);
        if new_dur == 0 {
            si.push(Instruction::SetPseudoWeather {
                id: id.clone(),
                old: Some(state.clone()),
                new: None,
            });
        } else {
            let mut new_state = state.clone();
            new_state.duration = Some(new_dur);
            si.push(Instruction::SetPseudoWeather {
                id: id.clone(),
                old: Some(state.clone()),
                new: Some(new_state),
            });
        }
    }
}

pub(crate) fn decrement_side_condition_durations_except(
    battle: &Battle,
    si: &mut StateInstructions,
    skipped_sides: &[usize],
) {
    if battle_ended_after(battle, si) {
        return;
    }

    for side_idx in 0..battle.sides.len() {
        if skipped_sides.contains(&side_idx) {
            continue;
        }
        decrement_side_condition_durations_for_side(battle, si, side_idx);
    }
}

pub(crate) fn decrement_side_condition_durations_for_side(
    battle: &Battle,
    si: &mut StateInstructions,
    side_idx: usize,
) {
    let Some(side) = battle.sides.get(side_idx) else {
        return;
    };
    for (id, state) in side.side_conditions.iter() {
        let Some(dur) = state.duration else {
            continue;
        };
        let new_dur = dur.saturating_sub(1);
        if new_dur == 0 {
            si.push(Instruction::SetSideCondition {
                side: side_idx,
                id: id.clone(),
                old: Some(state.clone()),
                new: None,
            });
        } else {
            let mut new_state = state.clone();
            new_state.duration = Some(new_dur);
            si.push(Instruction::SetSideCondition {
                side: side_idx,
                id: id.clone(),
                old: Some(state.clone()),
                new: Some(new_state),
            });
        }
    }
}

pub(crate) fn weather_residual_damage(pkmn: &Pokemon, weather: Weather) -> u32 {
    let base = base_maxhp(pkmn);
    match weather {
        Weather::Sandstorm => {
            if pkmn.has_volatile(&ID_DIG) || pkmn.has_volatile(&ID_DIVE) {
                return 0;
            }
            let immune = pkmn.types.iter().any(|&t| {
                t == PokemonType::Rock || t == PokemonType::Ground || t == PokemonType::Steel
            });
            let ability_imm = matches!(
                pkmn.ability.as_str(),
                "sandforce" | "sandrush" | "sandveil" | "overcoat"
            );
            let item_imm = pkmn.item.as_str() == "safetygoggles";
            if immune || ability_imm || item_imm {
                0
            } else {
                base / 16
            }
        }
        Weather::Hail => {
            if pkmn.has_volatile(&ID_DIG) || pkmn.has_volatile(&ID_DIVE) {
                return 0;
            }
            let immune = pkmn.types.contains(&PokemonType::Ice);
            let ability_imm = matches!(
                pkmn.ability.as_str(),
                "icebody" | "snowcloak" | "overcoat" | "slushrush"
            );
            let item_imm = pkmn.item.as_str() == "safetygoggles";
            if immune || ability_imm || item_imm {
                0
            } else {
                base / 16
            }
        }
        _ => 0,
    }
}

#[derive(Clone, Copy)]
pub(crate) enum ItemResidual {
    Heal(u32),
    Damage(u32),
    None,
}

pub(crate) fn apply_leech_seed_residual(
    battle: &Battle,
    si: &mut StateInstructions,
    _status_phase_start_len: usize,
    handle: PokemonHandle,
    active_slot: usize,
    pkmn: &Pokemon,
    magic_guard: bool,
    current_hp: &mut u32,
) -> bool {
    if !pkmn.has_volatile(&ID_LEECHSEED) || magic_guard {
        return false;
    }

    let seed_source = pkmn.get_volatile(&ID_LEECHSEED).and_then(|state| {
        let src_side = state.get_int("source_side").map(|v| v as usize)?;
        let src_slot = state.get_int("source_slot").map(|v| v as usize)?;
        let seeder_handle = crate::engine::state::state_queries::active_handle_at_slot_after(
            battle, si, src_side, src_slot,
        )?;
        let (seeder_hp, _, seeder_fainted) = simulate_hp_after(battle, si, seeder_handle);
        if seeder_fainted || seeder_hp == 0 {
            return None;
        }
        Some(seeder_handle)
    });

    if let Some(seeder_handle) = seed_source {
        let drain = pkmn.maxhp / 8;
        if drain > 0 {
            let actual = drain.min(*current_hp);
            si.push(Instruction::Damage {
                pokemon: handle,
                amount: actual,
            });
            *current_hp = (*current_hp).saturating_sub(actual);
            let (seeder_hp, seeder_maxhp, seeder_fainted) =
                simulate_hp_after(battle, si, seeder_handle);
            if !seeder_fainted && seeder_hp > 0 && seeder_hp < seeder_maxhp {
                let cap = seeder_maxhp - seeder_hp;
                si.push(Instruction::Heal {
                    pokemon: seeder_handle,
                    amount: actual.min(cap),
                });
            }
            if *current_hp == 0 {
                si.push(Instruction::faint(handle, Some(active_slot), pkmn.boosts));
                return true;
            }
        }
    }

    false
}

pub(crate) fn item_residual_heal_or_damage(pkmn: &Pokemon) -> ItemResidual {
    let base = base_maxhp(pkmn);
    match pkmn.item.as_str() {
        "leftovers" => ItemResidual::Heal(base / 16),
        "blacksludge" => {
            if pkmn.types.contains(&PokemonType::Poison) {
                ItemResidual::Heal(base / 16)
            } else {
                ItemResidual::Damage(base / 8)
            }
        }
        "stickybarb" => ItemResidual::Damage(base / 8),
        _ => ItemResidual::None,
    }
}

/// Weather-ability residual: positive = heal, negative = damage.
pub(crate) fn ability_weather_residual(pkmn: &Pokemon, weather: Weather) -> Option<i32> {
    let maxhp = base_maxhp(pkmn) as i32;
    match pkmn.ability.as_str() {
        "icebody" if matches!(weather, Weather::Hail | Weather::Snow) => Some(maxhp / 16),
        "raindish" if matches!(weather, Weather::RainDance | Weather::PrimordialSea) => {
            Some(maxhp / 16)
        }
        "dryskin" => match weather {
            Weather::RainDance | Weather::PrimordialSea => Some(maxhp / 8),
            Weather::SunnyDay | Weather::DesolateLand => Some(-(maxhp / 8)),
            _ => None,
        },
        "solarpower" if matches!(weather, Weather::SunnyDay | Weather::DesolateLand) => {
            Some(-(maxhp / 8))
        }
        _ => None,
    }
}

/// Tick durations on end-of-turn volatiles and remove when 0. Yawn
/// expiry induces sleep; Perish Song expiry KOs.
pub(crate) fn tick_volatile_durations(battle: &Battle, si: &mut StateInstructions) -> Vec<usize> {
    static TICKED: std::sync::LazyLock<Vec<(&'static str, Id)>> =
        std::sync::LazyLock::new(|| {
            [
                "stall",
                "taunt",
                "encore",
                "disable",
                "lockedmove",
                "magnetrise",
                "healblock",
                "embargo",
                "telekinesis",
                "throatchop",
                "allyswitch",
                "lockon",
                "yawn",
                "perishsong",
                "slowstart",
                "syrupbomb",
                // Dynamax: 3-turn duration; activation stashes pre-Dynamax
                // maxhp so HP ratio is restored when the volatile expires.
                "dynamax",
            ]
            .iter()
            .map(|name| (*name, Id::new(name)))
            .collect()
        });
    let mut side_conditions_decremented: Vec<usize> = Vec::with_capacity(2);
    'outer: for (side_idx, side) in battle.sides.iter().enumerate() {
        for active_idx in side.active.iter() {
            let Some(idx) = active_idx else {
                continue;
            };
            let pkmn = &side.pokemon[*idx];
            let handle = PokemonHandle::new(side_idx, *idx);
            let (hp, _, fainted) = simulate_hp_after(battle, si, handle);
            if fainted || hp == 0 {
                continue;
            }
            let (status, status_state) = simulate_status_after(battle, si, handle);
            let boosts = simulate_boosts_after(battle, si, handle);
            for (vol_name, vol_id) in TICKED.iter() {
                let Some(state) = simulate_volatile_after(battle, si, handle, vol_id) else {
                    continue;
                };
                let vol_id = vol_id.clone();
                if *vol_name == "syrupbomb" {
                    let source_active = state
                        .get_int("source_side")
                        .zip(state.get_int("source_index"))
                        .map(|(side, index)| {
                            battle.sides[side as usize]
                                .current_slot(index as usize)
                                .is_some()
                        })
                        .unwrap_or(true);
                    if !source_active {
                        si.push(Instruction::RemoveVolatile {
                            pokemon: handle,
                            id: vol_id,
                            state,
                        });
                        continue;
                    }
                }
                if *vol_name == "lockedmove" && status == crate::types::StatusCondition::Slp {
                    si.push(Instruction::RemoveVolatile {
                        pokemon: handle,
                        id: vol_id,
                        state,
                    });
                    continue;
                }
                if *vol_name == "encore"
                    && encore_forced_move_out_of_pp_after_branch(pkmn, handle, &state, si)
                {
                    si.push(Instruction::RemoveVolatile {
                        pokemon: handle,
                        id: vol_id,
                        state,
                    });
                    continue;
                }
                let Some(dur) = state.duration else {
                    continue;
                };
                let new_dur = dur.saturating_sub(1);
                if *vol_name == "syrupbomb" && new_dur > 0 {
                    emit_boost_instruction(
                        battle,
                        handle,
                        handle,
                        &BoostsTable {
                            spe: -1,
                            ..Default::default()
                        },
                        si,
                    );
                }
                if new_dur == 0 {
                    let defer_side_condition_tick = *vol_name == "perishsong"
                        && faster_perish_side_condition_tick_pending(
                            battle,
                            si,
                            handle,
                            &side_conditions_decremented,
                        );
                    let mut simulated_target = pkmn.clone();
                    simulated_target.status = status;
                    simulated_target.status_state = status_state.clone();
                    let yawn_can_sleep = *vol_name == "yawn"
                        && status == crate::types::StatusCondition::None
                        && !any_active_uproar(battle)
                        && !crate::engine::effects::status::status_blocked_by_terrain(
                            battle,
                            handle,
                            crate::types::StatusCondition::Slp,
                        );
                    if yawn_can_sleep
                        && !status_target_immune(
                            &simulated_target,
                            crate::types::StatusCondition::Slp,
                            PokemonType::Normal,
                        )
                        && !status_blocked_by_ally_abilities(
                            battle,
                            handle,
                            handle,
                            crate::types::StatusCondition::Slp,
                        )
                    {
                        let new_state = crate::engine::effects::status::fresh_status_state("slp");
                        si.push(Instruction::SetStatus {
                            pokemon: handle,
                            old_status: status,
                            new_status: crate::types::StatusCondition::Slp,
                            old_status_state: status_state.clone(),
                            new_status_state: new_state,
                        });
                    }
                    if *vol_name == "perishsong" {
                        let actual = hp;
                        si.push(Instruction::Damage {
                            pokemon: handle,
                            amount: actual,
                        });
                        si.push(Instruction::faint(
                            handle,
                            battle.sides[side_idx].current_slot(handle.index),
                            boosts,
                        ));
                    }
                    if *vol_name == "lockedmove"
                        && status != crate::types::StatusCondition::Slp
                        && pkmn.ability.as_str() != "owntempo"
                        && !simulate_volatile_present_after(battle, si, handle, &ID_CONFUSION)
                    {
                        let mut confusion = crate::effect::EffectState::new(ID_CONFUSION.clone());
                        if battle.force_random_chance.is_some() {
                            confusion.set("time", crate::effect::EffectValue::Int(0));
                        }
                        si.push(Instruction::AddVolatile {
                            pokemon: handle,
                            id: ID_CONFUSION.clone(),
                            state: confusion,
                        });
                    }
                    si.push(Instruction::RemoveVolatile {
                        pokemon: handle,
                        id: vol_id.clone(),
                        state: state.clone(),
                    });
                    if *vol_name == "perishsong" {
                        if !defer_side_condition_tick
                            && side_has_duration_condition(battle, side_idx)
                            && !side_conditions_decremented.contains(&side_idx)
                            && !battle_ended_after(battle, si)
                        {
                            decrement_side_condition_durations_for_side(battle, si, side_idx);
                            side_conditions_decremented.push(side_idx);
                        }
                        if battle_ended_after(battle, si) {
                            break 'outer;
                        }
                    }
                } else {
                    let mut new_state = state.clone();
                    new_state.duration = Some(new_dur);
                    si.push(Instruction::RemoveVolatile {
                        pokemon: handle,
                        id: vol_id.clone(),
                        state: state.clone(),
                    });
                    si.push(Instruction::AddVolatile {
                        pokemon: handle,
                        id: vol_id.clone(),
                        state: new_state,
                    });
                }
            }
        }
    }
    side_conditions_decremented
}

fn faster_perish_side_condition_tick_pending(
    battle: &Battle,
    si: &StateInstructions,
    current: PokemonHandle,
    side_conditions_decremented: &[usize],
) -> bool {
    if !side_has_duration_condition(battle, current.side) {
        return false;
    }

    let ordered = active_handles_by_each_event_speed(battle, si);
    for handle in ordered {
        if handle == current {
            return false;
        }
        if handle.side == current.side || side_conditions_decremented.contains(&handle.side) {
            continue;
        }
        if !side_has_duration_condition(battle, handle.side) {
            continue;
        }
        let perish = simulate_volatile_after(battle, si, handle, &ID_PERISHSONG);
        if perish.and_then(|state| state.duration) == Some(1) {
            return true;
        }
    }

    false
}

fn side_has_duration_condition(battle: &Battle, side_idx: usize) -> bool {
    battle
        .sides
        .get(side_idx)
        .map(|side| {
            side.side_conditions
                .values()
                .any(|state| state.duration.is_some())
        })
        .unwrap_or(false)
}

pub(crate) fn decrement_weather_durations(battle: &Battle, si: &mut StateInstructions) {
    let (weather, weather_state) = simulate_weather_after(battle, si);
    if weather != Weather::None {
        if let Some(dur) = weather_state.duration {
            let new_dur = dur.saturating_sub(1);
            if new_dur == 0 {
                si.push(Instruction::SetWeather {
                    old_weather: weather,
                    new_weather: Weather::None,
                    old_state: weather_state.clone(),
                    new_state: crate::effect::EffectState::default(),
                });
                apply_forecast_for_weather_change(battle, Weather::None, si);
            } else {
                let mut new_state = weather_state.clone();
                new_state.duration = Some(new_dur);
                si.push(Instruction::SetWeather {
                    old_weather: weather,
                    new_weather: weather,
                    old_state: weather_state.clone(),
                    new_state,
                });
            }
        }
    }
}

pub(crate) fn decrement_terrain_durations(battle: &Battle, si: &mut StateInstructions) {
    let (terrain, terrain_state) = simulate_terrain_after(battle, si);
    if terrain != Terrain::None {
        if let Some(dur) = terrain_state.duration {
            let new_dur = dur.saturating_sub(1);
            if new_dur == 0 {
                si.push(Instruction::SetTerrain {
                    old_terrain: terrain,
                    new_terrain: Terrain::None,
                    old_state: terrain_state.clone(),
                    new_state: crate::effect::EffectState::default(),
                });
            } else {
                let mut new_state = terrain_state.clone();
                new_state.duration = Some(new_dur);
                si.push(Instruction::SetTerrain {
                    old_terrain: terrain,
                    new_terrain: terrain,
                    old_state: terrain_state.clone(),
                    new_state,
                });
            }
        }
    }
}

pub(crate) fn apply_healer_residual(battle: &Battle, si: &mut StateInstructions) {
    if battle.game_type == crate::types::GameType::Singles {
        return;
    }

    for (side_idx, side) in battle.sides.iter().enumerate() {
        for (healer_slot, healer_idx) in side.active.iter().enumerate() {
            let Some(healer_idx) = healer_idx else {
                continue;
            };
            let healer_handle = PokemonHandle::new(side_idx, *healer_idx);
            let (healer_hp, _, healer_fainted) = simulate_hp_after(battle, si, healer_handle);
            let ability = simulate_ability_after(battle, si, healer_handle);
            if healer_fainted
                || healer_hp == 0
                || ability.as_str() != "healer"
                || ability_suppressed_by_neutralizing_gas_after(battle, si, healer_handle, ability)
            {
                continue;
            }

            for (ally_slot, ally_idx) in side.active.iter().enumerate() {
                let Some(ally_idx) = ally_idx else {
                    continue;
                };
                if ally_slot == healer_slot || ally_slot.abs_diff(healer_slot) > 1 {
                    continue;
                }
                let ally_handle = PokemonHandle::new(side_idx, *ally_idx);
                let (ally_hp, _, ally_fainted) = simulate_hp_after(battle, si, ally_handle);
                let (status, status_state) = simulate_status_after(battle, si, ally_handle);
                if ally_fainted || ally_hp == 0 || status == StatusCondition::None {
                    continue;
                }
                si.push(Instruction::SetStatus {
                    pokemon: ally_handle,
                    old_status: status,
                    new_status: StatusCondition::None,
                    old_status_state: status_state,
                    new_status_state: crate::effect::EffectState::default(),
                });
            }
        }
    }
}

pub(crate) fn finish_end_of_turn_if_battle_ended(
    battle: &Battle,
    si: &mut StateInstructions,
) -> bool {
    if battle_ended_after(battle, si) {
        si.end_of_turn_triggered = true;
        true
    } else {
        false
    }
}

pub(crate) fn pending_lower_order_poison_ko_ends_battle_before_burn(
    battle: &Battle,
    si: &StateInstructions,
    burn_handle: PokemonHandle,
    status_residual_processed: &[PokemonHandle],
) -> bool {
    for (side_idx, side) in battle.sides.iter().enumerate() {
        for maybe_active in &side.active {
            let Some(idx) = maybe_active else {
                continue;
            };
            let handle = PokemonHandle::new(side_idx, *idx);
            if handle == burn_handle {
                continue;
            }
            if status_residual_processed.contains(&handle) {
                continue;
            }
            let pokemon = battle.get_pokemon(handle);
            if pokemon.ability.as_str() == "magicguard" || pokemon.ability.as_str() == "poisonheal"
            {
                continue;
            }
            let (hp, _, fainted) = simulate_hp_after(battle, si, handle);
            if fainted || hp == 0 {
                continue;
            }
            let (status, status_state) = simulate_status_after(battle, si, handle);
            let base = base_maxhp(pokemon);
            let poison_damage = match status {
                crate::types::StatusCondition::Psn => base / 8,
                crate::types::StatusCondition::Tox => {
                    let old_stage = status_state
                        .get("stage")
                        .and_then(|v| v.as_int())
                        .unwrap_or(0);
                    let new_stage = if old_stage < 15 {
                        old_stage + 1
                    } else {
                        old_stage
                    };
                    (base / 16).max(1).saturating_mul(new_stage as u32)
                }
                _ => 0,
            };
            if poison_damage < hp {
                continue;
            }

            let poisoned_side_has_other_living = battle.sides[side_idx]
                .pokemon
                .iter()
                .enumerate()
                .any(|(idx2, _)| {
                    if idx2 == handle.index {
                        return false;
                    }
                    let other = PokemonHandle::new(side_idx, idx2);
                    let (other_hp, _, other_fainted) = simulate_hp_after(battle, si, other);
                    !other_fainted && other_hp > 0
                });
            if poisoned_side_has_other_living {
                continue;
            }

            let burn_side_has_living = battle.sides[burn_handle.side]
                .pokemon
                .iter()
                .enumerate()
                .any(|(idx2, _)| {
                    let other = PokemonHandle::new(burn_handle.side, idx2);
                    let (other_hp, _, other_fainted) = simulate_hp_after(battle, si, other);
                    !other_fainted && other_hp > 0
                });
            if burn_side_has_living {
                return true;
            }
        }
    }
    false
}

fn is_threshold_berry_item(item: &str) -> bool {
    matches!(
        item,
        "sitrusberry"
            | "oranberry"
            | "figyberry"
            | "wikiberry"
            | "magoberry"
            | "aguavberry"
            | "iapapaberry"
            | "berryjuice"
            | "liechiberry"
            | "ganlonberry"
            | "salacberry"
            | "petayaberry"
            | "apicotberry"
            | "starfberry"
            | "lansatberry"
    )
}

pub(crate) fn apply_hp_threshold_items(battle: &Battle, si: &mut StateInstructions) {
    // Fast path: bail when no active holds a pinch-threshold berry and
    // no SetItem in the branch could install one.
    let any_threshold_item_held = battle.sides.iter().any(|side| {
        side.active.iter().any(|maybe| {
            maybe.is_some_and(|idx| is_threshold_berry_item(side.pokemon[idx].item.as_str()))
        })
    });
    let any_set_item = si
        .instruction_list
        .iter()
        .any(|i| matches!(i, Instruction::SetItem { .. }));
    if !any_threshold_item_held && !any_set_item {
        return;
    }

    for (side_idx, side) in battle.sides.iter().enumerate() {
        for active_idx in &side.active {
            let Some(idx) = active_idx else {
                continue;
            };
            let handle = PokemonHandle::new(side_idx, *idx);
            let (hp, maxhp, fainted) = simulate_hp_after(battle, si, handle);
            if fainted || hp == 0 {
                continue;
            }

            let (item, last_item) = {
                let r = simulate_item_after(battle, si, handle);
                (r.0.clone(), r.1.clone())
            };
            if !is_threshold_berry_item(item.as_str()) {
                continue;
            }
            if item_is_suppressed_after(battle, si, handle) {
                continue;
            }

            let half_hp = hp * 2 <= maxhp;
            let ability = simulate_ability_after(battle, si, handle);
            let pinch_hp = if ability.as_str() == "gluttony" {
                hp * 2 <= maxhp
            } else {
                hp * 4 <= maxhp
            };

            let unnerve = opponent_has_unnerve_after(battle, si, side_idx);
            let ripen = ability.as_str() == "ripen";
            // Heal Block blocks the heal-berry trigger entirely; the berry
            // is not consumed while the volatile is active.
            let heal_blocked = simulate_volatile_after(
                battle,
                si,
                handle,
                &crate::engine::core::ids::ID_HEALBLOCK,
            )
            .is_some();
            let heal_amount: Option<u32> = if unnerve || heal_blocked {
                None
            } else {
                match item.as_str() {
                    "sitrusberry" if half_hp => Some(maxhp / 4),
                    "oranberry" if half_hp => Some(10),
                    "figyberry" | "wikiberry" | "magoberry" | "aguavberry" | "iapapaberry"
                        if pinch_hp =>
                    {
                        Some(maxhp / 3)
                    }
                    "berryjuice" if half_hp => Some(20),
                    _ => None,
                }
            };

            if let Some(mut heal) = heal_amount {
                if ripen {
                    heal *= 2;
                }
                let cap = maxhp - hp;
                let actual = heal.min(cap);
                if actual > 0 {
                    si.push(Instruction::Heal {
                        pokemon: handle,
                        amount: actual,
                    });
                }
                si.push(Instruction::consume_item(handle, item.clone(), last_item.clone()));
                append_symbiosis_after_item_use(battle, si, handle, &item);
            }

            if !unnerve && pinch_hp {
                let mut boosted = simulate_boosts_after(battle, si, handle);
                let mut changed = false;
                match item.as_str() {
                    "liechiberry" if boosted.atk < 6 => {
                        boosted.atk += 1;
                        changed = true;
                    }
                    "ganlonberry" if boosted.def < 6 => {
                        boosted.def += 1;
                        changed = true;
                    }
                    "salacberry" if boosted.spe < 6 => {
                        boosted.spe += 1;
                        changed = true;
                    }
                    "petayaberry" if boosted.spa < 6 => {
                        boosted.spa += 1;
                        changed = true;
                    }
                    "apicotberry" if boosted.spd < 6 => {
                        boosted.spd += 1;
                        changed = true;
                    }
                    _ => {}
                }
                if changed {
                    let post_item = {
                        let p = simulate_item_after(battle, si, handle);
                        (p.0.clone(), p.1.clone())
                    };
                    si.push(Instruction::SetBoosts {
                        pokemon: handle,
                        old: simulate_boosts_after(battle, si, handle),
                        new: boosted,
                    });
                    si.push(Instruction::consume_item(handle, post_item.0.clone(), post_item.1.clone()));
                    append_symbiosis_after_item_use(battle, si, handle, &post_item.0);
                }

                match item.as_str() {
                    "lansatberry" => {
                        let post_item = {
                            let p = simulate_item_after(battle, si, handle);
                            (p.0.clone(), p.1.clone())
                        };
                        if post_item.0.as_str() == "lansatberry" {
                            si.push(Instruction::consume_item(handle, post_item.0.clone(), post_item.1.clone()));
                            if !simulate_volatile_present_after(battle, si, handle, &ID_FOCUSENERGY)
                            {
                                si.push(Instruction::AddVolatile {
                                    pokemon: handle,
                                    id: ID_FOCUSENERGY.clone(),
                                    state: crate::effect::EffectState::new(ID_FOCUSENERGY.clone()),
                                });
                            }
                            append_symbiosis_after_item_use(battle, si, handle, &post_item.0);
                        }
                    }
                    "starfberry" => {
                        let post_item = {
                            let p = simulate_item_after(battle, si, handle);
                            (p.0.clone(), p.1.clone())
                        };
                        if post_item.0.as_str() == "starfberry" {
                            let old = simulate_boosts_after(battle, si, handle);
                            let mut new = old;
                            let boost = if ripen { 4 } else { 2 };
                            if new.atk < 6 {
                                new.atk = (new.atk + boost).min(6);
                            } else if new.def < 6 {
                                new.def = (new.def + boost).min(6);
                            } else if new.spa < 6 {
                                new.spa = (new.spa + boost).min(6);
                            } else if new.spd < 6 {
                                new.spd = (new.spd + boost).min(6);
                            } else if new.spe < 6 {
                                new.spe = (new.spe + boost).min(6);
                            } else if new.accuracy < 6 {
                                new.accuracy = (new.accuracy + boost).min(6);
                            } else if new.evasion < 6 {
                                new.evasion = (new.evasion + boost).min(6);
                            }
                            if new != old {
                                si.push(Instruction::SetBoosts {
                                    pokemon: handle,
                                    old,
                                    new,
                                });
                            }
                            si.push(Instruction::consume_item(handle, post_item.0.clone(), post_item.1.clone()));
                            append_symbiosis_after_item_use(battle, si, handle, &post_item.0);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

pub(crate) fn apply_micle_berry_residual_items(battle: &Battle, si: &mut StateInstructions) {
    for (side_idx, side) in battle.sides.iter().enumerate() {
        for active_idx in &side.active {
            let Some(idx) = active_idx else {
                continue;
            };
            let handle = PokemonHandle::new(side_idx, *idx);
            let (hp, maxhp, fainted) = simulate_hp_after(battle, si, handle);
            if fainted || hp == 0 || item_is_suppressed_after(battle, si, handle) {
                continue;
            }

            let (item, last_item) = { let r = simulate_item_after(battle, si, handle); (r.0.clone(), r.1.clone()) };
            if item.as_str() != "micleberry" {
                continue;
            }

            let ability = simulate_ability_after(battle, si, handle);
            let pinch_hp = if ability.as_str() == "gluttony" {
                hp * 2 <= maxhp
            } else {
                hp * 4 <= maxhp
            };
            if !pinch_hp || opponent_has_unnerve_after(battle, si, side_idx) {
                continue;
            }

            let id = item.clone();
            si.push(Instruction::consume_item(handle, item.clone(), last_item.clone()));
            si.push(Instruction::AddVolatile {
                pokemon: handle,
                id: id.clone(),
                state: crate::effect::EffectState::new(id),
            });
            append_symbiosis_after_item_use(battle, si, handle, &item);
        }
    }
}

pub(crate) fn apply_gold_berry_residual_items(battle: &Battle, si: &mut StateInstructions) {
    for (side_idx, side) in battle.sides.iter().enumerate() {
        for active_idx in &side.active {
            let Some(idx) = active_idx else {
                continue;
            };
            let handle = PokemonHandle::new(side_idx, *idx);
            let (hp, maxhp, fainted) = simulate_hp_after(battle, si, handle);
            if fainted || hp == 0 || hp * 2 > maxhp {
                continue;
            }
            if item_is_suppressed_after(battle, si, handle)
                || opponent_has_unnerve_after(battle, si, side_idx)
            {
                continue;
            }
            let (item, last_item) = { let r = simulate_item_after(battle, si, handle); (r.0.clone(), r.1.clone()) };
            let heal = match item.as_str() {
                "berry" => 10,
                "goldberry" => 30,
                _ => continue,
            };
            let ripen = simulate_ability_after(battle, si, handle).as_str() == "ripen";
            let heal = if ripen { heal * 2 } else { heal };
            let actual = heal.min(maxhp.saturating_sub(hp));
            if actual > 0 {
                si.push(Instruction::Heal {
                    pokemon: handle,
                    amount: actual,
                });
            }
            si.push(Instruction::consume_item(handle, item.clone(), last_item.clone()));
            append_symbiosis_after_item_use(battle, si, handle, &item);
        }
    }
}

pub(crate) fn apply_status_orb_residual_items(battle: &Battle, si: &mut StateInstructions) {
    // Read terrain after the pending decrement so a Misty Terrain that
    // expired this turn doesn't spuriously block the orb's self-inflict.
    let (simulated_terrain, _) =
        crate::engine::state::state_after::simulate_terrain_after(battle, si);
    for (side_idx, side) in battle.sides.iter().enumerate() {
        for active_idx in &side.active {
            let Some(idx) = active_idx else {
                continue;
            };
            let pkmn = &side.pokemon[*idx];
            let handle = PokemonHandle::new(side_idx, *idx);
            let (hp, _, fainted) = simulate_hp_after(battle, si, handle);
            if fainted || hp == 0 || item_is_suppressed_after(battle, si, handle) {
                continue;
            }

            let (status, status_state) = simulate_status_after(battle, si, handle);
            if status != crate::types::StatusCondition::None {
                continue;
            }
            let item = simulate_item_after(battle, si, handle).0.clone();
            let status_orb = match item.as_str() {
                "toxicorb" => Some((crate::types::StatusCondition::Tox, "tox")),
                "flameorb" => Some((crate::types::StatusCondition::Brn, "brn")),
                _ => None,
            };
            if let Some((new_st, tag)) = status_orb {
                if !status_target_immune(pkmn, new_st, PokemonType::Normal)
                    && !crate::engine::effects::status::status_blocked_by_terrain_at(
                        battle,
                        handle,
                        new_st,
                        simulated_terrain,
                    )
                {
                    let new_state = fresh_status_state(tag);
                    si.push(Instruction::SetStatus {
                        pokemon: handle,
                        old_status: status,
                        new_status: new_st,
                        old_status_state: status_state,
                        new_status_state: new_state,
                    });
                }
            }
        }
    }
}

pub(crate) fn clear_per_turn_volatiles(battle: &Battle, si: &mut StateInstructions) {
    static PER_TURN_VOLS: std::sync::LazyLock<Vec<Id>> = std::sync::LazyLock::new(|| {
        [
            "protect",
            "detect",
            "spikyshield",
            "banefulbunker",
            "kingsshield",
            "obstruct",
            "silktrap",
            "burningbulwark",
            "maxguard",
            "flinch",
            "roost",
            "magiccoat",
            "snatch",
            "helpinghand",
            "followme",
            "ragepowder",
            "spotlight",
            "electrify",
            "craftyshield",
            "matblock",
            "quickguard",
            "wideguard",
            "endure",
            "focuspunch",
        ]
        .iter()
        .map(|name| Id::new(name))
        .collect()
    });
    for (side_idx, side) in battle.sides.iter().enumerate() {
        for (slot, active_idx) in side.active.iter().enumerate() {
            let Some(idx) = active_idx else {
                continue;
            };
            let pkmn = &side.pokemon[*idx];
            if pkmn.fainted {
                continue;
            }
            let _ = (side_idx, slot);
            for vol_id in PER_TURN_VOLS.iter() {
                if let Some(state) = pkmn.get_volatile(vol_id) {
                    si.push(Instruction::RemoveVolatile {
                        pokemon: PokemonHandle::new(side_idx, *idx),
                        id: vol_id.clone(),
                        state: state.clone(),
                    });
                }
            }
        }
    }
}

/// Append end-of-turn residuals to `si`. Call after the turn's
/// move-pair outcomes have been applied, before reversing.
pub(crate) fn generate_end_of_turn_instructions(battle: &Battle, si: &mut StateInstructions) {
    if battle_ended_after(battle, si) {
        si.end_of_turn_triggered = true;
        return;
    }

    // Capture pre-decrement terrain: the final Grassy Terrain tick must
    // still heal before the field ends later in this residual phase.
    let terrain_for_residual = simulate_terrain_kind_after(battle, si);

    decrement_weather_durations(battle, si);
    let current_weather = effective_weather_after(battle, si);

    resolve_future_move_slot_conditions(battle, si);

    let mut weather_caused_faint = false;
    for (side_idx, side) in battle.sides.iter().enumerate() {
        for maybe_active in side.active.iter() {
            let Some(idx) = maybe_active else {
                continue;
            };
            let pkmn = &side.pokemon[*idx];
            let handle = PokemonHandle::new(side_idx, *idx);
            let (current_hp, _, fainted) = simulate_hp_after(battle, si, handle);
            if fainted || current_hp == 0 || pkmn.ability.as_str() == "magicguard" {
                continue;
            }

            let weather_dmg = weather_residual_damage(pkmn, current_weather);
            if weather_dmg == 0 {
                continue;
            }

            let actual = weather_dmg.min(current_hp);
            si.push(Instruction::Damage {
                pokemon: handle,
                amount: actual,
            });
            if actual == current_hp {
                si.push(Instruction::faint(handle, Some(*idx), pkmn.boosts));
                weather_caused_faint = true;
            }
        }
    }
    if weather_caused_faint && finish_end_of_turn_if_battle_ended(battle, si) {
        return;
    }

    // Wish fires after weather residual and heals whichever Pokemon
    // currently occupies the slot.
    for (side_idx, side) in battle.sides.iter().enumerate() {
        for (slot, maybe_active) in side.active.iter().enumerate() {
            if let Some(wish_state) = side.get_slot_condition(slot, &ID_WISH).cloned() {
                let dur = wish_state.duration.unwrap_or(0);
                if dur <= 1 {
                    if let Some(idx) = maybe_active {
                        let handle = PokemonHandle::new(side_idx, *idx);
                        let (hp, maxhp, fainted) = simulate_hp_after(battle, si, handle);
                        if !fainted && hp > 0 && hp < maxhp {
                            let wish_hp = wish_state
                                .get_int("hp")
                                .map(|v| v as u32)
                                .unwrap_or(maxhp / 2);
                            let cap = maxhp - hp;
                            let actual = wish_hp.min(cap);
                            if actual > 0 {
                                si.push(Instruction::Heal {
                                    pokemon: handle,
                                    amount: actual,
                                });
                            }
                        }
                    }
                    si.push(Instruction::SetSlotCondition {
                        side: side_idx,
                        slot,
                        id: ID_WISH.clone(),
                        old: Some(wish_state),
                        new: None,
                    });
                } else {
                    let mut new_state = wish_state.clone();
                    new_state.duration = Some(dur - 1);
                    si.push(Instruction::SetSlotCondition {
                        side: side_idx,
                        slot,
                        id: ID_WISH.clone(),
                        old: Some(wish_state),
                        new: Some(new_state),
                    });
                }
            }
        }
    }

    for (side_idx, side) in battle.sides.iter().enumerate() {
        for maybe_active in side.active.iter() {
            let Some(idx) = maybe_active else {
                continue;
            };
            let pkmn = &side.pokemon[*idx];
            let handle = PokemonHandle::new(side_idx, *idx);
            let (current_hp, maxhp, fainted) = simulate_hp_after(battle, si, handle);
            if fainted || current_hp == 0 {
                continue;
            }

            let healing_blocked =
                simulate_volatile_present_after(battle, si, handle, &ID_HEALBLOCK);
            if !healing_blocked
                && terrain_for_residual == Terrain::GrassyTerrain
                && is_grounded(pkmn)
                && current_hp < maxhp
            {
                let heal = base_maxhp(pkmn) / 16;
                if heal > 0 {
                    let cap = maxhp - current_hp;
                    let actual = heal.min(cap);
                    si.push(Instruction::Heal {
                        pokemon: handle,
                        amount: actual,
                    });
                }
            }
        }
    }

    let mut ability_weather_caused_faint = false;
    for (side_idx, side) in battle.sides.iter().enumerate() {
        for maybe_active in side.active.iter() {
            let Some(idx) = maybe_active else {
                continue;
            };
            let pkmn = &side.pokemon[*idx];
            let handle = PokemonHandle::new(side_idx, *idx);
            let (current_hp, maxhp, fainted) = simulate_hp_after(battle, si, handle);
            if fainted || current_hp == 0 {
                continue;
            }

            let healing_blocked =
                simulate_volatile_present_after(battle, si, handle, &ID_HEALBLOCK);
            let magic_guard = pkmn.ability.as_str() == "magicguard";
            let ability_suppressed =
                crate::engine::effects::suppression::ability_is_suppressed_now(
                    battle,
                    handle,
                    &pkmn.ability,
                );
            let residual_delta = if ability_suppressed {
                None
            } else {
                ability_weather_residual(pkmn, current_weather)
            };
            if let Some(delta) = residual_delta {
                if delta > 0 && !healing_blocked && current_hp < maxhp {
                    let cap = maxhp - current_hp;
                    let actual = (delta as u32).min(cap);
                    if actual > 0 {
                        si.push(Instruction::Heal {
                            pokemon: handle,
                            amount: actual,
                        });
                    }
                } else if delta < 0 && !magic_guard {
                    let dmg = (-delta) as u32;
                    let actual = dmg.min(current_hp);
                    si.push(Instruction::Damage {
                        pokemon: handle,
                        amount: actual,
                    });
                    if actual == current_hp {
                        si.push(Instruction::faint(handle, Some(*idx), pkmn.boosts));
                        ability_weather_caused_faint = true;
                    }
                }
            }
        }
    }
    if ability_weather_caused_faint && finish_end_of_turn_if_battle_ended(battle, si) {
        return;
    }

    apply_healer_residual(battle, si);

    let mut item_residual_caused_faint = false;
    for (side_idx, side) in battle.sides.iter().enumerate() {
        for maybe_active in side.active.iter() {
            let Some(idx) = maybe_active else {
                continue;
            };
            let pkmn = &side.pokemon[*idx];
            let handle = PokemonHandle::new(side_idx, *idx);
            let (current_hp, maxhp, fainted) = simulate_hp_after(battle, si, handle);
            if fainted || current_hp == 0 {
                continue;
            }

            let healing_blocked =
                simulate_volatile_present_after(battle, si, handle, &ID_HEALBLOCK);
            let magic_guard = pkmn.ability.as_str() == "magicguard";
            if item_is_suppressed_after(battle, si, handle) {
                continue;
            }
            let heal = item_residual_heal_or_damage(pkmn);
            match heal {
                ItemResidual::Heal(n) if !healing_blocked && n > 0 && current_hp < maxhp => {
                    let cap = maxhp - current_hp;
                    let actual = n.min(cap);
                    si.push(Instruction::Heal {
                        pokemon: handle,
                        amount: actual,
                    });
                }
                ItemResidual::Damage(n) if n > 0 && !magic_guard => {
                    let actual = n.min(current_hp);
                    si.push(Instruction::Damage {
                        pokemon: handle,
                        amount: actual,
                    });
                    if actual == current_hp {
                        si.push(Instruction::faint(handle, Some(*idx), pkmn.boosts));
                        item_residual_caused_faint = true;
                    }
                }
                _ => {}
            }
        }
    }
    if item_residual_caused_faint && finish_end_of_turn_if_battle_ended(battle, si) {
        return;
    }

    let status_phase_start_len = si.instruction_list.len();
    let mut status_residual_processed: Vec<PokemonHandle> = Vec::with_capacity(4);
    for handle in active_handles_by_each_event_speed(battle, si) {
        let side_idx = handle.side;
        let idx = handle.index;
        let pkmn = battle.get_pokemon(handle);
        let (sim_hp, _, sim_fainted) = simulate_hp_after(battle, si, handle);
        if sim_fainted || sim_hp == 0 {
            continue;
        }

        let magic_guard = pkmn.ability.as_str() == "magicguard";
        let mut current_hp = sim_hp;
        let (sim_status, sim_status_state) = simulate_status_after(battle, si, handle);
        let mut current_status = sim_status;
        let mut current_status_state = sim_status_state;
        let healing_blocked = simulate_volatile_present_after(battle, si, handle, &ID_HEALBLOCK);

        if pkmn.ability.as_str() == "hydration"
            && matches!(current_weather, Weather::RainDance | Weather::PrimordialSea)
            && current_status != crate::types::StatusCondition::None
        {
            si.push(Instruction::SetStatus {
                pokemon: handle,
                old_status: current_status,
                new_status: crate::types::StatusCondition::None,
                old_status_state: current_status_state.clone(),
                new_status_state: crate::effect::EffectState::default(),
            });
            current_status = crate::types::StatusCondition::None;
            current_status_state = crate::effect::EffectState::default();
        }

        if pkmn.ability.as_str() == "shedskin"
            && current_status != crate::types::StatusCondition::None
        {
            si.push(Instruction::SetStatus {
                pokemon: handle,
                old_status: current_status,
                new_status: crate::types::StatusCondition::None,
                old_status_state: current_status_state.clone(),
                new_status_state: crate::effect::EffectState::default(),
            });
            current_status = crate::types::StatusCondition::None;
            current_status_state = crate::effect::EffectState::default();
        }

        if !healing_blocked
            && pkmn.ability.as_str() == "poisonheal"
            && matches!(
                current_status,
                crate::types::StatusCondition::Psn | crate::types::StatusCondition::Tox
            )
        {
            let heal = pkmn.maxhp / 8;
            let cap = pkmn.maxhp - current_hp;
            let actual = heal.min(cap);
            if actual > 0 {
                si.push(Instruction::Heal {
                    pokemon: handle,
                    amount: actual,
                });
                current_hp = current_hp.saturating_add(actual);
            }
        }

        if apply_leech_seed_residual(
            battle,
            si,
            status_phase_start_len,
            handle,
            idx,
            pkmn,
            magic_guard,
            &mut current_hp,
        ) {
            if finish_end_of_turn_if_battle_ended(battle, si) {
                return;
            }
            continue;
        }

        let aqua = pkmn.has_volatile(&ID_AQUARING);
        let ingrain = pkmn.has_volatile(&ID_INGRAIN);
        if !healing_blocked && (aqua || ingrain) && current_hp < pkmn.maxhp {
            let heal = pkmn.maxhp / 16;
            if heal > 0 {
                let cap = pkmn.maxhp - current_hp;
                let actual = heal.min(cap);
                si.push(Instruction::Heal {
                    pokemon: handle,
                    amount: actual,
                });
                current_hp = current_hp.saturating_add(actual);
            }
        }

        // Status residuals (psn/tox order 9, burn order 10).
        if !magic_guard {
            if current_status == crate::types::StatusCondition::Tox
                && pkmn.ability.as_str() != "poisonheal"
            {
                let old_stage = current_status_state
                    .get("stage")
                    .and_then(|v| v.as_int())
                    .unwrap_or(0);
                let new_stage = if old_stage < 15 {
                    old_stage + 1
                } else {
                    old_stage
                };
                let mut new_state = current_status_state.clone();
                new_state.data_mut().insert(
                    "stage".to_string(),
                    crate::effect::EffectValue::Int(new_stage),
                );
                si.push(Instruction::SetStatus {
                    pokemon: handle,
                    old_status: crate::types::StatusCondition::Tox,
                    new_status: crate::types::StatusCondition::Tox,
                    old_status_state: current_status_state.clone(),
                    new_status_state: new_state.clone(),
                });
                let per_stage = (pkmn.maxhp / 16).max(1);
                let status_dmg = per_stage.saturating_mul(new_stage as u32);
                if status_dmg > 0 {
                    let actual = status_dmg.min(current_hp);
                    si.push(Instruction::Damage {
                        pokemon: handle,
                        amount: actual,
                    });
                    current_hp = current_hp.saturating_sub(actual);
                    if current_hp == 0 {
                        status_residual_processed.push(handle);
                        si.push(Instruction::faint(handle, Some(idx), pkmn.boosts));
                        if finish_end_of_turn_if_battle_ended(battle, si) {
                            return;
                        }
                        continue;
                    }
                }
                status_residual_processed.push(handle);
            } else {
                let skip_burn_for_terminal_poison = current_status
                    == crate::types::StatusCondition::Brn
                    && pending_lower_order_poison_ko_ends_battle_before_burn(
                        battle,
                        si,
                        handle,
                        &status_residual_processed,
                    );
                let status_dmg = if skip_burn_for_terminal_poison
                    && current_status == crate::types::StatusCondition::Brn
                {
                    0
                } else {
                    status_residual_damage(pkmn, current_status, false)
                };
                if status_dmg > 0 {
                    let actual = status_dmg.min(current_hp);
                    si.push(Instruction::Damage {
                        pokemon: handle,
                        amount: actual,
                    });
                    current_hp = current_hp.saturating_sub(actual);
                    if current_hp == 0 {
                        if matches!(
                            current_status,
                            crate::types::StatusCondition::Brn
                                | crate::types::StatusCondition::Psn
                                | crate::types::StatusCondition::Tox
                        ) {
                            status_residual_processed.push(handle);
                        }
                        si.push(Instruction::faint(handle, Some(idx), pkmn.boosts));
                        if finish_end_of_turn_if_battle_ended(battle, si) {
                            return;
                        }
                        continue;
                    }
                }
                if matches!(
                    current_status,
                    crate::types::StatusCondition::Brn
                        | crate::types::StatusCondition::Psn
                        | crate::types::StatusCondition::Tox
                ) {
                    status_residual_processed.push(handle);
                }
            }
        }

        let salt_cure = salt_cure_residual_damage(pkmn, magic_guard);
        if salt_cure > 0 {
            let actual = salt_cure.min(current_hp);
            si.push(Instruction::Damage {
                pokemon: handle,
                amount: actual,
            });
            current_hp = current_hp.saturating_sub(actual);
            if current_hp == 0 {
                si.push(Instruction::faint(handle, Some(idx), pkmn.boosts));
                continue;
            }
        }

        // Partial-trap residual: 1/8 maxhp per turn (1/6 with Binding
        // Band). Positive durations decrement before damage; duration=1
        // ends without damage. Force-max-damage mode stores duration=0,
        // which never decrements, so the trap damages until the source
        // leaves or the volatile is explicitly cleared.
        if let Some(pt_state) = pkmn.get_volatile(&ID_PARTIALLYTRAPPED).cloned() {
            let src_side = pt_state.get_int("source_side").map(|v| v as usize);
            let src_index = pt_state.get_int("source_index").map(|v| v as usize);
            let source_alive = match (src_side, src_index) {
                (Some(ss), Some(si_)) => {
                    partial_trap_source_alive(battle, si, ss, si_, &status_residual_processed)
                }
                _ => false,
            };
            if !source_alive {
                si.push(Instruction::RemoveVolatile {
                    pokemon: handle,
                    id: ID_PARTIALLYTRAPPED.clone(),
                    state: pt_state,
                });
            } else if pt_state.duration == Some(1) {
                si.push(Instruction::RemoveVolatile {
                    pokemon: handle,
                    id: ID_PARTIALLYTRAPPED.clone(),
                    state: pt_state,
                });
            } else {
                let active_state = if let Some(dur) = pt_state.duration.filter(|&dur| dur > 1) {
                    let mut new_state = pt_state.clone();
                    new_state.duration = Some(dur - 1);
                    si.push(Instruction::RemoveVolatile {
                        pokemon: handle,
                        id: ID_PARTIALLYTRAPPED.clone(),
                        state: pt_state.clone(),
                    });
                    si.push(Instruction::AddVolatile {
                        pokemon: handle,
                        id: ID_PARTIALLYTRAPPED.clone(),
                        state: new_state.clone(),
                    });
                    new_state
                } else {
                    pt_state.clone()
                };

                if !magic_guard {
                    let divisor = active_state
                        .get_int("boundDivisor")
                        .map(|v| v as u32)
                        .unwrap_or(8)
                        .max(1);
                    let damage = (pkmn.maxhp / divisor).max(1);
                    let actual = damage.min(current_hp);
                    si.push(Instruction::Damage {
                        pokemon: handle,
                        amount: actual,
                    });
                    current_hp = current_hp.saturating_sub(actual);
                    if current_hp == 0 {
                        si.push(Instruction::faint(handle, Some(idx), pkmn.boosts));
                        continue;
                    }
                }
            }
        }

        let curse_dmg = curse_residual_damage(pkmn, magic_guard);
        if curse_dmg > 0 {
            let actual = curse_dmg.min(current_hp);
            si.push(Instruction::Damage {
                pokemon: handle,
                amount: actual,
            });
            current_hp = current_hp.saturating_sub(actual);
            if current_hp == 0 {
                si.push(Instruction::faint(handle, Some(idx), pkmn.boosts));
                continue;
            }
        }

        if current_status == crate::types::StatusCondition::Slp && !magic_guard {
            let other_side = 1 - side_idx;
            let mut sources = 0u32;
            for fi in battle.sides[other_side].active.iter().flatten() {
                let foe = &battle.sides[other_side].pokemon[*fi];
                if !foe.fainted && foe.ability.as_str() == "baddreams" {
                    sources += 1;
                }
            }
            if sources > 0 {
                let dmg = (pkmn.maxhp / 8) * sources;
                if dmg > 0 {
                    let actual = dmg.min(current_hp);
                    si.push(Instruction::Damage {
                        pokemon: handle,
                        amount: actual,
                    });
                    current_hp = current_hp.saturating_sub(actual);
                    if current_hp == 0 {
                        si.push(Instruction::faint(handle, Some(idx), pkmn.boosts));
                        continue;
                    }
                }
            }
        }
    }

    if !battle_ended_after(battle, si) {
        decrement_terrain_durations(battle, si);
    }

    // Harvest is normally 50% out of sun, but the end-of-turn pipeline
    // is single-branch so we can't fork. Restore deterministically in
    // sun (100%) and skip the 50% chance otherwise.
    let weather = effective_weather_after(battle, si);
    let in_sun = matches!(weather, Weather::SunnyDay | Weather::DesolateLand);
    for (side_idx, side) in battle.sides.iter().enumerate() {
        for maybe_active in side.active.iter() {
            let Some(idx) = maybe_active else {
                continue;
            };
            let pkmn = &side.pokemon[*idx];
            if pkmn.fainted || pkmn.hp == 0 {
                continue;
            }
            let handle = PokemonHandle::new(side_idx, *idx);
            let (hp, _, fainted) = simulate_hp_after(battle, si, handle);
            if fainted || hp == 0 {
                continue;
            }
            if pkmn.ability.as_str() != "harvest" {
                continue;
            }
            if !in_sun {
                continue;
            }
            let (item, last_item) = { let r = simulate_item_after(battle, si, handle); (r.0.clone(), r.1.clone()) };
            if !item.is_empty() || last_item.is_empty() {
                continue;
            }
            let is_berry = battle
                .dex
                .get_item(&last_item)
                .is_some_and(|i| i.is_berry);
            if !is_berry {
                continue;
            }
            si.push(Instruction::SetItem {
                pokemon: handle,
                old_item: item.clone(),
                new_item: last_item.clone(),
                old_last_item: last_item.clone(),
                new_last_item: Id::none(),
            });
        }
    }

    // EoT boost abilities (Speed Boost, Moody, Hunger Switch). Fast
    // path: skip the Vec allocation when nothing in scope could trigger.
    let any_boost_ability_active = battle.sides.iter().any(|side| {
        side.active.iter().any(|maybe| {
            maybe.is_some_and(|idx| {
                matches!(
                    side.pokemon[idx].ability.as_str(),
                    "speedboost" | "moody" | "hungerswitch"
                )
            })
        })
    });
    // Pending ability or active-slot mutation could install a holder
    // mid-branch, so the full walk is needed when one is present.
    let any_branch_change = si.instruction_list.iter().any(|i| {
        matches!(
            i,
            Instruction::SetAbility { .. } | Instruction::SetActiveSlot { .. }
        )
    });
    if !any_boost_ability_active && !any_branch_change {
    } else {
    for handle in active_holders_after(battle, si) {
        let pkmn = battle.get_pokemon(handle);
        if pkmn.fainted || pkmn.hp == 0 {
            continue;
        }
        let (hp, _, fainted) = simulate_hp_after(battle, si, handle);
        if fainted || hp == 0 {
            continue;
        }

        if pkmn.ability.as_str() == "speedboost"
            && !pkmn.newly_switched
            && simulate_boosts_after(battle, si, handle).spe < 6
        {
            let spe_up = crate::stats::BoostsTable {
                spe: 1,
                ..Default::default()
            };
            emit_boost_instruction(battle, handle, handle, &spe_up, si);
        }

        // Moody: +2 to one stat, -1 to another (different) stat. Acc
        // and evasion are excluded in Gen 9. Deterministic mode picks
        // the first eligible stat in each direction.
        if pkmn.ability.as_str() == "moody" {
            let boosts_now = simulate_boosts_after(battle, si, handle);
            let stat_getters: [(
                fn(&crate::stats::BoostsTable) -> i8,
                crate::stats::BoostsTable,
            ); 5] = [
                (
                    |b| b.atk,
                    crate::stats::BoostsTable {
                        atk: 1,
                        ..Default::default()
                    },
                ),
                (
                    |b| b.def,
                    crate::stats::BoostsTable {
                        def: 1,
                        ..Default::default()
                    },
                ),
                (
                    |b| b.spa,
                    crate::stats::BoostsTable {
                        spa: 1,
                        ..Default::default()
                    },
                ),
                (
                    |b| b.spd,
                    crate::stats::BoostsTable {
                        spd: 1,
                        ..Default::default()
                    },
                ),
                (
                    |b| b.spe,
                    crate::stats::BoostsTable {
                        spe: 1,
                        ..Default::default()
                    },
                ),
            ];

            let plus_idx = stat_getters
                .iter()
                .position(|(get, _)| get(&boosts_now) < 6);

            if let Some(pi) = plus_idx {
                let mut plus_delta = crate::stats::BoostsTable::default();
                let plus_unit = &stat_getters[pi].1;
                plus_delta.atk = plus_unit.atk * 2;
                plus_delta.def = plus_unit.def * 2;
                plus_delta.spa = plus_unit.spa * 2;
                plus_delta.spd = plus_unit.spd * 2;
                plus_delta.spe = plus_unit.spe * 2;
                emit_boost_instruction(battle, handle, handle, &plus_delta, si);

                let boosts_after_plus = simulate_boosts_after(battle, si, handle);
                let minus_idx = stat_getters
                    .iter()
                    .enumerate()
                    .position(|(i, (get, _))| i != pi && get(&boosts_after_plus) > -6);

                if let Some(_mi) = minus_idx {
                    let minus_unit = &stat_getters[_mi].1;
                    let mut minus_delta = crate::stats::BoostsTable::default();
                    minus_delta.atk = -minus_unit.atk;
                    minus_delta.def = -minus_unit.def;
                    minus_delta.spa = -minus_unit.spa;
                    minus_delta.spd = -minus_unit.spd;
                    minus_delta.spe = -minus_unit.spe;
                    emit_boost_instruction(battle, handle, handle, &minus_delta, si);
                }
            }
        }

        if pkmn.ability.as_str() == "hungerswitch" {
            let current_species = simulate_species_after(battle, si, handle);
            let next_species = match current_species.as_str() {
                "morpeko" => Some(Id::new("morpekohangry")),
                "morpekohangry" => Some(Id::new("morpeko")),
                _ => None,
            };
            if let Some(next_species) = next_species {
                append_forme_change_instructions(battle, si, handle, next_species);
            }
        }
    }
    }

    let battle_ended_before_volatile_ticks = battle_ended_after(battle, si);
    let mut side_conditions_decremented_during_volatile = Vec::new();

    if !battle_ended_before_volatile_ticks {
        side_conditions_decremented_during_volatile = tick_volatile_durations(battle, si);
        // Pseudo-weather (Magic Room etc.) expires before residual items
        // so status orbs can trigger on the same upkeep step.
        decrement_pseudo_weather_durations(battle, si);
        apply_status_based_item_triggers(battle, si);

        apply_hp_threshold_items(battle, si);
        apply_gold_berry_residual_items(battle, si);
        apply_status_orb_residual_items(battle, si);
        apply_unburden_item_trigger(battle, si);
    }

    // Duration decrements still run after a Perish Song KO but not
    // after HP/status residuals have made the battle terminal.
    if !battle_ended_before_volatile_ticks {
        decrement_side_condition_durations_except(
            battle,
            si,
            &side_conditions_decremented_during_volatile,
        );
        apply_micle_berry_residual_items(battle, si);
    }

    if !battle_ended_before_volatile_ticks {
        clear_per_turn_volatiles(battle, si);
        cleanup_broken_trapped_trapper_links(battle, si);
        cleanup_broken_attract_links(battle, si);
    }

    si.end_of_turn_triggered = true;
}
