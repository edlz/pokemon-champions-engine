use super::*;

pub(crate) fn defender_ability_grants_immunity(
    battle: &Battle,
    defender: &Pokemon,
    move_type: PokemonType,
) -> bool {
    match defender.ability.as_str() {
        "flashfire" => move_type == PokemonType::Fire,
        "lightningrod" | "motordrive" | "voltabsorb" => move_type == PokemonType::Electric,
        "stormdrain" | "waterabsorb" | "dryskin" => move_type == PokemonType::Water,
        "sapsipper" => move_type == PokemonType::Grass,
        "wellbakedbody" => move_type == PokemonType::Fire,
        "eartheater" => move_type == PokemonType::Ground,
        "levitate" => {
            move_type == PokemonType::Ground && !grounded_for_ground_immunity(battle, defender)
        }
        _ => false,
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum AbsorbReaction {
    BoostAtk,
    BoostSpa,
    BoostSpe,
    HealQuarter,
    FlashFire,
    BoostDef2,
    WindRider,
}

pub(crate) fn absorb_ability_reaction(
    defender: &Pokemon,
    move_type: PokemonType,
) -> Option<AbsorbReaction> {
    match defender.ability.as_str() {
        "stormdrain" => (move_type == PokemonType::Water).then_some(AbsorbReaction::BoostSpa),
        "lightningrod" => (move_type == PokemonType::Electric).then_some(AbsorbReaction::BoostSpa),
        "waterabsorb" | "dryskin" => {
            (move_type == PokemonType::Water).then_some(AbsorbReaction::HealQuarter)
        }
        "voltabsorb" => (move_type == PokemonType::Electric).then_some(AbsorbReaction::HealQuarter),
        "flashfire" => (move_type == PokemonType::Fire).then_some(AbsorbReaction::FlashFire),
        "sapsipper" => (move_type == PokemonType::Grass).then_some(AbsorbReaction::BoostAtk),
        "motordrive" => (move_type == PokemonType::Electric).then_some(AbsorbReaction::BoostSpe),
        "wellbakedbody" => (move_type == PokemonType::Fire).then_some(AbsorbReaction::BoostDef2),
        "eartheater" => (move_type == PokemonType::Ground).then_some(AbsorbReaction::HealQuarter),
        _ => None,
    }
}

pub(crate) fn apply_absorb_reaction(
    battle: &Battle,
    holder: PokemonHandle,
    reaction: AbsorbReaction,
    si: &mut StateInstructions,
) {
    let pkmn = battle.get_pokemon(holder);
    match reaction {
        AbsorbReaction::BoostAtk
        | AbsorbReaction::BoostSpa
        | AbsorbReaction::BoostSpe
        | AbsorbReaction::WindRider
        | AbsorbReaction::BoostDef2 => {
            let delta = match reaction {
                AbsorbReaction::BoostAtk | AbsorbReaction::WindRider => crate::stats::BoostsTable {
                    atk: 1,
                    ..Default::default()
                },
                AbsorbReaction::BoostSpa => crate::stats::BoostsTable {
                    spa: 1,
                    ..Default::default()
                },
                AbsorbReaction::BoostSpe => crate::stats::BoostsTable {
                    spe: 1,
                    ..Default::default()
                },
                AbsorbReaction::BoostDef2 => crate::stats::BoostsTable {
                    def: 2,
                    ..Default::default()
                },
                _ => crate::stats::BoostsTable::default(),
            };
            emit_boost_instruction(battle, holder, holder, &delta, si);
        }
        AbsorbReaction::HealQuarter => {
            let heal_amount = (pkmn.maxhp / 4).max(1);
            let cap = pkmn.maxhp.saturating_sub(pkmn.hp);
            let actual = heal_amount.min(cap);
            if actual > 0 {
                si.push(Instruction::Heal {
                    pokemon: holder,
                    amount: actual,
                });
            }
        }
        AbsorbReaction::FlashFire => {
            if !pkmn.has_volatile(&ID_FLASHFIRE) {
                let state = crate::effect::EffectState::new(ID_FLASHFIRE.clone());
                si.push(Instruction::AddVolatile {
                    pokemon: holder,
                    id: ID_FLASHFIRE.clone(),
                    state,
                });
            }
        }
    }
}

/// Attacker ability stat multiplier on Atk/SpA. Returns (num, den).
pub(crate) fn attacker_ability_stat_modifier(
    battle: &Battle,
    source: PokemonHandle,
    attacker: &Pokemon,
    move_data: &crate::dex::moves::MoveData,
    move_type: PokemonType,
    weather: Weather,
    terrain: crate::types::Terrain,
) -> (u64, u64) {
    let ability = attacker.ability.as_str();
    // Fast path: skip the Neutralizing Gas probe unless the ability is in
    // a modifier arm. This is called per damage roll.
    if !matches!(
        ability,
        "plus"
            | "minus"
            | "hugepower"
            | "purepower"
            | "gorillatactics"
            | "guts"
            | "toxicboost"
            | "flareboost"
            | "slowstart"
            | "defeatist"
            | "hustle"
            | "steelworker"
            | "dragonsmaw"
            | "transistor"
            | "rockypayload"
            | "waterbubble"
            | "orichalcumpulse"
            | "hadronengine"
            | "torrent"
            | "blaze"
            | "overgrow"
            | "swarm"
    ) {
        return (1, 1);
    }
    if !pokemon_has_effective_ability(battle, source, ability) {
        return (1, 1);
    }
    let phys = move_data.category == Category::Physical;
    let spec = move_data.category == Category::Special;
    let in_pinch = attacker.hp * 3 <= attacker.maxhp;

    match ability {
        "plus" | "minus" if spec => {
            let allied_plus_minus = battle.sides[source.side]
                .active
                .iter()
                .filter_map(|active| *active)
                .filter(|&index| index != source.index)
                .any(|index| {
                    let ally_handle = PokemonHandle::new(source.side, index);
                    let ally = battle.get_pokemon(ally_handle);
                    !ally.fainted
                        && ally.hp > 0
                        && matches!(ally.ability.as_str(), "plus" | "minus")
                        && pokemon_has_effective_ability(battle, ally_handle, ally.ability.as_str())
                });
            if allied_plus_minus {
                (3, 2)
            } else {
                (1, 1)
            }
        }
        "hugepower" | "purepower" if phys => (2, 1),
        "gorillatactics" if phys => (3, 2),
        "guts" if phys && attacker.status != crate::types::StatusCondition::None => (3, 2),
        "toxicboost"
            if phys
                && matches!(
                    attacker.status,
                    crate::types::StatusCondition::Psn | crate::types::StatusCondition::Tox
                ) =>
        {
            (3, 2)
        }
        "flareboost" if spec && attacker.status == crate::types::StatusCondition::Brn => (3, 2),
        "slowstart" if phys && slow_start_active_for_handle(battle, source) => (1, 2),
        "defeatist" if attacker.hp * 2 <= attacker.maxhp => (1, 2),
        "hustle" if phys => (3, 2),
        "steelworker" if move_type == PokemonType::Steel => (3, 2),
        "dragonsmaw" if move_type == PokemonType::Dragon => (3, 2),
        "transistor" if move_type == PokemonType::Electric => (5325, 4096),
        "rockypayload" if move_type == PokemonType::Rock => (3, 2),
        "waterbubble" if move_type == PokemonType::Water => (2, 1),
        "orichalcumpulse"
            if phys && matches!(weather, Weather::SunnyDay | Weather::DesolateLand) =>
        {
            (5461, 4096)
        }
        "hadronengine" if spec && terrain == crate::types::Terrain::ElectricTerrain => (5461, 4096),
        "torrent" if in_pinch && move_type == PokemonType::Water => (3, 2),
        "blaze" if in_pinch && move_type == PokemonType::Fire => (3, 2),
        "overgrow" if in_pinch && move_type == PokemonType::Grass => (3, 2),
        "swarm" if in_pinch && move_type == PokemonType::Bug => (3, 2),
        _ => (1, 1),
    }
}

/// Defender ability multiplier applied to the attacker's Atk/SpA.
pub(crate) fn defender_source_stat_modifier(
    defender: &Pokemon,
    _move_data: &crate::dex::moves::MoveData,
    move_type: PokemonType,
) -> (u64, u64) {
    let ability = defender.ability.as_str();
    match ability {
        "thickfat" if matches!(move_type, PokemonType::Fire | PokemonType::Ice) => (1, 2),
        "heatproof" if move_type == PokemonType::Fire => (1, 2),
        "purifyingsalt" if move_type == PokemonType::Ghost => (1, 2),
        "waterbubble" if move_type == PokemonType::Fire => (1, 2),
        _ => (1, 1),
    }
}

pub(crate) fn defender_def_stat_modifier(
    defender: &Pokemon,
    defensive_stat: StatName,
    battle: &crate::battle::Battle,
) -> (u64, u64) {
    let ability = defender.ability.as_str();
    let def = defensive_stat == StatName::Def;
    match ability {
        "furcoat" if def => (2, 1),
        "marvelscale" if def && defender.status != crate::types::StatusCondition::None => (3, 2),
        "grasspelt" if def && battle.field.terrain == crate::types::Terrain::GrassyTerrain => {
            (3, 2)
        }
        _ => (1, 1),
    }
}

pub(crate) fn analytic_boost_applies(battle: &Battle, source: PokemonHandle) -> bool {
    battle.sides.iter().enumerate().all(|(side_idx, side)| {
        side.active.iter().filter_map(|slot| *slot).all(|idx| {
            let handle = PokemonHandle::new(side_idx, idx);
            if handle == source {
                return true;
            }
            let pokemon = &side.pokemon[idx];
            pokemon.move_this_turn_result.is_some()
        })
    })
}

pub(crate) fn attacker_ability_bp_modifier(
    battle: &Battle,
    source: PokemonHandle,
    attacker: &Pokemon,
    defender: &Pokemon,
    move_data: &crate::dex::moves::MoveData,
    move_type: PokemonType,
    weather: Weather,
) -> (u64, u64) {
    let ability = attacker.ability.as_str();
    // Fast path: skip the Neutralizing Gas probe unless the ability is in a
    // BP-modifier arm.
    if !matches!(
        ability,
        "rivalry"
            | "technician"
            | "ironfist"
            | "strongjaw"
            | "megalauncher"
            | "sharpness"
            | "toughclaws"
            | "punkrock"
            | "reckless"
            | "analytic"
            | "supremeoverlord"
            | "sheerforce"
            | "sandforce"
            | "steelyspirit"
    ) {
        return (1, 1);
    }
    if !pokemon_has_effective_ability(battle, source, ability) {
        return (1, 1);
    }
    let flags = &move_data.flags;
    match ability {
        "rivalry"
            if attacker.gender != crate::types::Gender::Genderless
                && defender.gender != crate::types::Gender::Genderless =>
        {
            if attacker.gender == defender.gender {
                (5, 4)
            } else {
                (3, 4)
            }
        }
        "technician" if move_data.base_power <= 60 => (3, 2),
        "ironfist" if flags.punch => (4915, 4096),
        "strongjaw" if flags.bite => (3, 2),
        "megalauncher" if flags.pulse => (3, 2),
        "sharpness" if flags.slicing => (3, 2),
        "toughclaws" if flags.contact => (5325, 4096),
        "punkrock" if flags.sound => (5325, 4096),
        "reckless" if move_data.recoil.is_some() => (4915, 4096),
        "analytic" if analytic_boost_applies(battle, source) => (5325, 4096),
        "supremeoverlord" => {
            let fainted_allies = attacker
                .volatiles
                .get(&*ID_SUPREMEOVERLORD)
                .and_then(|state| state.get_int("fallen"))
                .map(|fallen| fallen.clamp(0, 5) as usize)
                .unwrap_or_else(|| {
                    battle.sides[source.side]
                        .pokemon
                        .iter()
                        .enumerate()
                        .filter(|(idx, pokemon)| *idx != source.index && pokemon.fainted)
                        .count()
                        .min(5)
                });
            match fainted_allies {
                0 => (1, 1),
                1 => (4506, 4096),
                2 => (4915, 4096),
                3 => (5325, 4096),
                4 => (5734, 4096),
                _ => (6144, 4096),
            }
        }
        "sheerforce"
            if move_data.has_sheer_force_boost
                || move_data.secondary.is_some()
                || move_data.secondaries.is_some() =>
        {
            (5325, 4096)
        }
        "sandforce"
            if matches!(weather, Weather::Sandstorm)
                && matches!(
                    move_type,
                    PokemonType::Rock | PokemonType::Ground | PokemonType::Steel
                ) =>
        {
            (5325, 4096)
        }
        "steelyspirit" if move_type == PokemonType::Steel => (3, 2),
        _ => (1, 1),
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SpreadAuraState {
    fairy_aura: bool,
    dark_aura: bool,
    aura_break: bool,
}

pub(crate) fn collect_spread_aura_state(battle: &Battle) -> SpreadAuraState {
    let mut state = SpreadAuraState::default();
    for side in &battle.sides {
        for active_idx in side.active.iter().flatten() {
            let pokemon = &side.pokemon[*active_idx];
            if pokemon.fainted || pokemon.hp == 0 {
                continue;
            }
            match pokemon.ability.as_str() {
                "fairyaura" => state.fairy_aura = true,
                "darkaura" => state.dark_aura = true,
                "aurabreak" => state.aura_break = true,
                _ => {}
            }
        }
    }
    state
}

pub(crate) fn global_aura_bp_modifier(
    battle: &Battle,
    move_type: PokemonType,
    spread_aura_state: Option<SpreadAuraState>,
) -> (u64, u64) {
    let state = spread_aura_state.unwrap_or_else(|| collect_spread_aura_state(battle));
    let has_aura = match move_type {
        PokemonType::Dark => state.dark_aura,
        PokemonType::Fairy => state.fairy_aura,
        _ => return (1, 1),
    };
    if !has_aura {
        return (1, 1);
    }
    if state.aura_break {
        (3072, 4096)
    } else {
        (5448, 4096)
    }
}

pub(crate) fn defender_ability_bp_modifier(
    defender: &Pokemon,
    move_type: PokemonType,
) -> (u64, u64) {
    let ability = defender.ability.as_str();
    match ability {
        "dryskin" if move_type == PokemonType::Fire => (5120, 4096),
        _ => (1, 1),
    }
}

/// Final-damage modifier from attacker ability. Type-boost, pinch, and
/// Flash Fire abilities are stat modifiers applied earlier.
pub(crate) fn attacker_ability_damage_modifier(
    battle: &Battle,
    source: PokemonHandle,
    attacker: &Pokemon,
    _move_data: &crate::dex::moves::MoveData,
    _move_type: PokemonType,
    is_se: bool,
    is_resist: bool,
    _weather: Weather,
) -> (u64, u64) {
    let ability = attacker.ability.as_str();
    let candidate = (ability == "tintedlens" && is_resist)
        || (ability == "neuroforce" && is_se);
    if !candidate {
        return (1, 1);
    }
    if !pokemon_has_effective_ability(battle, source, ability) {
        return (1, 1);
    }
    if ability == "tintedlens" {
        (2, 1)
    } else {
        (5120, 4096)
    }
}

/// Final-damage modifier from defender ability. Stat-based abilities (Fur
/// Coat, Marvel Scale, Thick Fat, etc.) are stat modifiers handled elsewhere.
pub(crate) fn defender_ability_damage_modifier(
    defender: &Pokemon,
    move_data: &crate::dex::moves::MoveData,
    move_type: PokemonType,
    is_se: bool,
    defender_hp: u32,
) -> (u64, u64) {
    let ability = defender.ability.as_str();
    let cat = move_data.category;
    let flags = &move_data.flags;

    if is_se && matches!(ability, "filter" | "solidrock" | "prismarmor") {
        return (3, 4);
    }

    if defender_hp == defender.maxhp && matches!(ability, "multiscale" | "shadowshield") {
        return (1, 2);
    }

    // Tera Shell halves all non-status moves at full HP (unlike Multiscale,
    // which has additional restrictions).
    if defender_hp == defender.maxhp
        && ability == "terashell"
        && cat != Category::Status
    {
        return (1, 2);
    }

    if ability == "icescales" && cat == Category::Special {
        return (1, 2);
    }

    if ability == "fluffy" {
        if flags.contact && move_type != PokemonType::Fire {
            return (1, 2);
        }
        if !flags.contact && move_type == PokemonType::Fire {
            return (2, 1);
        }
    }

    if ability == "punkrock" && flags.sound {
        return (1, 2);
    }

    (1, 1)
}
