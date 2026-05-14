use super::*;

pub(crate) fn push_toxic_debris_layer(
    battle: &Battle,
    branch: &mut StateInstructions,
    holder: PokemonHandle,
) {
    let affected_side = 1 - holder.side;
    let old_tsp = simulate_side_condition_after(battle, branch, affected_side, &ID_TOXICSPIKES);
    let old_layers = old_tsp
        .as_ref()
        .and_then(|s| s.get_int("layers"))
        .unwrap_or(0);
    if old_layers >= 2 {
        return;
    }

    let mut new_state = old_tsp.clone().unwrap_or_default();
    new_state.id = ID_TOXICSPIKES.clone();
    new_state.set("layers", crate::effect::EffectValue::Int(old_layers + 1));
    branch.push(Instruction::SetSideCondition {
        side: affected_side,
        id: ID_TOXICSPIKES.clone(),
        old: old_tsp,
        new: Some(new_state),
    });
}

pub(crate) fn terrain_seed_boost(item: &Id, terrain: Terrain) -> Option<crate::stats::BoostsTable> {
    let mut boosts = crate::stats::BoostsTable::default();
    match (item.as_str(), terrain) {
        ("electricseed", Terrain::ElectricTerrain) | ("grassyseed", Terrain::GrassyTerrain) => {
            boosts.def = 1;
        }
        ("mistyseed", Terrain::MistyTerrain) | ("psychicseed", Terrain::PsychicTerrain) => {
            boosts.spd = 1;
        }
        _ => return None,
    }
    Some(boosts)
}

fn room_service_can_trigger(
    battle: &Battle,
    si: &StateInstructions,
    handle: PokemonHandle,
) -> bool {
    if !simulate_pseudo_weather_present_after(battle, si, &ID_TRICKROOM) {
        return false;
    }

    let boosts = simulate_boosts_after(battle, si, handle);
    let ability = simulate_ability_after(battle, si, handle);
    if ability.as_str() == "contrary" {
        boosts.spe < 6
    } else {
        boosts.spe > -6
    }
}

pub(crate) fn apply_start_update_items(battle: &Battle, si: &mut StateInstructions) {
    let holders = active_holders_after(battle, si);

    for handle in holders {
        let (hp, _, fainted) = simulate_hp_after(battle, si, handle);
        if hp == 0 || fainted || item_is_suppressed_after(battle, si, handle) {
            continue;
        }

        let (item_ref, last_item_ref) = simulate_item_after(battle, si, handle);
        let item = item_ref.clone();
        let last_item = last_item_ref.clone();
        if let Some(boosts) = terrain_seed_boost(&item, simulate_terrain_kind_after(battle, si)) {
            let source = handle;
            emit_boost_instruction(battle, handle, source, &boosts, si);
            let current_item = simulate_item_after(battle, si, handle).0.clone();
            si.push(Instruction::consume_item(handle, current_item.clone(), last_item.clone()));
            append_symbiosis_after_item_use(battle, si, handle, &current_item);
            continue;
        }

        if item.as_str() == "roomservice" && room_service_can_trigger(battle, si, handle) {
            let speed_drop = crate::stats::BoostsTable {
                spe: -1,
                ..Default::default()
            };
            emit_boost_instruction(battle, handle, handle, &speed_drop, si);
            let current_item = simulate_item_after(battle, si, handle).0.clone();
            si.push(Instruction::consume_item(handle, current_item.clone(), last_item.clone()));
            append_symbiosis_after_item_use(battle, si, handle, &current_item);
            continue;
        }

        if item.as_str() == "mysteryberry" {
            if opponent_has_unnerve_after(battle, si, handle.side) {
                continue;
            }
            let Some(last_move) =
                crate::engine::state::state_after::simulate_last_move_after(battle, si, handle)
            else {
                continue;
            };
            let (mut move_slots, base_moves) =
                crate::engine::state::state_after::simulate_move_slots_after(battle, si, handle);
            let Some(move_index) = move_slots.iter().position(|slot| slot.id == last_move) else {
                continue;
            };
            if move_slots[move_index].pp != 0 {
                continue;
            }
            move_slots[move_index].pp =
                (move_slots[move_index].pp.saturating_add(5)).min(move_slots[move_index].maxpp);
            si.push(Instruction::consume_item(handle, item.clone(), last_item.clone()));
            si.push(Instruction::SetMoveSlots {
                pokemon: handle,
                old_move_slots: battle.get_pokemon(handle).move_slots.clone(),
                new_move_slots: move_slots,
                old_base_moves: battle.get_pokemon(handle).base_moves.clone(),
                new_base_moves: base_moves,
            });
            append_symbiosis_after_item_use(battle, si, handle, &item);
            continue;
        }

        if item.as_str() != "boosterenergy" {
            continue;
        }
        let ability = simulate_ability_after(battle, si, handle);
        if ability_suppressed_by_neutralizing_gas_after(battle, si, handle, ability) {
            continue;
        }
        let should_consume = match ability.as_str() {
            "protosynthesis" => simulate_weather_kind_after(battle, si) != Weather::SunnyDay,
            "quarkdrive" => simulate_terrain_kind_after(battle, si) != Terrain::ElectricTerrain,
            _ => false,
        };
        if !should_consume {
            continue;
        }
        let ability = ability.clone();
        si.push(Instruction::consume_item(handle, item.clone(), last_item.clone()));
        let mut state = crate::effect::EffectState::new(ability.clone());
        state.set(
            "bestStat",
            EffectValue::Str(
                stat_name_id(paradox_best_stat(battle.get_pokemon(handle))).to_string(),
            ),
        );
        state.set("fromBooster", EffectValue::Bool(true));
        si.push(Instruction::AddVolatile {
            pokemon: handle,
            id: ability,
            state,
        });
        append_symbiosis_after_item_use(battle, si, handle, &item);
    }
}

pub(crate) fn append_adrenaline_orb_after_intimidate(
    battle: &Battle,
    si: &mut StateInstructions,
    holder: PokemonHandle,
    attack_change_attempted: bool,
) {
    if !attack_change_attempted || item_is_suppressed_after(battle, si, holder) {
        return;
    }
    let (hp, _, fainted) = simulate_hp_after(battle, si, holder);
    if hp == 0 || fainted {
        return;
    }
    let (item_ref, last_item_ref) = simulate_item_after(battle, si, holder);
    if item_ref.as_str() != "adrenalineorb" {
        return;
    }
    let item = item_ref.clone();
    let last_item = last_item_ref.clone();

    let boosts = simulate_boosts_after(battle, si, holder);
    let ability = simulate_ability_after(battle, si, holder);
    let speed_can_change = if ability.as_str() == "contrary" {
        boosts.spe > -6
    } else {
        boosts.spe < 6
    };
    if !speed_can_change {
        return;
    }

    let speed_boost = crate::stats::BoostsTable {
        spe: 1,
        ..Default::default()
    };
    emit_boost_instruction(battle, holder, holder, &speed_boost, si);
    si.push(Instruction::consume_item(holder, item.clone(), last_item.clone()));
    append_symbiosis_after_item_use(battle, si, holder, &item);
}

pub(crate) fn append_stolen_berry_eat(
    battle: &Battle,
    si: &mut StateInstructions,
    eater: PokemonHandle,
    berry_id: &Id,
) {
    let (hp, maxhp, fainted) = simulate_hp_after(battle, si, eater);
    if fainted || hp == 0 {
        return;
    }

    let ability = simulate_ability_after(battle, si, eater);
    let ripen = ability.as_str() == "ripen";
    let heal_cap = maxhp.saturating_sub(hp);
    match berry_id.as_str() {
        "sitrusberry" | "oranberry" | "figyberry" | "wikiberry" | "magoberry" | "aguavberry"
        | "iapapaberry" | "berryjuice" | "berry" | "goldberry" => {
            let mut heal = match berry_id.as_str() {
                "sitrusberry" => maxhp / 4,
                "oranberry" => 10,
                "figyberry" | "wikiberry" | "magoberry" | "aguavberry" | "iapapaberry" => maxhp / 3,
                "berryjuice" => 20,
                "berry" => 10,
                "goldberry" => 30,
                _ => 0,
            };
            if ripen {
                heal *= 2;
            }
            let actual = heal.min(heal_cap);
            if actual > 0 {
                si.push(Instruction::Heal {
                    pokemon: eater,
                    amount: actual,
                });
            }
        }
        "lumberry" => {
            let (status, status_state) = simulate_status_after(battle, si, eater);
            if status != crate::types::StatusCondition::None {
                si.push(Instruction::SetStatus {
                    pokemon: eater,
                    old_status: status,
                    new_status: crate::types::StatusCondition::None,
                    old_status_state: status_state,
                    new_status_state: crate::effect::EffectState::default(),
                });
            }
            if let Some(confusion_state) = simulate_volatile_after(battle, si, eater, &ID_CONFUSION)
            {
                si.push(Instruction::RemoveVolatile {
                    pokemon: eater,
                    id: ID_CONFUSION.clone(),
                    state: confusion_state,
                });
            }
        }
        "cheriberry" | "chestoberry" | "pechaberry" | "rawstberry" | "aspearberry" => {
            let (status, status_state) = simulate_status_after(battle, si, eater);
            let cures = match berry_id.as_str() {
                "cheriberry" => status == crate::types::StatusCondition::Par,
                "chestoberry" => status == crate::types::StatusCondition::Slp,
                "pechaberry" => matches!(
                    status,
                    crate::types::StatusCondition::Psn | crate::types::StatusCondition::Tox
                ),
                "rawstberry" => status == crate::types::StatusCondition::Brn,
                "aspearberry" => status == crate::types::StatusCondition::Frz,
                _ => false,
            };
            if cures {
                si.push(Instruction::SetStatus {
                    pokemon: eater,
                    old_status: status,
                    new_status: crate::types::StatusCondition::None,
                    old_status_state: status_state,
                    new_status_state: crate::effect::EffectState::default(),
                });
            }
        }
        "persimberry" => {
            if let Some(confusion_state) = simulate_volatile_after(battle, si, eater, &ID_CONFUSION)
            {
                si.push(Instruction::RemoveVolatile {
                    pokemon: eater,
                    id: ID_CONFUSION.clone(),
                    state: confusion_state,
                });
            }
        }
        "liechiberry" | "ganlonberry" | "salacberry" | "petayaberry" | "apicotberry"
        | "keeberry" | "marangaberry" => {
            let old = simulate_boosts_after(battle, si, eater);
            let mut new = old;
            let boost = if ripen { 2 } else { 1 };
            match berry_id.as_str() {
                "liechiberry" => new.atk = (new.atk + boost).min(6),
                "ganlonberry" => new.def = (new.def + boost).min(6),
                "salacberry" => new.spe = (new.spe + boost).min(6),
                "petayaberry" => new.spa = (new.spa + boost).min(6),
                "apicotberry" => new.spd = (new.spd + boost).min(6),
                "keeberry" => new.def = (new.def + boost).min(6),
                "marangaberry" => new.spd = (new.spd + boost).min(6),
                _ => {}
            }
            if new != old {
                si.push(Instruction::SetBoosts {
                    pokemon: eater,
                    old,
                    new,
                });
            }
        }
        _ => {}
    }
}

pub(crate) fn hp_threshold_item_heal_amount(item: &Id, maxhp: u32, ripen: bool) -> Option<u32> {
    let mut heal = match item.as_str() {
        "sitrusberry" => maxhp / 4,
        "oranberry" => 10,
        "figyberry" | "wikiberry" | "magoberry" | "aguavberry" | "iapapaberry" => maxhp / 3,
        "berryjuice" => 20,
        "goldberry" => 30,
        _ => return None,
    };
    if ripen {
        heal *= 2;
    }
    Some(heal)
}

pub(crate) fn hp_threshold_item_triggers_at(item: &Id, hp: u32, maxhp: u32, ability: &str) -> bool {
    match item.as_str() {
        "sitrusberry" | "oranberry" | "berryjuice" => hp * 2 <= maxhp,
        "figyberry" | "wikiberry" | "magoberry" | "aguavberry" | "iapapaberry" => {
            if ability == "gluttony" {
                hp * 2 <= maxhp
            } else {
                hp * 4 <= maxhp
            }
        }
        _ => false,
    }
}

pub fn apply_unburden_item_trigger(battle: &Battle, si: &mut StateInstructions) {
    // Fast path: skip the active scan unless an Unburden holder exists or
    // a SetAbility in `si` could install one (Skill Swap/Trace).
    let mut any_unburden_active = false;
    for side in &battle.sides {
        for idx_opt in &side.active {
            let Some(idx) = idx_opt else { continue };
            if side.pokemon[*idx].ability.as_str() == "unburden" {
                any_unburden_active = true;
                break;
            }
        }
        if any_unburden_active {
            break;
        }
    }
    let any_set_ability = si
        .instruction_list
        .iter()
        .any(|i| matches!(i, Instruction::SetAbility { .. }));
    if !any_unburden_active && !any_set_ability {
        return;
    }

    let active = active_holders_after(battle, si);

    for handle in active {
        let pkmn = battle.get_pokemon(handle);
        if pkmn.ability.as_str() != "unburden" || pkmn.item.is_empty() {
            continue;
        }
        let (_, _, fainted) = simulate_hp_after(battle, si, handle);
        if fainted {
            continue;
        }
        let (post_item_ref, _) = simulate_item_after(battle, si, handle);
        if !post_item_ref.is_empty() {
            continue;
        }
        if simulate_volatile_present_after(battle, si, handle, &ID_UNBURDEN) {
            continue;
        }

        let state = crate::effect::EffectState::new(ID_UNBURDEN.clone());
        si.push(Instruction::AddVolatile {
            pokemon: handle,
            id: ID_UNBURDEN.clone(),
            state,
        });
    }
}

pub(crate) fn apply_mental_herb_trigger(
    battle: &Battle,
    si: &mut StateInstructions,
    holders: &[PokemonHandle],
) {
    for handle in holders {
        let (item_ref, last_item_ref) = simulate_item_after(battle, si, *handle);
        if item_ref.as_str() != "mentalherb" {
            continue;
        }
        let item = item_ref.clone();
        let last_item = last_item_ref.clone();
        if item_is_suppressed_after(battle, si, *handle) {
            continue;
        }
        let (_, _, fainted) = simulate_hp_after(battle, si, *handle);
        if fainted {
            continue;
        }
        let mut removes: Vec<(Id, crate::effect::EffectState)> = Vec::new();
        for cid in [
            &*ID_ATTRACT,
            &*ID_TAUNT,
            &*ID_ENCORE,
            &*ID_TORMENT,
            &*ID_DISABLE,
            &*ID_HEALBLOCK,
        ] {
            if let Some(state) = simulate_volatile_after(battle, si, *handle, cid) {
                removes.push((cid.clone(), state));
            }
        }
        if removes.is_empty() {
            continue;
        }
        for (cid, state) in removes {
            si.push(Instruction::RemoveVolatile {
                pokemon: *handle,
                id: cid,
                state,
            });
        }
        si.push(Instruction::consume_item(*handle, item.clone(), last_item.clone()));
    }
}

pub fn apply_boost_and_volatile_item_triggers(
    battle: &Battle,
    si: &mut StateInstructions,
    triggering_move_id: Option<&Id>,
) {
    // Fast path: skip the four-loop fan-out unless a watched item is held
    // or could be installed by an instruction in `si`.
    let any_relevant_item_held = battle.sides.iter().any(|side| {
        side.active.iter().any(|maybe| {
            maybe.is_some_and(|idx| {
                matches!(
                    side.pokemon[idx].item.as_str(),
                    "berserkgene" | "whiteherb" | "ejectpack" | "mentalherb"
                )
            })
        })
    });
    let any_set_item = si
        .instruction_list
        .iter()
        .any(|i| matches!(i, Instruction::SetItem { .. }));
    if !any_relevant_item_held && !any_set_item {
        return;
    }

    let holders = active_holders_after(battle, si);

    if battle_ended_after(battle, si) {
        return;
    }

    for handle in &holders {
        let (item_ref, last_item_ref) = simulate_item_after(battle, si, *handle);
        if item_ref.as_str() != "berserkgene" {
            continue;
        }
        let item = item_ref.clone();
        let last_item = last_item_ref.clone();
        if item_is_suppressed_after(battle, si, *handle) {
            continue;
        }
        let (_, _, fainted) = simulate_hp_after(battle, si, *handle);
        if fainted {
            continue;
        }

        let old_boosts = simulate_boosts_after(battle, si, *handle);
        let mut new_boosts = old_boosts;
        new_boosts.atk = (new_boosts.atk + 2).min(6);
        if new_boosts != old_boosts {
            si.push(Instruction::SetBoosts {
                pokemon: *handle,
                old: old_boosts,
                new: new_boosts,
            });
        }

        si.push(Instruction::consume_item(*handle, item.clone(), last_item.clone()));

        let already_confused =
            simulate_volatile_present_after(battle, si, *handle, &ID_CONFUSION);
        let own_tempo = battle.get_pokemon(*handle).ability.as_str() == "owntempo";
        if !already_confused && !own_tempo {
            let mut confusion = crate::effect::EffectState::new(ID_CONFUSION.clone());
            confusion.set("time", crate::effect::EffectValue::Int(0));
            si.push(Instruction::AddVolatile {
                pokemon: *handle,
                id: ID_CONFUSION.clone(),
                state: confusion,
            });
        }
    }

    for handle in &holders {
        let (item_ref, last_item_ref) = simulate_item_after(battle, si, *handle);
        if item_ref.as_str() != "whiteherb" {
            continue;
        }
        let item = item_ref.clone();
        let last_item = last_item_ref.clone();
        if item_is_suppressed_after(battle, si, *handle) {
            continue;
        }
        let (_, _, fainted) = simulate_hp_after(battle, si, *handle);
        if fainted {
            continue;
        }
        let post = simulate_boosts_after(battle, si, *handle);
        let mut cleared = post;
        if !zero_negative_boost_components(&mut cleared) {
            continue;
        }
        si.push(Instruction::SetBoosts {
            pokemon: *handle,
            old: post,
            new: cleared,
        });
        si.push(Instruction::consume_item(*handle, item.clone(), last_item.clone()));
        append_symbiosis_after_item_use(battle, si, *handle, &item);
    }

    for handle in &holders {
        let (item_ref, last_item_ref) = simulate_item_after(battle, si, *handle);
        if item_ref.as_str() != "ejectpack" {
            continue;
        }
        let item = item_ref.clone();
        let last_item = last_item_ref.clone();
        if item_is_suppressed_after(battle, si, *handle) {
            continue;
        }
        if triggering_move_id.is_some_and(|id| id.as_str() == "partingshot") {
            continue;
        }
        let (_, _, fainted) = simulate_hp_after(battle, si, *handle);
        if fainted {
            continue;
        }
        let current = battle.get_pokemon(*handle).boosts;
        let post = simulate_boosts_after(battle, si, *handle);
        let newly_lowered = post.atk < current.atk
            || post.def < current.def
            || post.spa < current.spa
            || post.spd < current.spd
            || post.spe < current.spe
            || post.accuracy < current.accuracy
            || post.evasion < current.evasion;
        if !newly_lowered {
            continue;
        }
        let holder_pkmn = battle.get_pokemon(*handle);
        if holder_pkmn.has_volatile(&ID_COMMANDING)
            || holder_pkmn.has_volatile(&ID_COMMANDED)
        {
            continue;
        }
        let can_switch = can_switch_to_bench_after(battle, si, *handle);
        if !can_switch {
            continue;
        }
        si.push(Instruction::consume_item(*handle, item.clone(), last_item.clone()));
        crate::engine::flow::switch_helpers::force_switch_one(battle, *handle, si);
    }

    apply_mental_herb_trigger(battle, si, &holders);
}

/// Re-evaluate HP-threshold berry triggers for every active holder; used after
/// Magic Room ends so previously-suppressed items resume checking thresholds.
pub(crate) fn apply_hp_threshold_items_for_all_active(
    battle: &Battle,
    si: &mut StateInstructions,
) {
    let holders = active_holders_after(battle, si);
    for handle in holders {
        let (hp, maxhp, fainted) = simulate_hp_after(battle, si, handle);
        if fainted || hp == 0 {
            continue;
        }
        if item_is_suppressed_after(battle, si, handle) {
            continue;
        }
        if opponent_has_unnerve_after(battle, si, handle.side) {
            continue;
        }
        let (item_ref, last_item_ref) = simulate_item_after(battle, si, handle);
        let ability = simulate_ability_after(battle, si, handle);
        if !hp_threshold_item_triggers_at(item_ref, hp, maxhp, ability.as_str()) {
            continue;
        }
        let item = item_ref.clone();
        let last_item = last_item_ref.clone();
        let ripen = ability.as_str() == "ripen";
        let Some(heal) = hp_threshold_item_heal_amount(&item, maxhp, ripen) else {
            continue;
        };
        if simulate_volatile_present_after(battle, si, handle, &ID_HEALBLOCK) {
            continue;
        }
        let cap = maxhp.saturating_sub(hp);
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
}

pub(crate) fn apply_hp_based_item_triggers(battle: &Battle, si: &mut StateInstructions) {
    let mut damaged: Vec<PokemonHandle> = Vec::new();
    for inst in &si.instruction_list {
        match inst {
            Instruction::Damage { pokemon, .. } => {
                if !damaged.contains(pokemon) {
                    damaged.push(*pokemon);
                }
            }
            Instruction::SetHp { pokemon, old, new } if new < old => {
                if !damaged.contains(pokemon) {
                    damaged.push(*pokemon);
                }
            }
            _ => {}
        }
    }
    for handle in damaged {
        let (hp, maxhp, fainted) = simulate_hp_after(battle, si, handle);
        if fainted || hp == 0 {
            continue;
        }
        if item_is_suppressed_after(battle, si, handle) {
            continue;
        }
        if opponent_has_unnerve_after(battle, si, handle.side) {
            continue;
        }

        let (item_ref, last_item_ref) = simulate_item_after(battle, si, handle);
        let ability = simulate_ability_after(battle, si, handle);
        if !hp_threshold_item_triggers_at(item_ref, hp, maxhp, ability.as_str()) {
            continue;
        }
        let item = item_ref.clone();
        let last_item = last_item_ref.clone();
        let ripen = ability.as_str() == "ripen";
        let Some(heal) = hp_threshold_item_heal_amount(&item, maxhp, ripen) else {
            continue;
        };
        // Heal Block prevents heal berries from being eaten at all.
        if simulate_volatile_present_after(battle, si, handle, &ID_HEALBLOCK) {
            continue;
        }

        let cap = maxhp.saturating_sub(hp);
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
}

pub(crate) fn apply_status_based_item_triggers(battle: &Battle, si: &mut StateInstructions) {
    use crate::types::StatusCondition;

    // Fast path: skip everything unless a status was just applied OR an
    // active is currently statused/confused.
    let mut has_set_status = false;
    let mut has_add_confusion = false;
    for inst in &si.instruction_list {
        match inst {
            Instruction::SetStatus { new_status, .. }
                if *new_status != StatusCondition::None =>
            {
                has_set_status = true;
            }
            Instruction::AddVolatile { id, .. } if id == &*ID_CONFUSION => {
                has_add_confusion = true;
            }
            _ => {}
        }
        if has_set_status && has_add_confusion {
            break;
        }
    }
    if !has_set_status && !has_add_confusion {
        let any_active_statused_or_confused = battle.sides.iter().any(|side| {
            side.active.iter().any(|maybe| {
                maybe.is_some_and(|idx| {
                    let p = &side.pokemon[idx];
                    p.status != StatusCondition::None || p.has_volatile(&ID_CONFUSION)
                })
            })
        });
        if !any_active_statused_or_confused {
            return;
        }
    }
    // Second gate: skip both passes unless a status-cure berry is held or
    // could be installed by a SetItem instruction.
    let any_cure_berry_held = battle.sides.iter().any(|side| {
        side.active.iter().any(|maybe| {
            maybe.is_some_and(|idx| {
                matches!(
                    side.pokemon[idx].item.as_str(),
                    "lumberry"
                        | "miracleberry"
                        | "pechaberry"
                        | "psncureberry"
                        | "chestoberry"
                        | "mintberry"
                        | "rawstberry"
                        | "iceberry"
                        | "cheriberry"
                        | "przcureberry"
                        | "aspearberry"
                        | "burntberry"
                        | "persimberry"
                        | "bitterberry"
                )
            })
        })
    });
    let any_set_item = si
        .instruction_list
        .iter()
        .any(|i| matches!(i, Instruction::SetItem { .. }));
    if !any_cure_berry_held && !any_set_item {
        return;
    }

    if battle_ended_after(battle, si) {
        return;
    }

    // (a) Major-status cures.
    let mut status_targets: Vec<PokemonHandle> = Vec::new();
    for inst in &si.instruction_list {
        if let Instruction::SetStatus {
            pokemon,
            new_status,
            ..
        } = inst
        {
            if *new_status != StatusCondition::None && !status_targets.contains(pokemon) {
                status_targets.push(*pokemon);
            }
        }
    }
    for (side_idx, side) in battle.sides.iter().enumerate() {
        for idx in side.active.iter().flatten() {
            let handle = PokemonHandle::new(side_idx, *idx);
            if battle.get_pokemon(handle).status != StatusCondition::None
                && !status_targets.contains(&handle)
            {
                status_targets.push(handle);
            }
        }
    }
    for handle in status_targets {
        let (_, _, fainted) = simulate_hp_after(battle, si, handle);
        if fainted {
            continue;
        }
        if item_is_suppressed_after(battle, si, handle) {
            continue;
        }
        let (status, status_state) = simulate_status_after(battle, si, handle);
        if status == StatusCondition::None {
            continue;
        }
        if opponent_has_unnerve_after(battle, si, handle.side) {
            continue;
        }
        let (item_ref, last_item_ref) = simulate_item_after(battle, si, handle);
        let cures: bool = match (item_ref.as_str(), status) {
            ("lumberry" | "miracleberry", _) => true,
            ("pechaberry" | "psncureberry", StatusCondition::Psn) => true,
            ("pechaberry" | "psncureberry", StatusCondition::Tox) => true,
            ("chestoberry" | "mintberry", StatusCondition::Slp) => true,
            ("rawstberry" | "iceberry", StatusCondition::Brn) => true,
            ("cheriberry" | "przcureberry", StatusCondition::Par) => true,
            ("aspearberry" | "burntberry", StatusCondition::Frz) => true,
            _ => false,
        };
        if !cures {
            continue;
        }
        let item = item_ref.clone();
        let last_item = last_item_ref.clone();
        // Fresh default state clears the Tox stage / sleep counter the just-
        // applied SetStatus wrote.
        si.push(Instruction::SetStatus {
            pokemon: handle,
            old_status: status,
            new_status: StatusCondition::None,
            old_status_state: status_state,
            new_status_state: crate::effect::EffectState::default(),
        });
        si.push(Instruction::consume_item(handle, item.clone(), last_item.clone()));
        append_symbiosis_after_item_use(battle, si, handle, &item);
    }

    // (b) Confusion cures. If Lum was already consumed in (a), the item
    // simulation reports `none` here and this loop falls through.
    let mut confused_targets: Vec<(PokemonHandle, crate::effect::EffectState)> = Vec::new();
    for inst in &si.instruction_list {
        if let Instruction::AddVolatile { pokemon, id, state } = inst {
            if id == &*ID_CONFUSION && !confused_targets.iter().any(|(h, _)| h == pokemon) {
                confused_targets.push((*pokemon, state.clone()));
            }
        }
    }
    for (handle, vol_state) in confused_targets {
        let (_, _, fainted) = simulate_hp_after(battle, si, handle);
        if fainted {
            continue;
        }
        if item_is_suppressed_after(battle, si, handle) {
            continue;
        }
        if opponent_has_unnerve_after(battle, si, handle.side) {
            continue;
        }
        let (item_ref, last_item_ref) = simulate_item_after(battle, si, handle);
        let cures = matches!(
            item_ref.as_str(),
            "lumberry" | "miracleberry" | "persimberry" | "bitterberry"
        );
        if !cures {
            continue;
        }
        let item = item_ref.clone();
        let last_item = last_item_ref.clone();
        si.push(Instruction::RemoveVolatile {
            pokemon: handle,
            id: ID_CONFUSION.clone(),
            state: vol_state,
        });
        si.push(Instruction::consume_item(handle, item.clone(), last_item.clone()));
        append_symbiosis_after_item_use(battle, si, handle, &item);
    }
}

pub fn apply_update_item_triggers(battle: &Battle, si: &mut StateInstructions) {
    apply_start_update_items(battle, si);
    apply_hp_threshold_items(battle, si);
    apply_status_based_item_triggers(battle, si);
    apply_boost_and_volatile_item_triggers(battle, si, None);
    apply_unburden_item_trigger(battle, si);
}
