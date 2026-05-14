use super::*;

pub(crate) fn append_thief_item_transfer(
    battle: &Battle,
    si: &mut StateInstructions,
    source: PokemonHandle,
    target: PokemonHandle,
    move_data: &MoveData,
    actual: u32,
) {
    if actual == 0
        || source == target
        || !matches!(move_data.id.as_str(), "thief" | "covet")
        || !crate::engine::combat::attack_properties::item_can_be_taken_from_target_flat(
            battle, source, target,
        )
    {
        return;
    }

    // Thief/Covet bail when the user just consumed their own gem this hit.
    if source_consumed_gem_in_branch(si, source)
        || battle.get_pokemon(source).has_volatile(&ID_GEM)
    {
        return;
    }

    let (source_item, source_last_item) = { let r = simulate_item_after(battle, si, source); (r.0.clone(), r.1.clone()) };
    if !source_item.is_empty() {
        return;
    }
    let (target_item, target_last_item) = { let r = simulate_item_after(battle, si, target); (r.0.clone(), r.1.clone()) };
    if target_item.is_empty() {
        return;
    }

    si.push(Instruction::take_item(target, target_item.clone(), target_last_item.clone()));
    si.push(Instruction::SetItem {
        pokemon: source,
        old_item: source_item.clone(),
        new_item: target_item.clone(),
        old_last_item: source_last_item.clone(),
        new_last_item: source_last_item.clone(),
    });
}

fn target_item_consumed_before_magician(
    battle: &Battle,
    si: &StateInstructions,
    source: PokemonHandle,
    target: PokemonHandle,
    move_data: &MoveData,
    target_item: &Id,
    actual: u32,
) -> bool {
    if actual == 0 || move_data.category == Category::Status {
        return false;
    }

    let (target_hp, _, target_fainted) = simulate_hp_after(battle, si, target);
    match target_item.as_str() {
        "airballoon" => true,
        "weaknesspolicy" | "enigmaberry" => {
            if target_fainted || target_hp == 0 {
                return false;
            }
            let attacker = battle.get_pokemon(source);
            let defender = battle.get_pokemon(target);
            let (ability_move_type, _) = override_move_type(attacker, move_data);
            let move_type = move_specific_type_override(
                move_data.id.as_str(),
                ability_move_type,
                battle,
                attacker,
            );
            let defender_types = defender.get_effective_types();
            type_effectiveness_for_attack(
                battle,
                attacker,
                defender,
                &move_data.id,
                move_type,
                &defender_types,
            ) > 1.0
        }
        "absorbbulb" | "cellbattery" | "luminousmoss" | "snowball" | "keeberry"
        | "marangaberry" => damaging_hit_item_boost(
            battle,
            source,
            target,
            &move_data.id,
            move_data,
            target_item,
        )
        .is_some(),
        "ejectbutton" => {
            !target_fainted
                && target_hp > 0
                && source != target
                && can_switch_to_bench(battle, target)
        }
        "redcard" => {
            if target_fainted || target_hp == 0 || source == target {
                return false;
            }
            if move_data.force_switch {
                return false;
            }
            let (source_hp, _, source_fainted) = simulate_hp_after(battle, si, source);
            !source_fainted && source_hp > 0 && can_switch_to_bench(battle, source)
        }
        _ => false,
    }
}

fn damaging_hit_item_boost(
    battle: &Battle,
    source: PokemonHandle,
    holder: PokemonHandle,
    move_id: &Id,
    move_data: &MoveData,
    item: &Id,
) -> Option<crate::stats::BoostsTable> {
    if move_data.category == Category::Status {
        return None;
    }

    match item.as_str() {
        "keeberry" => {
            if move_data.id.as_str() == "present" && move_data.heal.is_some() {
                return None;
            }
            if move_data.category == Category::Physical {
                let defender = battle.get_pokemon(holder);
                let boost = if defender.ability.as_str() == "ripen" {
                    2
                } else {
                    1
                };
                return Some(crate::stats::BoostsTable {
                    def: boost,
                    ..Default::default()
                });
            }
        }
        "marangaberry" => {
            if move_data.category == Category::Special {
                let defender = battle.get_pokemon(holder);
                let boost = if defender.ability.as_str() == "ripen" {
                    2
                } else {
                    1
                };
                return Some(crate::stats::BoostsTable {
                    spd: boost,
                    ..Default::default()
                });
            }
        }
        "absorbbulb" | "cellbattery" | "luminousmoss" | "snowball" => {
            let attacker = battle.get_pokemon(source);
            let (ability_move_type, _) = override_move_type(attacker, move_data);
            let move_type =
                move_specific_type_override(move_id.as_str(), ability_move_type, battle, attacker);
            let boost = match (item.as_str(), move_type) {
                ("absorbbulb", PokemonType::Water) => crate::stats::BoostsTable {
                    spa: 1,
                    ..Default::default()
                },
                ("cellbattery", PokemonType::Electric) => crate::stats::BoostsTable {
                    atk: 1,
                    ..Default::default()
                },
                ("luminousmoss", PokemonType::Water) => crate::stats::BoostsTable {
                    spd: 1,
                    ..Default::default()
                },
                ("snowball", PokemonType::Ice) => crate::stats::BoostsTable {
                    atk: 1,
                    ..Default::default()
                },
                _ => return None,
            };
            return Some(boost);
        }
        _ => {}
    }

    None
}

fn append_damaging_hit_item_boost(
    battle: &Battle,
    si: &mut StateInstructions,
    handle: PokemonHandle,
    item: &Id,
    last_item: Id,
    boosts: &crate::stats::BoostsTable,
) {
    emit_boost_instruction(battle, handle, handle, boosts, si);
    si.push(Instruction::consume_item(handle, item.clone(), last_item.clone()));
    append_symbiosis_after_item_use(battle, si, handle, item);
}

fn source_consumed_gem_in_branch(si: &StateInstructions, source: PokemonHandle) -> bool {
    si.instruction_list.iter().any(|inst| {
        matches!(
            inst,
            Instruction::SetItem { pokemon, old_item, new_item, .. }
                if *pokemon == source
                    && new_item.is_empty()
                    && gem_item_type(old_item.as_str()).is_some()
        )
    })
}

pub(crate) fn append_gem_consumption(
    battle: &Battle,
    si: &mut StateInstructions,
    source: PokemonHandle,
    target: PokemonHandle,
    move_data: &MoveData,
    move_type: PokemonType,
) {
    if source == target
        || move_data.category == Category::Status
        || move_data.flags.pledgecombo
        || item_is_suppressed_after(battle, si, source)
    {
        return;
    }

    let (item, last_item) = { let r = simulate_item_after(battle, si, source); (r.0.clone(), r.1.clone()) };
    let Some(gem_type) = gem_item_type(item.as_str()) else {
        return;
    };
    if gem_type != move_type {
        return;
    }

    si.push(Instruction::consume_item(source, item.clone(), last_item.clone()));
    append_symbiosis_after_item_use(battle, si, source, &item);
}

pub(crate) fn append_magician_item_transfer(
    battle: &Battle,
    si: &mut StateInstructions,
    source: PokemonHandle,
    target: PokemonHandle,
    move_data: &MoveData,
    actual: u32,
) {
    if actual == 0
        || source == target
        || move_data.id.as_str() == "fling"
        || move_data.category == Category::Status
    {
        return;
    }

    let source_pokemon = battle.get_pokemon(source);
    if source_pokemon.ability.as_str() != "magician"
        || source_pokemon.has_volatile(&ID_GEM)
        || source_consumed_gem_in_branch(si, source)
        || simulate_volatile_present_after(battle, si, source, &ID_GASTROACID)
        || ability_suppressed_by_neutralizing_gas_after(battle, si, source, &source_pokemon.ability)
    {
        return;
    }

    let (source_hp, _, source_fainted) = simulate_hp_after(battle, si, source);
    if source_fainted || source_hp == 0 {
        return;
    }
    let (source_item, source_last_item) = { let r = simulate_item_after(battle, si, source); (r.0.clone(), r.1.clone()) };
    if !source_item.is_empty() {
        return;
    }

    let (target_item, target_last_item) = { let r = simulate_item_after(battle, si, target); (r.0.clone(), r.1.clone()) };
    if target_item.is_empty()
        || !crate::engine::combat::attack_properties::item_can_be_taken_from_target_flat(
            battle, source, target,
        )
        || target_item_consumed_before_magician(
            battle,
            si,
            source,
            target,
            move_data,
            &target_item,
            actual,
        )
    {
        return;
    }

    si.push(Instruction::take_item(target, target_item.clone(), target_last_item.clone()));
    si.push(Instruction::SetItem {
        pokemon: source,
        old_item: source_item.clone(),
        new_item: target_item.clone(),
        old_last_item: source_last_item.clone(),
        new_last_item: source_last_item.clone(),
    });
}

pub(crate) fn append_pickpocket_item_transfer(
    battle: &Battle,
    si: &mut StateInstructions,
    source: PokemonHandle,
    target: PokemonHandle,
) {
    if source == target || battle.get_pokemon(target).ability.as_str() != "pickpocket" {
        return;
    }

    let (target_hp, _, target_fainted) = simulate_hp_after(battle, si, target);
    if target_fainted || target_hp == 0 {
        return;
    }
    let (source_hp, _, source_fainted) = simulate_hp_after(battle, si, source);
    if source_fainted || source_hp == 0 {
        return;
    }

    let (target_item, target_last_item) = { let r = simulate_item_after(battle, si, target); (r.0.clone(), r.1.clone()) };
    if !target_item.is_empty() {
        return;
    }
    let (source_item, source_last_item) = { let r = simulate_item_after(battle, si, source); (r.0.clone(), r.1.clone()) };
    if source_item.is_empty()
        || !crate::engine::combat::attack_properties::item_can_be_taken_from_target_flat(
            battle, target, source,
        )
    {
        return;
    }

    si.push(Instruction::consume_item(source, source_item.clone(), source_last_item.clone()));
    si.push(Instruction::SetItem {
        pokemon: target,
        old_item: target_item.clone(),
        new_item: source_item.clone(),
        old_last_item: target_last_item.clone(),
        new_last_item: target_last_item.clone(),
    });
}

pub(crate) fn append_ko_path_after_move_secondary_self_items(
    battle: &Battle,
    si: &mut StateInstructions,
    source: PokemonHandle,
    target: PokemonHandle,
    move_data: &MoveData,
    actual: u32,
    allow_after_move_items: bool,
) {
    if actual == 0 || source == target {
        return;
    }

    let source_pokemon = battle.get_pokemon(source);

    append_thief_item_transfer(battle, si, source, target, move_data, actual);
    append_magician_item_transfer(battle, si, source, target, move_data, actual);
    append_throat_spray_after_sound_move(battle, source, move_data, si);
    apply_unburden_item_trigger(battle, si);

    let sheer_force_suppresses_life_orb = source_pokemon.ability.as_str() == "sheerforce"
        && (move_data
            .secondaries
            .as_ref()
            .map(|ss| !ss.is_empty())
            .unwrap_or(false)
            || move_data.secondary.is_some());
    if allow_after_move_items
        && source_pokemon.item.as_str() == "lifeorb"
        && move_data.category != Category::Status
        && !sheer_force_suppresses_life_orb
        && source_pokemon.ability.as_str() != "magicguard"
        && !item_is_suppressed_after(battle, si, source)
    {
        push_self_damage_instruction(battle, si, source, source_pokemon.maxhp / 10);
    }

    let source_item = simulate_item_after(battle, si, source).0.clone();
    if allow_after_move_items
        && source_item.as_str() == "shellbell"
        && !item_is_suppressed_after(battle, si, source)
    {
        push_capped_heal_if_alive(battle, si, source, (actual / 8).max(1));
    }
}

pub(crate) fn append_throat_spray_after_sound_move(
    battle: &Battle,
    source: PokemonHandle,
    move_data: &MoveData,
    si: &mut StateInstructions,
) {
    if !move_data.flags.sound {
        return;
    }

    let (hp, _, fainted) = simulate_hp_after(battle, si, source);
    if fainted || hp == 0 || item_is_suppressed_after(battle, si, source) {
        return;
    }

    // Throat Spray needs the move to have actually connected. A status
    // move that produced no boosts/status/volatile/damage on the foe
    // counts as a miss (e.g. Screech blocked by Clear Amulet).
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
    if move_failed {
        return;
    }
    if move_data.category == crate::types::Category::Status {
        let had_effect_on_target = si.instruction_list.iter().any(|inst| match inst {
            Instruction::SetBoosts { pokemon, old, new } => {
                *pokemon != source && old != new
            }
            Instruction::SetStatus {
                pokemon,
                old_status,
                new_status,
                ..
            } => *pokemon != source && old_status != new_status,
            Instruction::AddVolatile { pokemon, .. } => *pokemon != source,
            Instruction::Damage { pokemon, amount } => *pokemon != source && *amount > 0,
            Instruction::SetSideCondition { side, new, .. } => {
                *side != source.side && new.is_some()
            }
            // Phazing moves (Roar, Whirlwind, Dragon Tail) emit SetActiveSlot
            // on the foe side; counts as connecting.
            Instruction::SetActiveSlot { side, .. } => *side != source.side,
            // Field-changing status moves (weather, terrain, trick room)
            // count as connecting even with no per-target mutation.
            Instruction::SetWeather { .. }
            | Instruction::SetTerrain { .. }
            | Instruction::SetPseudoWeather { .. } => true,
            _ => false,
        });
        // Self-target boosts/heals/volatiles (Swords Dance, Rest, Substitute)
        // also count as connecting.
        let self_effect = si.instruction_list.iter().any(|inst| match inst {
            Instruction::SetBoosts { pokemon, old, new } => {
                *pokemon == source && old != new
            }
            Instruction::SetStatus {
                pokemon,
                old_status,
                new_status,
                ..
            } => *pokemon == source && old_status != new_status,
            Instruction::AddVolatile { pokemon, .. } => *pokemon == source,
            Instruction::Heal { pokemon, amount } => *pokemon == source && *amount > 0,
            _ => false,
        });
        if !had_effect_on_target && !self_effect {
            return;
        }
    }

    let (item, last_item) = { let r = simulate_item_after(battle, si, source); (r.0.clone(), r.1.clone()) };
    if item.as_str() != "throatspray" {
        return;
    }

    // Boost is suppressed when the foe side has no live pokemon, but the
    // item is still consumed.
    let foe_side = 1 - source.side;
    let foe_alive =
        crate::engine::state::state_after::side_has_available_pokemon_after(battle, si, foe_side);
    if foe_alive {
        let spa_boost = crate::stats::BoostsTable {
            spa: 1,
            ..Default::default()
        };
        emit_boost_instruction(battle, source, source, &spa_boost, si);
    }
    si.push(Instruction::consume_item(source, item.clone(), last_item.clone()));
    append_symbiosis_after_item_use(battle, si, source, &item);
}

pub(crate) fn append_symbiosis_after_item_use(
    battle: &Battle,
    si: &mut StateInstructions,
    item_user: PokemonHandle,
    used_item: &Id,
) {
    append_cheek_pouch_after_berry_use(battle, si, item_user, used_item);

    if used_item.is_empty() || battle.sides[item_user.side].active_slots < 2 {
        return;
    }
    let active = active_holders_after(battle, si);
    if !active.contains(&item_user) {
        return;
    }
    let (user_hp, _, user_fainted) = simulate_hp_after(battle, si, item_user);
    if user_fainted || user_hp == 0 {
        return;
    }
    let (user_item, user_last_item) = { let r = simulate_item_after(battle, si, item_user); (r.0.clone(), r.1.clone()) };
    if !user_item.is_empty() {
        return;
    }

    for donor in active {
        if donor.side != item_user.side || donor == item_user {
            continue;
        }
        let donor_pkmn = battle.get_pokemon(donor);
        if donor_pkmn.ability.as_str() != "symbiosis" {
            continue;
        }
        let (donor_hp, _, donor_fainted) = simulate_hp_after(battle, si, donor);
        if donor_fainted || donor_hp == 0 {
            continue;
        }
        let (donor_item, donor_last_item) = { let r = simulate_item_after(battle, si, donor); (r.0.clone(), r.1.clone()) };
        if donor_item.is_empty()
            || !symbiosis_item_transfer_allowed(battle, &donor_item, donor, item_user)
        {
            continue;
        }

        si.push(Instruction::SetItem {
            pokemon: donor,
            old_item: donor_item.clone(),
            new_item: Id::none(),
            old_last_item: donor_last_item.clone(),
            new_last_item: donor_last_item.clone(),
        });
        si.push(Instruction::SetItem {
            pokemon: item_user,
            old_item: user_item.clone(),
            new_item: donor_item.clone(),
            old_last_item: user_last_item.clone(),
            new_last_item: user_last_item.clone(),
        });
        return;
    }
}

pub(crate) fn append_cheek_pouch_after_berry_use(
    battle: &Battle,
    si: &mut StateInstructions,
    item_user: PokemonHandle,
    used_item: &Id,
) {
    if used_item.is_empty()
        || !battle
            .dex
            .get_item(used_item)
            .is_some_and(|item| item.is_berry)
    {
        return;
    }

    let ability = simulate_ability_after(battle, si, item_user);
    if ability.as_str() != "cheekpouch"
        || simulate_volatile_present_after(battle, si, item_user, &ID_GASTROACID)
        || ability_suppressed_by_neutralizing_gas_after(battle, si, item_user, ability)
    {
        return;
    }

    let (_, maxhp, _) = simulate_hp_after(battle, si, item_user);
    push_capped_heal_if_alive(battle, si, item_user, maxhp / 3);
}

pub(crate) fn append_direct_hit_item_removal(
    battle: &Battle,
    si: &mut StateInstructions,
    source: PokemonHandle,
    move_id: &Id,
    target: PokemonHandle,
) {
    if !matches!(move_id.as_str(), "knockoff" | "corrosivegas")
        || !crate::engine::combat::attack_properties::item_can_be_taken_from_target_after(
            battle, Some(si), source, target,
        )
    {
        return;
    }

    let (target_item, target_last_item) = { let r = simulate_item_after(battle, si, target); (r.0.clone(), r.1.clone()) };
    if target_item.is_empty() {
        return;
    }

    // Knock Off / Corrosive Gas do NOT set `last_item`, so Harvest cannot
    // recover the berry on subsequent turns.
    si.push(Instruction::take_item(target, target_item.clone(), target_last_item.clone()));
}

pub(crate) fn apply_damaging_hit_item_triggers(
    battle: &Battle,
    si: &mut StateInstructions,
    move_id: &Id,
    cached_move_data: Option<&MoveData>,
    source: PokemonHandle,
    _target: PokemonHandle,
) {
    // Outer fast path: skip the pre-scan unless a watched item is held now
    // or could be installed by an instruction in `si`.
    fn watched(s: &str) -> bool {
        matches!(
            s,
            "airballoon"
                | "jabocaberry"
                | "rowapberry"
                | "absorbbulb"
                | "cellbattery"
                | "luminousmoss"
                | "snowball"
                | "keeberry"
                | "marangaberry"
                | "enigmaberry"
                | "weaknesspolicy"
                | "ejectbutton"
                | "redcard"
        )
    }
    let any_watched_held = battle.sides.iter().any(|side| {
        side.active.iter().any(|maybe| {
            maybe.is_some_and(|idx| watched(side.pokemon[idx].item.as_str()))
        })
    });
    let any_set_item = si
        .instruction_list
        .iter()
        .any(|i| matches!(i, Instruction::SetItem { .. }));
    if !any_watched_held && !any_set_item {
        return;
    }

    let mut damaged: Vec<PokemonHandle> = Vec::new();
    let mut hit_through_sub: Vec<PokemonHandle> = Vec::new();
    for inst in &si.instruction_list {
        match inst {
            Instruction::Damage { pokemon, amount } if *amount > 0 => {
                if !damaged.contains(pokemon) {
                    damaged.push(*pokemon);
                }
            }
            Instruction::SetVolatileData {
                pokemon,
                volatile_id,
                key,
                old_val,
                new_val,
            } if volatile_id.as_str() == "substitute" && key == "hp" => {
                if let (
                    Some(crate::effect::EffectValue::Int(old_hp)),
                    Some(crate::effect::EffectValue::Int(new_hp)),
                ) = (old_val, new_val)
                {
                    if new_hp < old_hp && !hit_through_sub.contains(pokemon) {
                        hit_through_sub.push(*pokemon);
                    }
                }
            }
            Instruction::RemoveVolatile { pokemon, id, .. }
                if id.as_str() == "substitute" && !hit_through_sub.contains(pokemon) =>
            {
                hit_through_sub.push(*pokemon);
            }
            _ => {}
        }
    }
    // The `damaged` loop below handles holders that took direct damage;
    // the sub-only path is for a Substitute breaking without a damage tick.
    hit_through_sub.retain(|h| !damaged.contains(h));
    if damaged.is_empty() && hit_through_sub.is_empty() {
        return;
    }
    // Air Balloon pops even when the hit is absorbed by Substitute.
    for handle in &hit_through_sub {
        let suppressed = item_is_suppressed_after(battle, si, *handle);
        if suppressed {
            continue;
        }
        let (item, last_item) = { let r = simulate_item_after(battle, si, *handle); (r.0.clone(), r.1.clone()) };
        if item.as_str() == "airballoon" {
            si.push(Instruction::consume_item(*handle, item.clone(), last_item.clone()));
        }
    }
    if damaged.is_empty() {
        return;
    }
    let move_data = cached_move_data.or_else(|| battle.dex.get_move(move_id));

    for handle in damaged {
        let (hp, maxhp, fainted) = simulate_hp_after(battle, si, handle);
        // Fast item-string filter to skip simulate_*_after clones unless the
        // holder actually holds a triggering item.
        let pre_item_str = battle.get_pokemon(handle).item.as_str();
        let sim_item_ref = simulate_item_after(battle, si, handle).0;
        let watched = |s: &str| {
            matches!(
                s,
                "airballoon"
                    | "jabocaberry"
                    | "rowapberry"
                    | "absorbbulb"
                    | "cellbattery"
                    | "luminousmoss"
                    | "snowball"
                    | "keeberry"
                    | "marangaberry"
                    | "enigmaberry"
                    | "weaknesspolicy"
                    | "ejectbutton"
                    | "redcard"
            )
        };
        if !watched(pre_item_str) && !watched(sim_item_ref.as_str()) {
            continue;
        }
        let suppressed = item_is_suppressed_after(battle, si, handle);
        let (sim_item, sim_last_item) = {
            let r = simulate_item_after(battle, si, handle);
            (r.0.clone(), r.1.clone())
        };
        // Jaboca/Rowap fire BEFORE the move's own item removal (Knock Off,
        // Corrosive Gas, Fling, gem). Use pre-hit item so those removals
        // do not eat the retaliation.
        let pre_sim_item = battle.get_pokemon(handle).item.clone();
        let pre_sim_last_item = battle.get_pokemon(handle).last_item.clone();
        let (item, last_item) = if matches!(
            pre_sim_item.as_str(),
            "jabocaberry" | "rowapberry"
        ) {
            (pre_sim_item, pre_sim_last_item)
        } else {
            (sim_item.clone(), sim_last_item.clone())
        };
        if item.as_str() == "airballoon" && !suppressed {
            si.push(Instruction::consume_item(handle, item.clone(), last_item.clone()));
            continue;
        }
        if suppressed {
            continue;
        }

        match item.as_str() {
            "jabocaberry" | "rowapberry" => {
                let Some(mv) = move_data.as_ref() else {
                    continue;
                };
                let triggers = (item.as_str() == "jabocaberry"
                    && mv.category == Category::Physical)
                    || (item.as_str() == "rowapberry" && mv.category == Category::Special);
                if !triggers {
                    continue;
                }
                let (source_hp, source_maxhp, source_fainted) =
                    simulate_hp_after(battle, si, source);
                if !source_fainted && source_hp > 0 {
                    let recoil = (source_maxhp / 8).max(1).min(source_hp);
                    si.push(Instruction::Damage {
                        pokemon: source,
                        amount: recoil,
                    });
                }
                si.push(Instruction::consume_item(handle, item.clone(), last_item.clone()));
                append_symbiosis_after_item_use(battle, si, handle, &item);
            }
            "absorbbulb" | "cellbattery" | "luminousmoss" | "snowball" | "keeberry"
            | "marangaberry" => {
                if fainted || hp == 0 {
                    continue;
                }
                let Some(mv) = move_data.as_ref() else {
                    continue;
                };
                let Some(boosts) =
                    damaging_hit_item_boost(battle, source, handle, move_id, mv, &item)
                else {
                    continue;
                };
                append_damaging_hit_item_boost(battle, si, handle, &item, last_item, &boosts);
            }
            "enigmaberry" => {
                if fainted || hp == 0 {
                    continue;
                }
                let Some(mv) = move_data.as_ref() else {
                    continue;
                };
                if mv.category == Category::Status {
                    continue;
                }
                let defender = battle.get_pokemon(handle);
                let attacker_side = 1 - handle.side;
                let Some(attacker_idx) = battle.sides[attacker_side]
                    .active
                    .first()
                    .copied()
                    .flatten()
                else {
                    continue;
                };
                let ah = PokemonHandle::new(attacker_side, attacker_idx);
                let attacker = battle.get_pokemon(ah);
                let (ability_move_type, _ate) = override_move_type(attacker, mv);
                let move_type = move_specific_type_override(
                    move_id.as_str(),
                    ability_move_type,
                    battle,
                    attacker,
                );
                let defender_types = defender.get_effective_types();
                let eff = type_effectiveness_for_attack(
                    battle,
                    attacker,
                    defender,
                    move_id,
                    move_type,
                    &defender_types,
                );
                if eff <= 1.0 {
                    continue;
                }
                let mut heal = maxhp / 4;
                if defender.ability.as_str() == "ripen" {
                    heal *= 2;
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
            "weaknesspolicy" => {
                let Some(mv) = move_data.as_ref() else {
                    continue;
                };
                if mv.category == Category::Status {
                    continue;
                }
                let (hp, _, fainted) = simulate_hp_after(battle, si, handle);
                if fainted || hp == 0 {
                    continue;
                }
                let defender = battle.get_pokemon(handle);
                let attacker = battle.get_pokemon(source);
                let (ability_move_type, _ate) = override_move_type(attacker, mv);
                let move_type = move_specific_type_override(
                    move_id.as_str(),
                    ability_move_type,
                    battle,
                    attacker,
                );
                let defender_types = defender.get_effective_types();
                let eff = type_effectiveness_for_attack(
                    battle,
                    attacker,
                    defender,
                    move_id,
                    move_type,
                    &defender_types,
                );
                if eff <= 1.0 {
                    continue;
                }
                let old = simulate_boosts_after(battle, si, handle);
                let mut delta = crate::stats::BoostsTable {
                    atk: 2,
                    spa: 2,
                    ..Default::default()
                };
                let wp_ability = defender.ability.as_str();
                if wp_ability == "contrary" {
                    delta.atk = -delta.atk;
                    delta.def = -delta.def;
                    delta.spa = -delta.spa;
                    delta.spd = -delta.spd;
                    delta.spe = -delta.spe;
                    delta.accuracy = -delta.accuracy;
                    delta.evasion = -delta.evasion;
                } else if wp_ability == "simple" {
                    delta.atk *= 2;
                    delta.def *= 2;
                    delta.spa *= 2;
                    delta.spd *= 2;
                    delta.spe *= 2;
                    delta.accuracy *= 2;
                    delta.evasion *= 2;
                }
                let mut new = old;
                let changed = new.boost_by(&delta);
                if changed {
                    si.push(Instruction::SetBoosts {
                        pokemon: handle,
                        old,
                        new,
                    });
                }
                si.push(Instruction::consume_item(handle, item.clone(), last_item.clone()));
                append_symbiosis_after_item_use(battle, si, handle, &item);
            }
            "ejectbutton" => {
                let Some(mv) = move_data.as_ref() else {
                    continue;
                };
                if mv.category == Category::Status {
                    continue;
                }
                if source == handle {
                    continue;
                }
                let (hp, _, fainted) = simulate_hp_after(battle, si, handle);
                if fainted || hp == 0 {
                    continue;
                }
                if !can_switch_to_bench(battle, handle) {
                    continue;
                }
                si.push(Instruction::consume_item(handle, item.clone(), last_item.clone()));
                force_switch_one(battle, handle, si);
            }
            "redcard" => {
                let Some(mv) = move_data.as_ref() else {
                    continue;
                };
                if mv.category == Category::Status {
                    continue;
                }
                if source == handle {
                    continue;
                }
                let (hp, _, fainted) = simulate_hp_after(battle, si, handle);
                if fainted || hp == 0 {
                    continue;
                }
                if mv.force_switch {
                    continue;
                }
                let (atk_hp, _, atk_fainted) = simulate_hp_after(battle, si, source);
                if atk_fainted || atk_hp == 0 {
                    continue;
                }
                if !can_switch_to_bench(battle, source) {
                    continue;
                }
                si.push(Instruction::consume_item(handle, item.clone(), last_item.clone()));
                append_symbiosis_after_item_use(battle, si, handle, &item);
                force_switch_one(battle, source, si);
            }
            _ => {}
        }
    }
}

fn can_switch_to_bench(battle: &Battle, holder: PokemonHandle) -> bool {
    let side = holder.side;
    let active_indices: Vec<usize> = battle.sides[side]
        .active
        .iter()
        .filter_map(|o| *o)
        .collect();
    (0..battle.sides[side].pokemon.len()).any(|pi| {
        pi != holder.index
            && !battle.sides[side].pokemon[pi].fainted
            && !active_indices.contains(&pi)
    })
}
