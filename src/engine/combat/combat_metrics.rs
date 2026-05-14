use super::*;

pub(crate) fn apply_move_damage_bookkeeping(
    battle: &mut Battle,
    instructions: &[Instruction],
    source: PokemonHandle,
    targets: &[PokemonHandle],
    move_id: &Id,
) {
    let Some(move_data) = battle.dex.get_move(move_id) else {
        return;
    };
    let category = move_data.category;
    if !matches!(category, Category::Physical | Category::Special) {
        return;
    }

    let mut per_pokemon_damage: Vec<(PokemonHandle, u32, u32)> = Vec::new();
    for instruction in instructions {
        if let Instruction::Damage { pokemon, amount } = instruction {
            if *amount == 0 {
                continue;
            }
            if let Some((_, total, last)) = per_pokemon_damage
                .iter_mut()
                .find(|(handle, _, _)| *handle == *pokemon)
            {
                *total += *amount;
                *last = *amount;
            } else {
                per_pokemon_damage.push((*pokemon, *amount, *amount));
            }
        }
    }

    for (handle, total_damage, last_damage) in per_pokemon_damage {
        let pokemon = battle.get_pokemon_mut(handle);
        pokemon.last_damage = last_damage;
        pokemon.hurt_this_turn += total_damage;

        if !targets.contains(&handle) {
            continue;
        }

        match category {
            Category::Physical => {
                pokemon.physical_damage_this_turn = last_damage;
                if source.side != handle.side {
                    pokemon.last_physical_attacker = Some(source);
                }
            }
            Category::Special => {
                pokemon.special_damage_this_turn = last_damage;
                if source.side != handle.side {
                    pokemon.last_special_attacker = Some(source);
                }
            }
            _ => {}
        }
        if !pokemon.hurt_by_this_turn.contains(&source) {
            pokemon.hurt_by_this_turn.push(source);
        }
    }
}

fn crit_ratio_chance_from_stage(stage: i32) -> f32 {
    match stage.max(1) {
        1 => 1.0 / 24.0,
        2 => 1.0 / 8.0,
        3 => 1.0 / 2.0,
        _ => 1.0,
    }
}

pub(crate) fn crit_rate(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_id: &Id,
) -> f32 {
    crit_rate_with_move_data(battle, source, target, move_id, None)
}

pub(crate) fn crit_rate_with_move_data(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_id: &Id,
    cached_move_data: Option<&crate::dex::moves::MoveData>,
) -> f32 {
    let defender = battle.get_pokemon(target);
    let move_data = match cached_move_data.or_else(|| battle.dex.get_move(move_id)) {
        Some(m) => m,
        None => return 1.0 / 24.0,
    };
    let attacker = battle.get_pokemon(source);
    let defender_ability_effective =
        defender_breakable_ability_effective(attacker, defender, move_data);
    let ability = defender.ability.as_str();
    if defender_ability_effective && (ability == "battlearmor" || ability == "shellarmor") {
        return 0.0;
    }

    let mid = move_id.as_str();
    if matches!(
        mid,
        "stormthrow" | "frostbreath" | "zippyzap" | "surgingstrikes" | "flowertrick" | "wickedblow"
    ) {
        return 1.0;
    }

    let attacker = battle.get_pokemon(source);
    let mut stage: i32 = move_data.crit_ratio.unwrap_or(1) as i32;

    match attacker.item.as_str() {
        "scopelens" | "razorclaw" => stage += 1,
        "luckypunch" => {
            if attacker.species.name.eq_ignore_ascii_case("Chansey") {
                stage += 2;
            }
        }
        "stick" | "leek" => {
            let sp = attacker.species.name.as_str();
            if sp.eq_ignore_ascii_case("Farfetch'd")
                || sp.eq_ignore_ascii_case("Farfetch’d")
                || sp.eq_ignore_ascii_case("Sirfetch'd")
                || sp.eq_ignore_ascii_case("Sirfetch’d")
            {
                stage += 2;
            }
        }
        _ => {}
    }

    if attacker.ability.as_str() == "superluck" {
        stage += 1;
    }

    if attacker
        .volatiles
        .contains_key(&*ID_FOCUSENERGY)
    {
        stage += 2;
    }
    if attacker
        .volatiles
        .contains_key(&*ID_DRAGONCHEER)
    {
        stage += 2;
    }

    crit_ratio_chance_from_stage(stage)
}

pub(crate) fn effective_speed(pokemon: &Pokemon) -> u32 {
    let mut spe = apply_stat_stage(pokemon.stats.spe as u32, pokemon.boosts.spe);

    match pokemon.item.as_str() {
        "choicescarf" => spe = spe * 3 / 2,
        "quickpowder" if pokemon.species.name == "Ditto" => spe *= 2,
        "ironball" | "machobrace" | "powerbracer" | "powerbelt" | "powerlens" | "powerband"
        | "poweranklet" | "powerweight" => spe /= 2,
        _ => {}
    }

    if pokemon
        .volatiles
        .contains_key(&*ID_UNBURDEN)
        && pokemon.item.is_empty()
    {
        spe *= 2;
    }

    match pokemon.ability.as_str() {
        "quickfeet" if pokemon.status != crate::types::StatusCondition::None => {
            spe = spe * 3 / 2;
        }
        _ => {}
    }

    // Quick Feet (handled above) negates the paralysis cut.
    if pokemon.status == crate::types::StatusCondition::Par
        && pokemon.ability.as_str() != "quickfeet"
    {
        spe /= 2;
    }

    spe
}

pub fn effective_priority(battle: &Battle, move_id: &Id, pokemon: &Pokemon) -> i8 {
    effective_priority_with_move_data(battle, move_id, pokemon, None)
}

pub fn effective_priority_with_move_data(
    battle: &Battle,
    move_id: &Id,
    pokemon: &Pokemon,
    cached_move_data: Option<&crate::dex::moves::MoveData>,
) -> i8 {
    let move_data = match cached_move_data.or_else(|| battle.dex.get_move(move_id)) {
        Some(m) => m,
        None => return 0,
    };
    let mut prio = move_data.priority;
    match pokemon.ability.as_str() {
        "prankster" if move_data.category == crate::types::Category::Status => prio += 1,
        "galewings"
            if move_data.move_type == PokemonType::Flying && pokemon.hp == pokemon.maxhp =>
        {
            prio += 1
        }
        "triage" if move_data.flags.heal => prio += 3,
        _ => {}
    }
    if move_id.as_str() == "grassyglide"
        && battle.field.terrain == Terrain::GrassyTerrain
        && is_grounded(pokemon)
    {
        prio += 1;
    }
    prio
}

pub fn effective_speed_with_field(battle: &Battle, pokemon: &Pokemon, side_idx: usize) -> u32 {
    let mut spe = effective_speed(pokemon);

    if slow_start_active_for_pokemon(battle, pokemon) {
        spe /= 2;
    }
    let (paradox_num, paradox_den) =
        paradox_stat_modifier_for_pokemon(battle, pokemon, StatName::Spe);
    spe = ((spe as u64 * paradox_num) / paradox_den) as u32;

    if battle.sides[side_idx]
        .side_conditions
        .contains_key(&*ID_TAILWIND)
    {
        spe *= 2;
    }

    match (pokemon.ability.as_str(), battle.field.weather) {
        ("swiftswim", Weather::RainDance | Weather::PrimordialSea) => spe *= 2,
        ("chlorophyll", Weather::SunnyDay | Weather::DesolateLand) => spe *= 2,
        ("sandrush", Weather::Sandstorm) => spe *= 2,
        ("slushrush", Weather::Snow | Weather::Hail) => spe *= 2,
        ("surgesurfer", _) if battle.field.terrain == Terrain::ElectricTerrain => spe *= 2,
        _ => {}
    }

    spe
}

pub fn trick_room_applies_for_order(battle: &Battle) -> bool {
    battle
        .field
        .pseudo_weather
        .get(&ID_TRICKROOM)
        .and_then(|state| state.duration)
        // Trick Room still inverts order on its final turn; it clears during
        // end-of-turn upkeep, which runs after move execution.
        .map(|dur| dur > 0)
        .unwrap_or(false)
}
