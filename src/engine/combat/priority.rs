use super::*;

pub(crate) fn ability_ignores_defensive_ability(ability: &str) -> bool {
    matches!(ability, "moldbreaker" | "turboblaze" | "teravolt")
}

pub(crate) fn is_priority_blocking_ability(ability: &str) -> bool {
    matches!(ability, "armortail" | "queenlymajesty" | "dazzling")
}

pub(crate) fn target_kind_avoids_opposing_priority_block(target: crate::types::MoveTarget) -> bool {
    matches!(
        target,
        crate::types::MoveTarget::Self_
            | crate::types::MoveTarget::Allies
            | crate::types::MoveTarget::AllyTeam
            | crate::types::MoveTarget::AllySide
            | crate::types::MoveTarget::All
            | crate::types::MoveTarget::FoeSide
    )
}

pub(crate) fn target_side_has_priority_blocking_ally(
    battle: &Battle,
    target: PokemonHandle,
    mold_break: bool,
) -> bool {
    if mold_break || battle.game_type == crate::types::GameType::Singles {
        return false;
    }

    battle.sides[target.side]
        .active
        .iter()
        .filter_map(|active| *active)
        .filter(|&idx| idx != target.index)
        .any(|idx| {
            let ally = &battle.sides[target.side].pokemon[idx];
            !ally.fainted && is_priority_blocking_ability(ally.ability.as_str())
        })
}

pub(crate) fn move_blocked_by_priority_protection(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_id: &Id,
    move_data: &MoveData,
) -> bool {
    if source.side == target.side || target_kind_avoids_opposing_priority_block(move_data.target) {
        return false;
    }

    let effective_prio = crate::engine::combat::combat_metrics::effective_priority_with_move_data(
        battle,
        move_id,
        battle.get_pokemon(source),
        Some(move_data),
    );
    if effective_prio <= 0 {
        return false;
    }

    let attacker_ability = battle.get_pokemon(source).ability.as_str();
    let mold_break = ability_ignores_defensive_ability(attacker_ability);
    let defender = battle.get_pokemon(target);
    let blocked_by_ability = !mold_break && is_priority_blocking_ability(defender.ability.as_str());
    let blocked_by_ally = target_side_has_priority_blocking_ally(battle, target, mold_break);
    let blocked_by_terrain = battle.field.terrain == crate::types::Terrain::PsychicTerrain
        && is_grounded(battle.get_pokemon(target));
    let blocked_by_quick_guard = battle.sides[target.side].has_side_condition(&ID_QUICKGUARD);

    blocked_by_ability || blocked_by_ally || blocked_by_terrain || blocked_by_quick_guard
}
