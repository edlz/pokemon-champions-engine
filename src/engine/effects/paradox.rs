use super::*;

pub(crate) fn stat_name_id(stat: StatName) -> &'static str {
    match stat {
        StatName::Atk => "atk",
        StatName::Def => "def",
        StatName::SpA => "spa",
        StatName::SpD => "spd",
        StatName::Spe => "spe",
        StatName::Hp => "hp",
    }
}

pub(crate) fn stat_name_from_id(id: &str) -> Option<StatName> {
    match id {
        "atk" => Some(StatName::Atk),
        "def" => Some(StatName::Def),
        "spa" => Some(StatName::SpA),
        "spd" => Some(StatName::SpD),
        "spe" => Some(StatName::Spe),
        _ => None,
    }
}

pub(crate) fn paradox_best_stat(pokemon: &Pokemon) -> StatName {
    let ordered = [
        StatName::Atk,
        StatName::Def,
        StatName::SpA,
        StatName::SpD,
        StatName::Spe,
    ];
    let mut best = StatName::Atk;
    let mut best_value = 0;
    for stat in ordered {
        let value = pokemon.get_stat(stat, false);
        if value > best_value {
            best = stat;
            best_value = value;
        }
    }
    best
}

pub(crate) fn paradox_active_volatile<'a>(
    battle: &Battle,
    handle: PokemonHandle,
    pokemon: &'a Pokemon,
) -> Option<&'a crate::effect::EffectState> {
    let ability = pokemon.ability.as_str();
    if !matches!(ability, "protosynthesis" | "quarkdrive") {
        return None;
    }
    if !pokemon_has_effective_ability(battle, handle, ability) {
        return None;
    }
    use std::sync::LazyLock;
    static ID_PROTOSYNTHESIS: LazyLock<Id> = LazyLock::new(|| Id::new("protosynthesis"));
    static ID_QUARKDRIVE: LazyLock<Id> = LazyLock::new(|| Id::new("quarkdrive"));
    let id: &Id = if ability == "protosynthesis" {
        &ID_PROTOSYNTHESIS
    } else {
        &ID_QUARKDRIVE
    };
    pokemon.get_volatile(id)
}

pub(crate) fn paradox_stat_modifier(
    battle: &Battle,
    handle: PokemonHandle,
    stat: StatName,
) -> (u64, u64) {
    let pokemon = battle.get_pokemon(handle);
    let Some(state) = paradox_active_volatile(battle, handle, pokemon) else {
        return (1, 1);
    };
    let best_stat = state
        .get("bestStat")
        .and_then(EffectValue::as_str)
        .and_then(stat_name_from_id)
        .unwrap_or_else(|| paradox_best_stat(pokemon));
    if best_stat != stat {
        return (1, 1);
    }
    if stat == StatName::Spe {
        (3, 2)
    } else {
        (5325, 4096)
    }
}

pub(crate) fn paradox_stat_modifier_for_pokemon(
    battle: &Battle,
    pokemon: &Pokemon,
    stat: StatName,
) -> (u64, u64) {
    if !matches!(pokemon.ability.as_str(), "protosynthesis" | "quarkdrive") {
        return (1, 1);
    }
    for (side_idx, side) in battle.sides.iter().enumerate() {
        for (pokemon_idx, candidate) in side.pokemon.iter().enumerate() {
            if std::ptr::eq(candidate, pokemon) {
                return paradox_stat_modifier(
                    battle,
                    PokemonHandle::new(side_idx, pokemon_idx),
                    stat,
                );
            }
        }
    }
    (1, 1)
}
