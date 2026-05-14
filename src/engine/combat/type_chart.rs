use super::*;

pub(crate) fn type_effectiveness_multiplier(
    battle: &Battle,
    attacking: PokemonType,
    defender_types: &[PokemonType],
) -> f32 {
    let mut mult = 1.0f32;
    for &def_type in defender_types {
        match battle.dex.type_chart.effectiveness(attacking, def_type) {
            Effectiveness::Immune => return 0.0,
            Effectiveness::Resist => mult *= 0.5,
            Effectiveness::Neutral => {}
            Effectiveness::SuperEffective => mult *= 2.0,
        }
    }
    mult
}

/// Ghost immunity to Normal/Fighting is bypassed by Scrappy/Mind's Eye on the
/// attacker, or Foresight/Odor Sleuth on the defender.
pub(crate) fn attacker_ignores_ghost_immunity(
    attacker: &Pokemon,
    defender: &Pokemon,
    attacking: PokemonType,
) -> bool {
    if !matches!(attacking, PokemonType::Normal | PokemonType::Fighting) {
        return false;
    }
    matches!(attacker.ability.as_str(), "scrappy" | "mindseye")
        || defender
            .volatiles
            .contains_key(&*ID_FORESIGHT)
        || defender
            .volatiles
            .contains_key(&*ID_ODORSLEUTH)
}

/// Miracle Eye on the defender lets Psychic moves hit Dark types.
pub(crate) fn attacker_ignores_dark_immunity(defender: &Pokemon, attacking: PokemonType) -> bool {
    if attacking != PokemonType::Psychic {
        return false;
    }
    defender
        .volatiles
        .contains_key(&*ID_MIRACLEEYE)
}

/// Type effectiveness accounting for immunity bypasses (Scrappy/Mind's Eye,
/// Foresight/Odor Sleuth, Miracle Eye) and Ground vs grounded-Flying.
pub(crate) fn type_effectiveness_for_attack(
    battle: &Battle,
    attacker: &Pokemon,
    defender: &Pokemon,
    move_id: &Id,
    attacking: PokemonType,
    defender_types: &[PokemonType],
) -> f32 {
    let mut mult = 1.0f32;
    let mut flying_press_mult = 1.0f32;
    let ignores_ghost = attacker_ignores_ghost_immunity(attacker, defender, attacking);
    let ignores_dark = attacker_ignores_dark_immunity(defender, attacking);
    for &def_type in defender_types {
        if ignores_ghost && def_type == PokemonType::Ghost {
            continue;
        }
        if ignores_dark && def_type == PokemonType::Dark {
            continue;
        }
        if attacking == PokemonType::Ground
            && def_type == PokemonType::Flying
            && grounded_for_ground_immunity(battle, defender)
        {
            continue;
        }
        match battle.dex.type_chart.effectiveness(attacking, def_type) {
            Effectiveness::Immune => return 0.0,
            Effectiveness::Resist => mult *= 0.5,
            Effectiveness::Neutral => {}
            Effectiveness::SuperEffective => mult *= 2.0,
        }

        if move_id.as_str() == "flyingpress" {
            match battle
                .dex
                .type_chart
                .effectiveness(PokemonType::Flying, def_type)
            {
                Effectiveness::Immune => return 0.0,
                Effectiveness::Resist => flying_press_mult *= 0.5,
                Effectiveness::Neutral => {}
                Effectiveness::SuperEffective => flying_press_mult *= 2.0,
            }
        }
    }
    mult * flying_press_mult
}
