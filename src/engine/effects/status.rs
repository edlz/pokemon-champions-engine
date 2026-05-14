use super::*;

pub(crate) fn parse_status(s: &str) -> Option<crate::types::StatusCondition> {
    use crate::types::StatusCondition;
    Some(match s {
        "brn" => StatusCondition::Brn,
        "par" => StatusCondition::Par,
        "frz" => StatusCondition::Frz,
        "slp" => StatusCondition::Slp,
        "psn" => StatusCondition::Psn,
        "tox" => StatusCondition::Tox,
        _ => return None,
    })
}

pub(crate) fn status_tag(status: StatusCondition) -> &'static str {
    match status {
        StatusCondition::Brn => "brn",
        StatusCondition::Par => "par",
        StatusCondition::Frz => "frz",
        StatusCondition::Slp => "slp",
        StatusCondition::Psn => "psn",
        StatusCondition::Tox => "tox",
        StatusCondition::None | StatusCondition::Fnt => "",
    }
}

/// Encodes turn counters consumed elsewhere:
///   * slp: `time = 2` — decremented in `onBeforeMove`.
///   * tox: `stage = 0` — residual increments first, then damages `maxhp/16 * stage`.
pub(crate) fn fresh_status_state(tag: &str) -> crate::effect::EffectState {
    let mut state = crate::effect::EffectState::new(Id::new(tag));
    match tag {
        "slp" => {
            state
                .data_mut()
                .insert("time".to_string(), crate::effect::EffectValue::Int(2));
        }
        "tox" => {
            state
                .data_mut()
                .insert("stage".to_string(), crate::effect::EffectValue::Int(0));
        }
        _ => {}
    }
    state
}

pub(crate) fn rest_sleep_status_state() -> crate::effect::EffectState {
    let mut state = fresh_status_state("slp");
    state
        .data_mut()
        .insert("time".to_string(), crate::effect::EffectValue::Int(3));
    state
}

pub(crate) fn status_target_immune(
    target: &Pokemon,
    status: crate::types::StatusCondition,
    move_type: PokemonType,
) -> bool {
    status_target_immune_full(target, status, move_type, Weather::None, false, false)
}

/// Asks "would this target be immune if they weren't already statused?" —
/// skips the existing-status early return.
pub(crate) fn status_target_immune_ignoring_existing_status(
    target: &Pokemon,
    status: crate::types::StatusCondition,
    move_type: PokemonType,
) -> bool {
    status_target_immune_full_inner(
        target, status, move_type, Weather::None, false, false, true,
    )
}

pub(crate) fn status_target_immune_with_weather(
    target: &Pokemon,
    status: crate::types::StatusCondition,
    move_type: PokemonType,
    weather: Weather,
) -> bool {
    status_target_immune_full(target, status, move_type, weather, false, false)
}

pub(crate) fn status_blocked_by_terrain(
    battle: &Battle,
    target_handle: PokemonHandle,
    status: crate::types::StatusCondition,
) -> bool {
    status_blocked_by_terrain_at(battle, target_handle, status, battle.field.terrain)
}

pub(crate) fn status_blocked_by_terrain_at(
    battle: &Battle,
    target_handle: PokemonHandle,
    status: crate::types::StatusCondition,
    terrain: Terrain,
) -> bool {
    use crate::types::StatusCondition;
    if !is_grounded(battle.get_pokemon(target_handle)) {
        return false;
    }
    match terrain {
        Terrain::ElectricTerrain => status == StatusCondition::Slp,
        Terrain::MistyTerrain => status != StatusCondition::None,
        _ => false,
    }
}

/// `source_has_corrosion` bypasses Poison/Steel type immunity for Psn/Tox.
/// `source_bypasses_target_ability` (Mold Breaker family) disables ability
/// blocks like Purifying Salt / Leaf Guard.
pub(crate) fn status_target_immune_full(
    target: &Pokemon,
    status: crate::types::StatusCondition,
    move_type: PokemonType,
    weather: Weather,
    source_has_corrosion: bool,
    source_bypasses_target_ability: bool,
) -> bool {
    status_target_immune_full_inner(
        target,
        status,
        move_type,
        weather,
        source_has_corrosion,
        source_bypasses_target_ability,
        false,
    )
}

fn status_target_immune_full_inner(
    target: &Pokemon,
    status: crate::types::StatusCondition,
    move_type: PokemonType,
    weather: Weather,
    source_has_corrosion: bool,
    source_bypasses_target_ability: bool,
    ignore_existing_status: bool,
) -> bool {
    use crate::types::StatusCondition;
    if !ignore_existing_status && target.status != StatusCondition::None {
        return true;
    }
    let mold_break_active = source_bypasses_target_ability;
    if target.ability.as_str() == "purifyingsalt" && !mold_break_active {
        return true;
    }
    if target.ability.as_str() == "leafguard"
        && matches!(weather, Weather::SunnyDay | Weather::DesolateLand)
        && !mold_break_active
    {
        return true;
    }
    if target.ability.as_str() == "shieldsdown"
        && target.species.id.as_str() == "miniormeteor"
        && !target.transformed
        && !mold_break_active
    {
        return true;
    }
    if target.ability.as_str() == "comatose" && !mold_break_active {
        return true;
    }
    match status {
        StatusCondition::Brn => {
            target.types.contains(&PokemonType::Fire)
                || matches!(target.ability.as_str(), "waterveil" | "waterbubble")
        }
        StatusCondition::Frz => {
            target.types.contains(&PokemonType::Ice)
                || matches!(weather, Weather::SunnyDay | Weather::DesolateLand)
                || target.ability.as_str() == "magmaarmor"
                || (move_type == PokemonType::Ice && target.ability.as_str() == "magmaarmor")
        }
        StatusCondition::Par => {
            target.types.contains(&PokemonType::Electric)
                || target.ability.as_str() == "limber"
        }
        StatusCondition::Psn | StatusCondition::Tox => {
            // Corrosion only bypasses type immunity, not Immunity/Pastel Veil.
            (!source_has_corrosion
                && target
                    .types
                    .iter()
                    .any(|&t| t == PokemonType::Poison || t == PokemonType::Steel))
                || matches!(target.ability.as_str(), "immunity" | "pastelveil")
        }
        StatusCondition::Slp => {
            matches!(
                target.ability.as_str(),
                "insomnia" | "vitalspirit" | "sweetveil" | "comatose"
            )
        }
        _ => false,
    }
}

pub(crate) fn status_blocked_by_ally_abilities(
    battle: &Battle,
    target_handle: PokemonHandle,
    source_handle: PokemonHandle,
    status: crate::types::StatusCondition,
) -> bool {
    let target = battle.get_pokemon(target_handle);
    // The target's own slot must be included: Flower Veil is self-protective.
    for maybe_idx in &battle.sides[target_handle.side].active {
        let Some(idx) = maybe_idx else {
            continue;
        };
        let ally_handle = PokemonHandle::new(target_handle.side, *idx);
        let ally = &battle.sides[target_handle.side].pokemon[*idx];
        if ally.fainted || ally.hp == 0 {
            continue;
        }

        if ally.ability.as_str() == "flowerveil"
            && source_handle != target_handle
            && target.types.contains(&PokemonType::Grass)
        {
            return true;
        }

        if ally_handle == target_handle {
            // Sweet Veil / Pastel Veil don't self-protect, unlike Flower Veil.
            continue;
        }

        if ally.ability.as_str() == "sweetveil" && status == crate::types::StatusCondition::Slp {
            return true;
        }

        if ally.ability.as_str() == "pastelveil"
            && matches!(
                status,
                crate::types::StatusCondition::Psn | crate::types::StatusCondition::Tox
            )
        {
            return true;
        }
    }

    false
}

pub(crate) fn status_blocked_by_ally_abilities_after(
    battle: &Battle,
    si: &StateInstructions,
    target_handle: PokemonHandle,
    source_handle: PokemonHandle,
    status: crate::types::StatusCondition,
) -> bool {
    let target = battle.get_pokemon(target_handle);
    // The target's own slot must be included: Flower Veil is self-protective.
    for maybe_idx in &battle.sides[target_handle.side].active {
        let Some(idx) = maybe_idx else {
            continue;
        };
        let ally_handle = PokemonHandle::new(target_handle.side, *idx);
        let (ally_hp, _, ally_fainted) = simulate_hp_after(battle, si, ally_handle);
        if ally_fainted || ally_hp == 0 {
            continue;
        }
        let ally = &battle.sides[target_handle.side].pokemon[*idx];

        if ally.ability.as_str() == "flowerveil"
            && source_handle != target_handle
            && target.types.contains(&PokemonType::Grass)
        {
            return true;
        }

        if ally_handle == target_handle {
            continue;
        }

        if ally.ability.as_str() == "sweetveil" && status == crate::types::StatusCondition::Slp {
            return true;
        }

        if ally.ability.as_str() == "pastelveil"
            && matches!(
                status,
                crate::types::StatusCondition::Psn | crate::types::StatusCondition::Tox
            )
        {
            return true;
        }
    }

    false
}

pub(crate) fn volatile_blocked_by_ally_abilities(
    battle: &Battle,
    target_handle: PokemonHandle,
    volatile_id: &Id,
) -> bool {
    if !matches!(
        volatile_id.as_str(),
        "attract" | "disable" | "encore" | "healblock" | "taunt" | "torment"
    ) {
        return false;
    }

    battle.sides[target_handle.side]
        .active
        .iter()
        .filter_map(|maybe_idx| *maybe_idx)
        .any(|idx| {
            let ally = &battle.sides[target_handle.side].pokemon[idx];
            !ally.fainted && ally.hp > 0 && ally.ability.as_str() == "aromaveil"
        })
}

pub(crate) fn powder_move_blocked_on_target(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_data: &crate::dex::moves::MoveData,
) -> bool {
    if !move_data.flags.powder || source == target {
        return false;
    }
    let target_pkmn = battle.get_pokemon(target);
    target_pkmn.has_type(PokemonType::Grass)
        || target_pkmn.ability.as_str() == "overcoat"
        || target_pkmn.item.as_str() == "safetygoggles"
}
