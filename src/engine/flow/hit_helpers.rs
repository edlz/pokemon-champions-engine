use super::*;

pub(crate) fn append_future_move_slot_condition(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_id: &Id,
    si: &mut StateInstructions,
) {
    let slot = battle.sides[target.side]
        .current_slot(target.index)
        .unwrap_or(0);
    append_future_move_slot_condition_for_slot(battle, source, target.side, slot, move_id, si);
}

pub(crate) fn append_future_move_slot_condition_for_slot(
    battle: &Battle,
    source: PokemonHandle,
    target_side: usize,
    slot: usize,
    move_id: &Id,
    si: &mut StateInstructions,
) {
    let old = battle.sides[target_side]
        .get_slot_condition(slot, &ID_FUTUREMOVE)
        .cloned();
    if old.is_some() {
        return;
    }

    let mut state = crate::effect::EffectState::new(ID_FUTUREMOVE.clone());
    state.duration = Some(3);
    state.set("move", crate::effect::EffectValue::Id(move_id.clone()));
    state.set(
        "source_side",
        crate::effect::EffectValue::Int(source.side as i64),
    );
    state.set(
        "source_index",
        crate::effect::EffectValue::Int(source.index as i64),
    );
    state.set("target_slot", crate::effect::EffectValue::Int(slot as i64));
    si.push(Instruction::SetSlotCondition {
        side: target_side,
        slot,
        id: ID_FUTUREMOVE.clone(),
        old: None,
        new: Some(state),
    });
}

pub(crate) fn add_or_refresh_ally_switch_volatile(
    battle: &Battle,
    pokemon: PokemonHandle,
    si: &mut StateInstructions,
) {
    let id = Id::new("allyswitch");
    let mut state = battle
        .get_pokemon(pokemon)
        .volatiles
        .get(&id)
        .cloned()
        .unwrap_or_else(|| crate::effect::EffectState::new(id.clone()));
    state.duration = Some(2);
    let counter = state.get_int("counter").unwrap_or(1).max(1);
    let next_counter = (counter * 3).min(729);
    state.set("counter", crate::effect::EffectValue::Int(next_counter));

    if let Some(old) = battle.get_pokemon(pokemon).volatiles.get(&id).cloned() {
        si.push(Instruction::RemoveVolatile {
            pokemon,
            id: id.clone(),
            state: old,
        });
    }
    si.push(Instruction::AddVolatile { pokemon, id, state });
}

pub(crate) fn append_move_self_after_effects(
    battle: &Battle,
    source: PokemonHandle,
    move_data: &crate::dex::moves::MoveData,
    si: &mut StateInstructions,
) {
    if matches!(move_data.id.as_str(), "spitup" | "swallow") {
        append_stockpile_consumption_after_move(battle, source, si);
    }

    if let Some(self_sec) = &move_data.self_effect {
        apply_secondary_effect(battle, source, source, self_sec, move_data, si);
    }

    if let Some(sb) = &move_data.self_boost {
        if !battle_ended_after(battle, si) {
            if let Some(boosts) = &sb.boosts {
                emit_boost_instruction(battle, source, source, boosts, si);
            }
        }
    }
}

pub(crate) fn append_stockpile_consumption_after_move(
    battle: &Battle,
    source: PokemonHandle,
    si: &mut StateInstructions,
) {
    let Some(stockpile_state) = simulate_volatile_after(battle, si, source, &ID_STOCKPILE) else {
        return;
    };

    let def = stockpile_state.get_int("def").unwrap_or(0) as i8;
    let spd = stockpile_state.get_int("spd").unwrap_or(0) as i8;
    if def != 0 || spd != 0 {
        emit_boost_instruction(
            battle,
            source,
            source,
            &crate::stats::BoostsTable {
                def,
                spd,
                ..Default::default()
            },
            si,
        );
    }

    si.push(Instruction::RemoveVolatile {
        pokemon: source,
        id: ID_STOCKPILE.clone(),
        state: stockpile_state,
    });
}

pub(crate) fn append_accumulated_contact_damage(
    battle: &Battle,
    si: &mut StateInstructions,
    source: PokemonHandle,
    amount: u32,
) {
    let (source_hp, _, source_fainted) = simulate_hp_after(battle, si, source);
    if source_hp == 0 || source_fainted {
        return;
    }
    let actual_contact = amount.min(source_hp);
    if actual_contact == 0 {
        return;
    }

    si.push(Instruction::Damage {
        pokemon: source,
        amount: actual_contact,
    });
    if actual_contact >= source_hp {
        let source_pokemon = battle.get_pokemon(source);
        si.push(Instruction::faint(
            source,
            battle.sides[source.side].current_slot(source.index),
            source_pokemon.boosts,
        ));
    }
}

pub(crate) fn append_shell_bell_after_spread_damage(
    battle: &Battle,
    source: PokemonHandle,
    targets: &[PokemonHandle],
    si: &mut StateInstructions,
) {
    let source_item = simulate_item_after(battle, si, source).0.clone();
    if source_item.as_str() != "shellbell" {
        return;
    }

    let total_damage: u32 = si
        .instruction_list
        .iter()
        .filter_map(|inst| match inst {
            Instruction::Damage { pokemon, amount }
                if *pokemon != source && targets.contains(pokemon) =>
            {
                Some(*amount)
            }
            _ => None,
        })
        .sum();
    if total_damage == 0 {
        return;
    }

    push_capped_heal_if_alive(battle, si, source, (total_damage / 8).max(1));
}

pub(crate) fn append_partial_trap_cleanup_after_substitute_start(
    battle: &Battle,
    source: PokemonHandle,
    si: &mut StateInstructions,
) {
    if let Some(state) = battle
        .get_pokemon(source)
        .volatiles
        .get(&ID_PARTIALLYTRAPPED)
        .cloned()
    {
        si.push(Instruction::RemoveVolatile {
            pokemon: source,
            id: ID_PARTIALLYTRAPPED.clone(),
            state,
        });
    }
}

pub(crate) fn generate_mustrecharge_outcome(
    battle: &Battle,
    source: PokemonHandle,
) -> Option<StateInstructions> {
    let pkmn = battle.get_pokemon(source);
    let state = pkmn.get_volatile(&ID_MUSTRECHARGE)?.clone();
    let mut out = branch_with_percentage(1.0);
    out.push(Instruction::RemoveVolatile {
        pokemon: source,
        id: ID_MUSTRECHARGE.clone(),
        state,
    });
    let truant_id = Id::new("truant");
    if let Some(truant_state) = pkmn.get_volatile(&truant_id) {
        out.push(Instruction::RemoveVolatile {
            pokemon: source,
            id: truant_id,
            state: truant_state.clone(),
        });
    }
    Some(out)
}

pub(crate) fn target_semi_invulnerable_volatile(target: &Pokemon) -> Option<&'static str> {
    if target.has_volatile(&ID_FLY) {
        return Some("fly");
    }
    if target.has_volatile(&ID_DIG) {
        return Some("dig");
    }
    if target.has_volatile(&ID_DIVE) {
        return Some("dive");
    }
    if target.has_volatile(&ID_BOUNCE) {
        return Some("bounce");
    }
    if target.has_volatile(&ID_PHANTOMFORCE) {
        return Some("phantomforce");
    }
    if target.has_volatile(&ID_SHADOWFORCE) {
        return Some("shadowforce");
    }
    None
}

pub(crate) fn move_hits_semi_invulnerable_target(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_id: &Id,
) -> bool {
    let target_pokemon = battle.get_pokemon(target);
    let Some(volatile) = target_semi_invulnerable_volatile(target_pokemon) else {
        return true;
    };

    let no_guard = battle.get_pokemon(source).ability.as_str() == "noguard"
        || target_pokemon.ability.as_str() == "noguard";
    if no_guard {
        return true;
    }

    match volatile {
        "fly" | "bounce" => matches!(
            move_id.as_str(),
            "thunder"
                | "hurricane"
                | "gust"
                | "twister"
                | "skyuppercut"
                | "smackdown"
                | "thousandarrows"
        ),
        "dig" => matches!(move_id.as_str(), "earthquake" | "magnitude" | "fissure"),
        "dive" => matches!(move_id.as_str(), "surf" | "whirlpool"),
        "phantomforce" | "shadowforce" => false,
        _ => false,
    }
}
