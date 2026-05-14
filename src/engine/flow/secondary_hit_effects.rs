use super::*;

pub(crate) fn append_fling_item_effects(
    battle: &Battle,
    si: &mut StateInstructions,
    source: PokemonHandle,
    target: PokemonHandle,
    move_data: &crate::dex::moves::MoveData,
) {
    if move_data.id.as_str() != "fling" {
        return;
    }
    let item_id = battle.get_pokemon(source).item.clone();
    if item_id.is_empty() || item_is_suppressed_now(battle, source) {
        return;
    };
    if !item_can_be_taken_flat(battle, source) {
        return;
    }
    let Some(item_data) = battle.dex.get_item(&item_id) else {
        return;
    };
    let Some(fling) = item_data.fling.as_ref() else {
        return;
    };
    let (target_hp, _, target_fainted) = simulate_hp_after(battle, si, target);
    if target_fainted
        || target_hp == 0
        || move_hits_target_substitute(battle, source, target, &move_data.id, move_data)
    {
        return;
    }

    if item_data.is_berry {
        append_stolen_berry_eat(battle, si, target, &item_id);
        append_cheek_pouch_after_berry_use(battle, si, target, &item_id);
        return;
    }

    if let Some(status_str) = &fling.status {
        if let Some(status) = parse_status(status_str) {
            let (current_status, current_status_state) = simulate_status_after(battle, si, target);
            let target_pkmn = battle.get_pokemon(target);
            let blocked_by_safeguard = battle.sides[target.side]
                .side_conditions
                .contains_key(&ID_SAFEGUARD);
            let blocked_by_ally = status_blocked_by_ally_abilities(battle, target, source, status);
            let source_has_corrosion = battle.get_pokemon(source).ability.as_str() == "corrosion";
            if current_status == crate::types::StatusCondition::None
                && !blocked_by_safeguard
                && !blocked_by_ally
                && !status_target_immune_full(
                    target_pkmn,
                    status,
                    PokemonType::Unknown,
                    battle.field.weather,
                    source_has_corrosion,
                    matches!(
                        battle.get_pokemon(source).ability.as_str(),
                        "moldbreaker" | "turboblaze" | "teravolt"
                    ),
                )
            {
                si.push(Instruction::SetStatus {
                    pokemon: target,
                    old_status: current_status,
                    new_status: status,
                    old_status_state: current_status_state,
                    new_status_state: crate::engine::effects::status::fresh_status_state(status_str),
                });
            }
        }
    }

    if let Some(vol_str) = &fling.volatile_status {
        let target_pkmn = battle.get_pokemon(target);
        let vol_id = Id::new(vol_str);
        let mold_break = matches!(
            battle.get_pokemon(source).ability.as_str(),
            "moldbreaker" | "turboblaze" | "teravolt"
        );
        let blocked_by_inner_focus =
            vol_str == "flinch" && target_pkmn.ability.as_str() == "innerfocus" && !mold_break;
        let blocked_by_confusion_immunity =
            vol_str == "confusion" && move_target_blocks_confusion(battle, target_pkmn);
        let blocked_by_dynamax_flinch =
            vol_str == "flinch" && target_pkmn.has_volatile(&ID_DYNAMAX);
        if !blocked_by_inner_focus
            && !blocked_by_confusion_immunity
            && !blocked_by_dynamax_flinch
            && !simulate_volatile_present_after(battle, si, target, &vol_id)
        {
            let mut state = crate::effect::EffectState::new(vol_id.clone());
            if vol_str == "confusion" {
                state.set("time", crate::effect::EffectValue::Int(0));
            }
            si.push(Instruction::AddVolatile {
                pokemon: target,
                id: vol_id,
                state,
            });
        }
    }
}

pub(crate) fn append_synchronize_after_status(
    battle: &Battle,
    si: &mut StateInstructions,
    source: PokemonHandle,
    target: PokemonHandle,
) {
    if source == target {
        return;
    }

    let target_ability = simulate_ability_after(battle, si, target);
    if target_ability.as_str() != "synchronize"
        || ability_suppressed_by_neutralizing_gas_after(battle, si, target, target_ability)
    {
        return;
    }

    let mut reflected_status = None;
    for inst in &si.instruction_list {
        if let Instruction::SetStatus {
            pokemon,
            old_status,
            new_status,
            ..
        } = inst
        {
            if *pokemon == target
                && *old_status == StatusCondition::None
                && !matches!(
                    new_status,
                    StatusCondition::None | StatusCondition::Slp | StatusCondition::Frz
                )
            {
                reflected_status = Some(*new_status);
            }
        }
    }
    let Some(status) = reflected_status else {
        return;
    };

    let (source_status, source_status_state) = simulate_status_after(battle, si, source);
    if source_status != StatusCondition::None {
        return;
    }
    let source_pokemon = battle.get_pokemon(source);
    let blocked_by_safeguard = battle.sides[source.side]
        .side_conditions
        .contains_key(&ID_SAFEGUARD);
    if blocked_by_safeguard
        || status_blocked_by_ally_abilities(battle, source, target, status)
        || status_target_immune_full(
            source_pokemon,
            status,
            PokemonType::Unknown,
            battle.field.weather,
            false,
            false,
        )
    {
        return;
    }

    si.push(Instruction::SetStatus {
        pokemon: source,
        old_status: source_status,
        new_status: status,
        old_status_state: source_status_state,
        new_status_state: fresh_status_state(status_tag(status)),
    });
}

pub(crate) fn target_secondary_effect_blocked(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_data: &crate::dex::moves::MoveData,
) -> bool {
    if source == target {
        return false;
    }

    let attacker = battle.get_pokemon(source);
    let defender = battle.get_pokemon(target);
    defender.item.as_str() == "covertcloak"
        || (defender.ability.as_str() == "shielddust"
            && !attacker_mold_breaks_defender(attacker, move_data))
}

/// Push instructions for one secondary effect firing. Mutates only the
/// passed-in branch; does not touch battle state.
pub(crate) fn apply_secondary_effect(
    battle: &Battle,
    target: PokemonHandle,
    source: PokemonHandle,
    sec: &crate::dex::moves::SecondaryEffect,
    move_data: &crate::dex::moves::MoveData,
    si: &mut StateInstructions,
) {
    let target_secondary_blocked =
        target_secondary_effect_blocked(battle, source, target, move_data);

    if let Some(status_str) = &sec.status {
        let status = parse_status(status_str);
        let target_pkmn = battle.get_pokemon(target);
        if let Some(s) = status {
            let (current_status, current_status_state) = simulate_status_after(battle, si, target);
            let blocked_by_safeguard = battle.sides[target.side]
                .side_conditions
                .contains_key(&ID_SAFEGUARD);
            // Substitute is checked post-damage so secondaries reach the
            // holder when the hit broke the sub — read the simulated
            // state, not the pre-hit snapshot.
            let sub_still_up = simulate_volatile_present_after(battle, si, target, &ID_SUBSTITUTE);
            let blocked_by_sub = sub_still_up
                && !move_bypasses_target_substitute(battle, source, &move_data.id, move_data)
                && source != target;
            let blocked_by_ally =
                status_blocked_by_ally_abilities_after(battle, si, target, source, s);
            let src_corrosion = battle.get_pokemon(source).ability.as_str() == "corrosion";
            let mold_break = matches!(
                battle.get_pokemon(source).ability.as_str(),
                "moldbreaker" | "turboblaze" | "teravolt"
            );
            let blocked_by_terrain = status_blocked_by_terrain(battle, target, s);
            if target_secondary_blocked
                || current_status != crate::types::StatusCondition::None
                || blocked_by_safeguard
                || blocked_by_terrain
                || blocked_by_sub
                || blocked_by_ally
                || status_target_immune_full(
                    target_pkmn,
                    s,
                    move_data.move_type,
                    battle.field.weather,
                    src_corrosion,
                    mold_break,
                )
            {
            } else {
                let state = crate::engine::effects::status::fresh_status_state(status_str);
                si.push(Instruction::SetStatus {
                    pokemon: target,
                    old_status: current_status,
                    new_status: s,
                    old_status_state: current_status_state,
                    new_status_state: state,
                });
            }
        }
    }

    // Custom onHit status (Dire Claw, Tri Attack). Under force-max,
    // sampling collapses to the first option.
    if sec.status.is_none() {
        let forced_status: Option<&str> = match move_data.id.as_str() {
            "direclaw" => Some("psn"),
            "triattack" => Some("brn"),
            _ => None,
        };
        if let Some(status_str) = forced_status {
            let status = parse_status(status_str);
            let target_pkmn = battle.get_pokemon(target);
            if let Some(s) = status {
                let (current_status, current_status_state) =
                    simulate_status_after(battle, si, target);
                let blocked_by_safeguard = battle.sides[target.side]
                    .side_conditions
                    .contains_key(&ID_SAFEGUARD);
                let blocked_by_sub = target_pkmn.has_volatile(&ID_SUBSTITUTE)
                    && !move_bypasses_target_substitute(battle, source, &move_data.id, move_data)
                    && source != target;
                let blocked_by_ally =
                    status_blocked_by_ally_abilities_after(battle, si, target, source, s);
                let src_corrosion = battle.get_pokemon(source).ability.as_str() == "corrosion";
                let blocked_by_terrain = status_blocked_by_terrain(battle, target, s);
                if !target_secondary_blocked
                    && current_status == crate::types::StatusCondition::None
                    && !blocked_by_safeguard
                    && !blocked_by_terrain
                    && !blocked_by_sub
                    && !blocked_by_ally
                    && !status_target_immune_full(
                        target_pkmn,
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
                        pokemon: target,
                        old_status: current_status,
                        new_status: s,
                        old_status_state: current_status_state,
                        new_status_state: state,
                    });
                }
            }
        }
    }

    // Substitute blocks opponent-targeting secondaries unless the move
    // bypasses sub. Walk pending instructions so a sub broken by an
    // earlier Parental Bond hit no longer blocks later-hit secondaries.
    let sub_still_up = simulate_volatile_present_after(battle, si, target, &ID_SUBSTITUTE);
    let sec_blocked_by_sub = sub_still_up
        && !move_bypasses_target_substitute(battle, source, &move_data.id, move_data)
        && source != target;

    if !sec_blocked_by_sub && !target_secondary_blocked {
        if let Some(vol_str) = &sec.volatile_status {
            let vol_id = Id::new(vol_str);
            let target_pkmn = battle.get_pokemon(target);
            let mold_break = matches!(
                battle.get_pokemon(source).ability.as_str(),
                "moldbreaker" | "turboblaze" | "teravolt"
            );
            let blocked_by_inner_focus =
                vol_str == "flinch" && target_pkmn.ability.as_str() == "innerfocus" && !mold_break;
            let blocked_by_dynamax =
                vol_str == "flinch" && target_pkmn.has_volatile(&ID_DYNAMAX);
            if blocked_by_inner_focus || blocked_by_dynamax {
                return;
            }
            let blocked_by_confusion_immunity =
                vol_str == "confusion" && move_target_blocks_confusion(battle, target_pkmn);
            let attract_gender_blocked = vol_str == "attract"
                && attract_blocked_by_gender(battle.get_pokemon(source), target_pkmn);
            let blocked_by_ally = volatile_blocked_by_ally_abilities(battle, target, &vol_id);
            // Safeguard blocks externally-applied confusion and Yawn
            // only when target != source.
            let blocked_by_safeguard = matches!(vol_str.as_str(), "confusion" | "yawn")
                && source != target
                && battle.sides[target.side]
                    .side_conditions
                    .contains_key(&ID_SAFEGUARD);
            if blocked_by_confusion_immunity
                || attract_gender_blocked
                || blocked_by_ally
                || blocked_by_safeguard
            {
                // Other pieces on this move still resolve.
            } else if vol_str == "lockedmove" {
                if let Some(existing) = target_pkmn.get_volatile(&vol_id).cloned() {
                    if existing.duration.unwrap_or(0) <= 1 {
                        si.push(Instruction::RemoveVolatile {
                            pokemon: target,
                            id: vol_id.clone(),
                            state: existing,
                        });
                        if target_pkmn.status != crate::types::StatusCondition::Slp {
                            push_confusion_volatile_if_allowed(battle, target, target_pkmn, si);
                        }
                    }
                } else {
                    let mut state = crate::effect::EffectState::new(vol_id.clone());
                    state.set(
                        "move",
                        crate::effect::EffectValue::Str(move_data.id.as_str().to_string()),
                    );
                    state.duration = Some(2);
                    si.push(Instruction::AddVolatile {
                        pokemon: target,
                        id: vol_id,
                        state,
                    });
                }
            } else if !target_pkmn.has_volatile(&vol_id) {
                let mut state = crate::effect::EffectState::new(vol_id.clone());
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
                state.duration = match vol_str.as_str() {
                    "yawn" => Some(2),
                    "taunt" => Some(3 + singles_late_turn_volatile_bonus(target_pkmn)),
                    "encore" => Some(3 + singles_late_turn_volatile_bonus(target_pkmn)),
                    "disable" => Some(4 + singles_late_turn_volatile_bonus(target_pkmn)),
                    "lockedmove" => Some(2),
                    "endure" => Some(1),
                    "healblock" => Some(if move_data.id.as_str() == "psychicnoise" {
                        2
                    } else {
                        5
                    }),
                    "embargo" => Some(5),
                    "telekinesis" => Some(3),
                    "throatchop" => Some(2),
                    "perishsong" => Some(4),
                    "syrupbomb" => Some(4),
                    _ => None,
                };
                si.push(Instruction::AddVolatile {
                    pokemon: target,
                    id: vol_id,
                    state,
                });
                if vol_str == "attract" {
                    append_destiny_knot_reciprocal_attract(battle, si, target, source);
                }
            }
        }
    }

    if !sec_blocked_by_sub && !target_secondary_blocked {
        if let Some(boosts) = sec.boosts {
            if sec.apply_to_foes && target == source {
                // Foe-debuff Max Moves iterate every foe, not just the
                // primary target, so the ally foe is also debuffed in doubles.
                for foe in battle.active_foes(source) {
                    emit_boost_instruction(battle, foe, source, &boosts, si);
                }
            } else {
                emit_boost_instruction(battle, target, source, &boosts, si);
                if sec.apply_to_allies_and_self && target == source {
                    propagate_self_boost_to_ally(battle, source, &boosts, si);
                }
            }
        }
    }

    if !sec_blocked_by_sub && !target_secondary_blocked {
        if let Some(sc_str) = &sec.side_condition {
            let side_idx = target.side;
            let id = Id::new(sc_str);
            if let Some(old_state) = battle.sides[side_idx].side_conditions.get(&id).cloned() {
                if matches!(sc_str.as_str(), "spikes" | "toxicspikes") {
                    let cap = if sc_str == "spikes" { 3 } else { 2 };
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
                    }
                }
            } else {
                let mut state = crate::effect::EffectState::new(id.clone());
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
            }
        }
    }

    // Self-induced: source = self, so Competitive/Defiant don't fire.
    if let Some(self_effect) = &sec.self_effect {
        if let Some(vol_str) = &self_effect.volatile_status {
            let vol_id = Id::new(vol_str);
            let source_pokemon = battle.get_pokemon(source);
            let roost_blocked_by_full_hp =
                vol_str == "roost" && source_pokemon.hp >= source_pokemon.maxhp;
            if !source_pokemon.has_volatile(&vol_id) && !roost_blocked_by_full_hp {
                let mut state = crate::effect::EffectState::new(vol_id.clone());
                if vol_str == "roost" {
                    state.duration = Some(1);
                }
                si.push(Instruction::AddVolatile {
                    pokemon: source,
                    id: vol_id,
                    state,
                });
            }
        }
        if let Some(boosts) = &self_effect.boosts {
            emit_boost_instruction(battle, source, source, boosts, si);
            if sec.apply_to_allies_and_self {
                propagate_self_boost_to_ally(battle, source, boosts, si);
            }
        }
    }
}

/// Propagate Max-Move user-side boosts to the doubles ally. Caller has
/// already emitted the boost on `source`.
fn propagate_self_boost_to_ally(
    battle: &Battle,
    source: PokemonHandle,
    boosts: &crate::stats::BoostsTable,
    si: &mut StateInstructions,
) {
    if battle.game_type != crate::types::GameType::Doubles {
        return;
    }
    let side = &battle.sides[source.side];
    let active_slot = side
        .active
        .iter()
        .position(|maybe_idx| *maybe_idx == Some(source.index));
    let Some(slot) = active_slot else { return };
    let ally_slot = slot ^ 1;
    let Some(Some(ally_idx)) = side.active.get(ally_slot).copied() else {
        return;
    };
    let ally = PokemonHandle::new(source.side, ally_idx);
    if battle.get_pokemon(ally).fainted {
        return;
    }
    emit_boost_instruction(battle, ally, source, boosts, si);
}

/// Self-only secondaries (Ancient Power boost, etc.) still apply when
/// the target fainted from the hit; target-side secondaries don't.
pub(crate) fn apply_secondary_self_effect(
    battle: &Battle,
    source: PokemonHandle,
    sec: &crate::dex::moves::SecondaryEffect,
    si: &mut StateInstructions,
) {
    if let Some(self_effect) = &sec.self_effect {
        if let Some(vol_str) = &self_effect.volatile_status {
            let vol_id = Id::new(vol_str);
            let source_pokemon = battle.get_pokemon(source);
            let roost_blocked_by_full_hp =
                vol_str == "roost" && source_pokemon.hp >= source_pokemon.maxhp;
            if !source_pokemon.has_volatile(&vol_id) && !roost_blocked_by_full_hp {
                let mut state = crate::effect::EffectState::new(vol_id.clone());
                if vol_str == "roost" {
                    state.duration = Some(1);
                }
                si.push(Instruction::AddVolatile {
                    pokemon: source,
                    id: vol_id,
                    state,
                });
            }
        }
        if let Some(boosts) = &self_effect.boosts {
            emit_boost_instruction(battle, source, source, boosts, si);
        }
    }
}

pub(crate) fn apply_secondary_self_effect_branches(
    battle: &Battle,
    source: PokemonHandle,
    move_data: &crate::dex::moves::MoveData,
    mut working: Vec<StateInstructions>,
    force_max: bool,
) -> Vec<StateInstructions> {
    let mut self_secondaries: Vec<&crate::dex::moves::SecondaryEffect> = Vec::with_capacity(4);
    if let Some(secondaries) = &move_data.secondaries {
        for secondary in secondaries {
            if secondary.self_effect.is_some() {
                self_secondaries.push(secondary);
            }
        }
    }
    if self_secondaries.is_empty() {
        if let Some(secondary) = &move_data.secondary {
            if secondary.self_effect.is_some() {
                self_secondaries.push(secondary);
            }
        }
    }

    for secondary in self_secondaries {
        let raw_chance = secondary.chance.unwrap_or(100).min(100) as f32 / 100.0;
        let chance = if force_max { 1.0 } else { raw_chance };
        let mut next: Vec<StateInstructions> = Vec::with_capacity(working.len() * 2);
        for base in working {
            if chance < 1.0 {
                let mut skip = base.clone();
                skip.percentage *= 1.0 - chance;
                next.push(skip);
            }
            let mut trigger = base;
            trigger.percentage *= chance;
            apply_secondary_self_effect(battle, source, secondary, &mut trigger);
            next.push(trigger);
        }
        working = next;
    }

    working
}

pub(crate) fn apply_contact_status_ability_branches(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_data: &crate::dex::moves::MoveData,
    working: Vec<StateInstructions>,
    force_max: bool,
    pre_move_status_update: Option<&Instruction>,
) -> Vec<StateInstructions> {
    let def_ability = battle.get_pokemon(target).ability.as_str();
    let proc: Option<(crate::types::StatusCondition, &str, u32)> = match def_ability {
        "static" => Some((crate::types::StatusCondition::Par, "par", 30)),
        "flamebody" => Some((crate::types::StatusCondition::Brn, "brn", 30)),
        "poisonpoint" => Some((crate::types::StatusCondition::Psn, "psn", 30)),
        _ => None,
    };
    let Some((new_status, status_tag, chance_pct)) = proc else {
        return working;
    };

    let attacker = battle.get_pokemon(source);
    let attacker_immune = crate::engine::effects::status::status_target_immune_ignoring_existing_status(
        attacker,
        new_status,
        move_data.move_type,
    ) || battle.sides[source.side]
        .side_conditions
        .contains_key(&ID_SAFEGUARD)
        || status_blocked_by_ally_abilities(battle, source, target, new_status)
        || crate::engine::effects::status::status_blocked_by_terrain(battle, source, new_status);
    let raw_chance = chance_pct as f32 / 100.0;
    let chance = if force_max { 1.0 } else { raw_chance };
    let mut next: Vec<StateInstructions> = Vec::with_capacity(working.len() * 2);

    for base in working {
        let (mut attacker_status, mut attacker_status_state) =
            simulate_status_after_with_optional_prefix(
                battle,
                &base,
                source,
                pre_move_status_update,
            );
        if attacker_status == crate::types::StatusCondition::Frz && move_data.flags.defrost {
            attacker_status = crate::types::StatusCondition::None;
            attacker_status_state = crate::effect::EffectState::default();
        }
        if attacker_immune || attacker_status != crate::types::StatusCondition::None {
            next.push(base);
            continue;
        }
        if chance < 1.0 {
            let mut skip = base.clone();
            skip.percentage *= 1.0 - chance;
            next.push(skip);
        }

        let mut fire = base;
        fire.percentage *= chance;
        let state = crate::engine::effects::status::fresh_status_state(status_tag);
        fire.push(Instruction::SetStatus {
            pokemon: source,
            old_status: attacker_status,
            new_status,
            old_status_state: attacker_status_state,
            new_status_state: state,
        });
        next.push(fire);
    }

    next
}

pub(crate) fn apply_effect_spore_branches(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_data: &crate::dex::moves::MoveData,
    working: Vec<StateInstructions>,
    force_max: bool,
) -> Vec<StateInstructions> {
    if battle.get_pokemon(target).ability.as_str() != "effectspore" {
        return working;
    }

    // Effect Spore: slp 11%, par 10%, psn 9%, nothing 70%. Under
    // force_max the picker collapses to slp at 100%.
    let attacker = battle.get_pokemon(source);
    // Powder ability — blocked by Grass type, Overcoat, Safety Goggles.
    let powder_immune = attacker.types.contains(&PokemonType::Grass)
        || attacker.ability.as_str() == "overcoat"
        || attacker.item.as_str() == "safetygoggles";
    if powder_immune {
        return working;
    }

    if force_max {
        let chosen_status = crate::types::StatusCondition::Slp;
        let chosen_tag = "slp";
        let attacker_immune = status_target_immune(attacker, chosen_status, move_data.move_type)
            || status_blocked_by_ally_abilities(battle, source, target, chosen_status)
            || status_blocked_by_terrain(battle, source, chosen_status);
        let mut next: Vec<StateInstructions> = Vec::with_capacity(working.len());
        for base in working {
            let (attacker_status, attacker_status_state) =
                simulate_status_after(battle, &base, source);
            if attacker_immune || attacker_status != crate::types::StatusCondition::None {
                next.push(base);
                continue;
            }
            let mut fire = base;
            fire.push(Instruction::SetStatus {
                pokemon: source,
                old_status: attacker_status,
                new_status: chosen_status,
                old_status_state: attacker_status_state,
                new_status_state: crate::engine::effects::status::fresh_status_state(
                    chosen_tag,
                ),
            });
            next.push(fire);
        }
        return next;
    }

    let outcomes: [(crate::types::StatusCondition, &str, f32); 3] = [
        (crate::types::StatusCondition::Slp, "slp", 0.11),
        (crate::types::StatusCondition::Par, "par", 0.10),
        (crate::types::StatusCondition::Psn, "psn", 0.09),
    ];
    let immune_per_outcome: [bool; 3] = std::array::from_fn(|i| {
        let s = outcomes[i].0;
        status_target_immune(attacker, s, move_data.move_type)
            || status_blocked_by_ally_abilities(battle, source, target, s)
            || status_blocked_by_terrain(battle, source, s)
    });

    let mut next: Vec<StateInstructions> = Vec::with_capacity(working.len() * 4);
    for base in working {
        let (attacker_status, attacker_status_state) = simulate_status_after(battle, &base, source);
        if attacker_status != crate::types::StatusCondition::None {
            next.push(base);
            continue;
        }
        // Immune outcomes collapse into the "nothing" branch.
        let mut fire_mass = 0.0_f32;
        for (i, (_, _, pct)) in outcomes.iter().enumerate() {
            if !immune_per_outcome[i] {
                fire_mass += pct;
            }
        }
        let nothing_mass = 1.0 - fire_mass;
        if nothing_mass > 0.0 {
            let mut skip = base.clone();
            skip.percentage *= nothing_mass;
            next.push(skip);
        }
        for (i, (status, tag, pct)) in outcomes.iter().enumerate() {
            if immune_per_outcome[i] {
                continue;
            }
            let mut fire = base.clone();
            fire.percentage *= *pct;
            fire.push(Instruction::SetStatus {
                pokemon: source,
                old_status: attacker_status,
                new_status: *status,
                old_status_state: attacker_status_state.clone(),
                new_status_state: crate::engine::effects::status::fresh_status_state(tag),
            });
            next.push(fire);
        }
    }

    next
}

pub(crate) fn apply_cute_charm_branches(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    working: Vec<StateInstructions>,
    force_max: bool,
) -> Vec<StateInstructions> {
    let defender = battle.get_pokemon(target);
    if defender.ability.as_str() != "cutecharm" {
        return working;
    }

    let attacker = battle.get_pokemon(source);
    use crate::types::Gender;
    let compatible = matches!(
        (defender.gender, attacker.gender),
        (Gender::Male, Gender::Female) | (Gender::Female, Gender::Male)
    );
    if !compatible {
        return working;
    }

    let raw_chance = 30.0 / 100.0;
    let chance = if force_max { 1.0 } else { raw_chance };
    let mut next = Vec::with_capacity(working.len() * 2);

    for base in working {
        if simulate_volatile_present_after(battle, &base, source, &ID_ATTRACT) {
            next.push(base);
            continue;
        }
        if chance < 1.0 {
            let mut skip = base.clone();
            skip.percentage *= 1.0 - chance;
            next.push(skip);
        }

        let mut fire = base;
        fire.percentage *= chance;
        append_linked_attract_volatile(&mut fire, target, source);
        append_destiny_knot_reciprocal_attract(battle, &mut fire, source, target);
        next.push(fire);
    }

    next
}

pub(crate) fn append_linked_attract_volatile(
    si: &mut StateInstructions,
    source: PokemonHandle,
    target: PokemonHandle,
) {
    let mut state = crate::effect::EffectState::new(ID_ATTRACT.clone());
    state.set(
        "source_side",
        crate::effect::EffectValue::Int(source.side as i64),
    );
    state.set(
        "source_index",
        crate::effect::EffectValue::Int(source.index as i64),
    );
    si.push(Instruction::AddVolatile {
        pokemon: target,
        id: ID_ATTRACT.clone(),
        state,
    });
}

pub(crate) fn append_destiny_knot_reciprocal_attract(
    battle: &Battle,
    si: &mut StateInstructions,
    infatuated: PokemonHandle,
    source: PokemonHandle,
) {
    if infatuated == source || item_is_suppressed_after(battle, si, infatuated) {
        return;
    }
    let item = simulate_item_after(battle, si, infatuated).0.clone();
    if item.as_str() != "destinyknot" {
        return;
    }
    let source_pokemon = battle.get_pokemon(source);
    if simulate_volatile_present_after(battle, si, source, &ID_ATTRACT)
        || attract_blocked_by_gender(battle.get_pokemon(infatuated), source_pokemon)
    {
        return;
    }
    append_linked_attract_volatile(si, infatuated, source);
}

pub(crate) fn simulate_status_after_with_optional_prefix(
    battle: &Battle,
    branch: &StateInstructions,
    target: PokemonHandle,
    prefix: Option<&Instruction>,
) -> (crate::types::StatusCondition, crate::effect::EffectState) {
    let p = battle.get_pokemon(target);
    let mut status = p.status;
    let mut state = p.status_state.clone();
    for inst in prefix.into_iter().chain(branch.instruction_list.iter()) {
        if let Instruction::SetStatus {
            pokemon,
            new_status,
            new_status_state,
            ..
        } = inst
        {
            if *pokemon == target {
                status = *new_status;
                state = new_status_state.clone();
            }
        }
    }
    (status, state)
}

pub(crate) fn append_contact_ability_replacement(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    contact: bool,
    source_pending_libero_marker: bool,
    si: &mut StateInstructions,
) {
    if !contact {
        return;
    }

    let target_ab = simulate_ability_after(battle, si, target).clone();
    let source_ab = simulate_ability_after(battle, si, source).clone();
    match target_ab.as_str() {
        "mummy" | "lingeringaroma" => {
            if source_ab != target_ab {
                si.push(Instruction::SetAbility {
                    pokemon: source,
                    old: source_ab,
                    new: target_ab,
                });
            }
        }
        "wanderingspirit" => {
            // The ability swap fires before the faint marker, so it
            // still applies when the hit KO'd the holder. Only the
            // attacker's liveness matters here.
            if battle.get_pokemon(source).fainted {
                return;
            }
            let source_flags = battle
                .dex
                .get_ability(&source_ab)
                .map(|a| a.flags.clone())
                .unwrap_or_default();
            let target_flags = battle
                .dex
                .get_ability(&target_ab)
                .map(|a| a.flags.clone())
                .unwrap_or_default();
            if source_flags.failskillswap
                || target_flags.failskillswap
                || source_flags.cantsuppress
                || target_flags.cantsuppress
            {
                return;
            }

            si.push(Instruction::SetAbility {
                pokemon: source,
                old: source_ab.clone(),
                new: target_ab.clone(),
            });
            append_libero_marker_clear_on_ability_loss(
                battle,
                si,
                source,
                &source_ab,
                &target_ab,
                source_pending_libero_marker,
            );
            si.push(Instruction::SetAbility {
                pokemon: target,
                old: target_ab.clone(),
                new: source_ab.clone(),
            });
            append_libero_marker_clear_on_ability_loss(
                battle, si, target, &target_ab, &source_ab, false,
            );

            let mut source_after = battle.get_pokemon(source).clone();
            source_after.ability = target_ab;
            apply_switch_in_ability(battle, source.side, source, &source_after, si);

            let mut target_after = battle.get_pokemon(target).clone();
            target_after.ability = source_ab;
            apply_switch_in_ability(battle, target.side, target, &target_after, si);
        }
        _ => {}
    }
}

pub(crate) fn adjust_per_hit_damage_for_simulated_burn(
    battle: &Battle,
    source: PokemonHandle,
    move_id: &Id,
    move_data: &crate::dex::moves::MoveData,
    si: &StateInstructions,
    per_hit: u32,
) -> u32 {
    if move_data.category != Category::Physical {
        return per_hit;
    }
    let attacker = battle.get_pokemon(source);
    if move_id.as_str() == "facade" || attacker.ability.as_str() == "guts" {
        return per_hit;
    }

    let base_burned = attacker.status == crate::types::StatusCondition::Brn;
    let simulated_burned =
        simulate_status_kind_after(battle, si, source) == crate::types::StatusCondition::Brn;

    if simulated_burned && !base_burned {
        apply_mod(per_hit, single_mod(1, 2))
    } else {
        per_hit
    }
}

pub(crate) fn append_spicy_spray_burn(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_data: &crate::dex::moves::MoveData,
    si: &mut StateInstructions,
) {
    if battle.get_pokemon(target).ability.as_str() != "spicyspray" {
        return;
    }

    let (attacker_status, attacker_status_state) = simulate_status_after(battle, si, source);
    if attacker_status != crate::types::StatusCondition::None {
        return;
    }

    let attacker = battle.get_pokemon(source);
    let new_status = crate::types::StatusCondition::Brn;
    if status_target_immune(attacker, new_status, move_data.move_type)
        || status_blocked_by_ally_abilities(battle, source, target, new_status)
    {
        return;
    }

    si.push(Instruction::SetStatus {
        pokemon: source,
        old_status: attacker_status,
        new_status,
        old_status_state: attacker_status_state,
        new_status_state: fresh_status_state("brn"),
    });
}

pub(crate) fn remove_deferred_spicy_spray_burn_from_spread_branch(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    branch: &StateInstructions,
) -> (Vec<Instruction>, bool) {
    if battle.get_pokemon(target).ability.as_str() != "spicyspray" {
        return (branch.instruction_list.clone(), false);
    }

    let mut deferred = false;
    let instructions = branch
        .instruction_list
        .iter()
        .filter_map(|inst| {
            if !deferred {
                if let Instruction::SetStatus {
                    pokemon,
                    old_status,
                    new_status,
                    ..
                } = inst
                {
                    if *pokemon == source
                        && *old_status == crate::types::StatusCondition::None
                        && *new_status == crate::types::StatusCondition::Brn
                    {
                        deferred = true;
                        return None;
                    }
                }
            }
            Some(inst.clone())
        })
        .collect();

    (instructions, deferred)
}

pub(crate) fn append_deferred_spicy_spray_burn_after_spread(
    battle: &Battle,
    source: PokemonHandle,
    si: &mut StateInstructions,
) {
    let (attacker_hp, _, attacker_fainted) = simulate_hp_after(battle, si, source);
    if attacker_hp == 0 || attacker_fainted {
        return;
    }

    let (attacker_status, attacker_status_state) = simulate_status_after(battle, si, source);
    if attacker_status != crate::types::StatusCondition::None {
        return;
    }

    si.push(Instruction::SetStatus {
        pokemon: source,
        old_status: attacker_status,
        new_status: crate::types::StatusCondition::Brn,
        old_status_state: attacker_status_state,
        new_status_state: fresh_status_state("brn"),
    });
}
