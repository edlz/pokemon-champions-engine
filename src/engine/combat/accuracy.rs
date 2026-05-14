use super::*;

pub(crate) fn modified_accuracy_percent(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_data: &MoveData,
) -> Option<u32> {
    let attacker = battle.get_pokemon(source);
    let defender = battle.get_pokemon(target);

    if move_data.accuracy.always_hits()
        || move_data.always_hit
        || (move_data.id.as_str() == "toxic" && attacker.has_type(PokemonType::Poison))
        || matches!(
            move_data.target,
            crate::types::MoveTarget::Self_ if move_data.category == Category::Status
        )
        || no_guard_accuracy_applies(attacker, defender)
        || accuracy_event_always_hits(defender, move_data)
    {
        return None;
    }

    if move_data.ohko.is_ohko() {
        let mut accuracy = match &move_data.ohko {
            crate::dex::moves::Ohko::Type(t)
                if t == "Ice" && !attacker.has_type(PokemonType::Ice) =>
            {
                20
            }
            _ => 30,
        };
        if attacker.level >= defender.level {
            accuracy += (attacker.level - defender.level) as u32;
        }
        return Some(accuracy.min(100));
    }

    let mut accuracy = move_data.accuracy.value();
    if matches!(move_data.ohko, crate::dex::moves::Ohko::Bool(false)) {
        accuracy = modify_accuracy_event(battle, source, target, move_data, accuracy);
        let mut boost = 0i8;

        if !accuracy_ignores_source_accuracy(defender, move_data) {
            boost = (boost + modified_accuracy_boost(battle, source, target)).clamp(-6, 6);
        }
        if !accuracy_ignores_target_evasion(attacker, defender, move_data) {
            let evasion = modified_evasion_boost(battle, source, target, move_data);
            boost = (boost - evasion).clamp(-6, 6);
        }

        if boost > 0 {
            accuracy = accuracy * (3 + boost as u32) / 3;
        } else if boost < 0 {
            accuracy = accuracy * 3 / (3 + (-boost as u32));
        }
    }

    Some(accuracy.min(100))
}

pub(crate) fn no_guard_accuracy_applies(attacker: &Pokemon, defender: &Pokemon) -> bool {
    attacker.ability.as_str() == "noguard" || defender.ability.as_str() == "noguard"
}

pub(crate) fn slow_start_counter_active(battle: &Battle, pokemon: &Pokemon) -> bool {
    battle.turn.saturating_sub(pokemon.active_turn_started) <= 5
}

pub(crate) fn slow_start_active_for_handle(battle: &Battle, handle: PokemonHandle) -> bool {
    pokemon_has_effective_ability(battle, handle, "slowstart")
        && slow_start_counter_active(battle, battle.get_pokemon(handle))
}

pub(crate) fn slow_start_active_for_pokemon(battle: &Battle, pokemon: &Pokemon) -> bool {
    // Fast path: this is called for every active during damage calc; skip the
    // roster scan unless the holder actually has Slow Start.
    if pokemon.ability.as_str() != "slowstart" {
        return false;
    }
    if !slow_start_counter_active(battle, pokemon) {
        return false;
    }
    for (side_idx, side) in battle.sides.iter().enumerate() {
        for (pokemon_idx, candidate) in side.pokemon.iter().enumerate() {
            if std::ptr::eq(candidate, pokemon) {
                return slow_start_active_for_handle(
                    battle,
                    PokemonHandle::new(side_idx, pokemon_idx),
                );
            }
        }
    }
    false
}

pub(crate) fn accuracy_event_always_hits(defender: &Pokemon, move_data: &MoveData) -> bool {
    defender.has_volatile(&ID_GLAIVERUSH)
        || (defender.has_volatile(&ID_MINIMIZE) && move_data.flags.minimize)
        || (defender.has_volatile(&ID_TELEKINESIS) && !move_data.ohko.is_ohko())
}

pub(crate) fn attacker_mold_breaks_defender(attacker: &Pokemon, move_data: &MoveData) -> bool {
    move_data.ignore_ability
        || matches!(
            attacker.ability.as_str(),
            "moldbreaker" | "turboblaze" | "teravolt"
        )
}

pub(crate) fn defender_breakable_ability_effective(
    attacker: &Pokemon,
    defender: &Pokemon,
    move_data: &MoveData,
) -> bool {
    !attacker_mold_breaks_defender(attacker, move_data) && !defender.ability.is_empty()
}

pub(crate) fn ally_with_ability(battle: &Battle, source: PokemonHandle, ability: &str) -> bool {
    if battle.get_pokemon(source).ability.as_str() == ability {
        return true;
    }
    battle
        .sides
        .get(source.side)
        .into_iter()
        .flat_map(|side| side.active.iter().flatten())
        .any(|&idx| {
            let pokemon = &battle.sides[source.side].pokemon[idx];
            !pokemon.fainted && pokemon.ability.as_str() == ability
        })
}

pub(crate) fn modify_accuracy_event(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_data: &MoveData,
    base_accuracy: u32,
) -> u32 {
    let attacker = battle.get_pokemon(source);
    let defender = battle.get_pokemon(target);
    let mut accuracy = base_accuracy;

    // Wonder Skin overrides the accuracy chain with a literal 50 for status moves.
    if defender_breakable_ability_effective(attacker, defender, move_data)
        && defender.ability.as_str() == "wonderskin"
        && move_data.category == Category::Status
    {
        accuracy = 50;
    }

    let mut modifier = CHAIN_MOD_IDENT;

    if battle.field.has_pseudo_weather(&ID_GRAVITY) {
        modifier = chain_mod(modifier, 6840, 4096);
    }

    if defender_breakable_ability_effective(attacker, defender, move_data) {
        match defender.ability.as_str() {
            "sandveil" if battle.is_weather(Weather::Sandstorm) => {
                modifier = chain_mod(modifier, 3277, 4096);
            }
            "snowcloak" if matches!(battle.effective_weather(), Weather::Hail | Weather::Snow) => {
                modifier = chain_mod(modifier, 3277, 4096);
            }
            "tangledfeet" if defender.has_volatile(&ID_CONFUSION) => {
                modifier = chain_mod(modifier, 1, 2);
            }
            _ => {}
        }
    }

    match attacker.ability.as_str() {
        "compoundeyes" => modifier = chain_mod(modifier, 5325, 4096),
        "hustle" if move_data.category == Category::Physical => {
            modifier = chain_mod(modifier, 3277, 4096);
        }
        _ => {}
    }

    if ally_with_ability(battle, source, "victorystar") {
        modifier = chain_mod(modifier, 4506, 4096);
    }

    match defender.item.as_str() {
        "brightpowder" | "laxincense" => modifier = chain_mod(modifier, 3686, 4096),
        _ => {}
    }

    match attacker.item.as_str() {
        "widelens" => modifier = chain_mod(modifier, 4505, 4096),
        "zoomlens" if !target_will_move_later(battle, target) => {
            modifier = chain_mod(modifier, 4915, 4096);
        }
        _ => {}
    }
    if attacker.has_volatile(&ID_MICLEBERRY) {
        modifier = chain_mod(modifier, 4915, 4096);
    }

    if modifier == CHAIN_MOD_IDENT {
        accuracy
    } else {
        apply_mod(accuracy, modifier)
    }
}

pub(crate) fn target_will_move_later(battle: &Battle, target: PokemonHandle) -> bool {
    battle.queue.list.iter().any(|action| {
        action
            .pokemon()
            .is_some_and(|handle| handle == target && !battle.get_pokemon(handle).fainted)
    })
}

pub(crate) fn accuracy_ignores_source_accuracy(defender: &Pokemon, move_data: &MoveData) -> bool {
    move_data.ignore_accuracy || defender.ability.as_str() == "unaware"
}

pub(crate) fn accuracy_ignores_target_evasion(
    attacker: &Pokemon,
    defender: &Pokemon,
    move_data: &MoveData,
) -> bool {
    move_data.ignore_evasion
        || matches!(
            attacker.ability.as_str(),
            "illuminate" | "keeneye" | "mindseye"
        )
        || attacker.ability.as_str() == "unaware"
        || defender.has_volatile(&ID_FORESIGHT)
        || defender.has_volatile(&ID_MIRACLEEYE)
}

pub(crate) fn modified_accuracy_boost(
    battle: &Battle,
    source: PokemonHandle,
    _target: PokemonHandle,
) -> i8 {
    battle.get_pokemon(source).boosts.accuracy.clamp(-6, 6)
}

pub(crate) fn modified_evasion_boost(
    battle: &Battle,
    _source: PokemonHandle,
    target: PokemonHandle,
    move_data: &MoveData,
) -> i8 {
    let mut evasion = battle.get_pokemon(target).boosts.evasion;
    if move_data.ignore_positive_evasion && evasion > 0 {
        evasion = 0;
    }
    evasion.clamp(-6, 6)
}
