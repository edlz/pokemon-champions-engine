use super::*;
use crate::types::MoveTarget;

/// Resolve `(MoveTarget, target_loc)` into the affected handles.
/// `target_loc` is signed: negative = opposing slot (-1 = A, -2 = B),
/// positive = own-side slot. Caller filters fainted and applies redirection.
pub fn resolve_targets(
    battle: &Battle,
    source: PokemonHandle,
    move_target: MoveTarget,
    target_loc: i8,
) -> Vec<PokemonHandle> {
    let src_side = source.side;
    let opp_side = 1 - src_side;
    let own_active: Vec<PokemonHandle> = battle.sides[src_side]
        .active
        .iter()
        
        .filter_map(|idx| idx.map(|i| PokemonHandle::new(src_side, i)))
        .collect();
    let all_active: Vec<PokemonHandle> = battle
        .sides
        .iter()
        .enumerate()
        .flat_map(|(side_idx, side)| {
            side.active
                .iter()
                .filter_map(move |idx| idx.map(|i| PokemonHandle::new(side_idx, i)))
        })
        .collect();
    let foe_slots: Vec<PokemonHandle> = battle.sides[opp_side]
        .active
        .iter()
        
        .filter_map(|idx| idx.map(|i| PokemonHandle::new(opp_side, i)))
        .collect();
    let live_foes: Vec<PokemonHandle> = foe_slots
        .iter()
        .copied()
        .filter(|h| {
            let p = battle.get_pokemon(*h);
            !p.fainted && p.hp > 0
        })
        .collect();

    match move_target {
        MoveTarget::Self_ | MoveTarget::AllyTeam | MoveTarget::AllySide => vec![source],
        MoveTarget::Normal
        | MoveTarget::AdjacentFoe
        | MoveTarget::Any
        | MoveTarget::RandomNormal => {
            let slot = (target_loc.abs().saturating_sub(1)) as usize;
            foe_slots
                .get(slot)
                .copied()
                .filter(|h| {
                    let p = battle.get_pokemon(*h);
                    !p.fainted && p.hp > 0
                })
                .or_else(|| live_foes.first().copied())
                .map(|h| vec![h])
                .unwrap_or_default()
        }
        MoveTarget::AdjacentAlly => {
            let own_idx = battle.sides[src_side]
                .current_slot(source.index)
                .unwrap_or(0);
            let other_slot = if own_idx == 0 { 1 } else { 0 };
            battle.sides[src_side]
                .active
                .get(other_slot)
                .copied()
                .flatten()
                .map(|i| vec![PokemonHandle::new(src_side, i)])
                .unwrap_or_default()
        }
        MoveTarget::AdjacentAllyOrSelf => {
            if target_loc == 0 {
                vec![source]
            } else {
                let own_idx = battle.sides[src_side]
                    .current_slot(source.index)
                    .unwrap_or(0);
                let other_slot = if own_idx == 0 { 1 } else { 0 };
                battle.sides[src_side]
                    .active
                    .get(other_slot)
                    .copied()
                    .flatten()
                    .map(|i| vec![PokemonHandle::new(src_side, i)])
                    .unwrap_or_else(|| vec![source])
            }
        }
        MoveTarget::AllAdjacentFoes => live_foes,
        MoveTarget::Allies => own_active,
        MoveTarget::AllAdjacent => {
            let adjacent_ally = battle.sides[src_side]
                .active
                .iter()
                .filter_map(|active| *active)
                .find(|&idx| idx != source.index)
                .map(|idx| PokemonHandle::new(src_side, idx))
                .filter(|handle| {
                    let p = battle.get_pokemon(*handle);
                    !p.fainted && p.hp > 0
                });
            adjacent_ally.into_iter().chain(live_foes).collect()
        }
        MoveTarget::FoeSide => live_foes,
        MoveTarget::All | MoveTarget::Scripted => all_active
            .into_iter()
            .filter(|handle| *handle != source)
            .filter(|handle| {
                let p = battle.get_pokemon(*handle);
                !p.fainted && p.hp > 0
            })
            .collect(),
    }
}

pub(crate) fn resolve_scripted_targets_for_move(
    battle: &Battle,
    source: PokemonHandle,
    move_id: &Id,
    target_loc: i8,
) -> Option<Vec<PokemonHandle>> {
    let scripted_target = {
        let pokemon = battle.get_pokemon(source);
        match move_id.as_str() {
            "mirrorcoat" => pokemon.last_special_attacker,
            "counter" => pokemon.last_physical_attacker,
            "metalburst" | "comeuppance" => pokemon
                .hurt_by_this_turn
                .iter()
                .rev()
                .copied()
                .find(|handle| handle.side != source.side)
                .or(pokemon.last_physical_attacker)
                .or(pokemon.last_special_attacker),
            _ => return None,
        }
    };

    let scripted_target_is_live = |target: PokemonHandle| {
        target.side < battle.sides.len()
            && target.index < battle.sides[target.side].pokemon.len()
            && !battle.sides[target.side].pokemon[target.index].fainted
            && battle.sides[target.side].pokemon[target.index].hp > 0
            && battle.sides[target.side].pokemon[target.index].is_active
    };

    Some(
        scripted_target
            .filter(|target| scripted_target_is_live(*target))
            .map(|target| vec![target])
            .unwrap_or_else(|| resolve_targets(battle, source, MoveTarget::Normal, target_loc)),
    )
}

pub(crate) fn canonical_singles_move_target(
    battle: &Battle,
    source: PokemonHandle,
    opponent: PokemonHandle,
    move_id: &Id,
) -> PokemonHandle {
    if move_targets_self_for_source(battle, source, move_id) {
        return source;
    }

    battle
        .dex
        .get_move(move_id)
        .map(|move_data| match move_data.target {
            MoveTarget::Self_
            | MoveTarget::Allies
            | MoveTarget::AllyTeam
            | MoveTarget::AllySide => source,
            _ => opponent,
        })
        .unwrap_or(opponent)
}

pub(crate) fn move_targets_self_for_source(
    battle: &Battle,
    source: PokemonHandle,
    move_id: &Id,
) -> bool {
    move_id.as_str() == "curse"
        && !battle
            .get_pokemon(source)
            .types.contains(&PokemonType::Ghost)
}

fn target_is_live_and_active(battle: &Battle, target: PokemonHandle) -> bool {
    target.side < battle.sides.len()
        && target.index < battle.sides[target.side].pokemon.len()
        && battle.sides[target.side]
            .current_slot(target.index)
            .is_some()
        && !battle.sides[target.side].pokemon[target.index].fainted
        && battle.sides[target.side].pokemon[target.index].hp > 0
}

fn move_requires_live_target(move_data: &MoveData) -> bool {
    !matches!(
        move_data.target,
        MoveTarget::Self_
            | MoveTarget::AllySide
            | MoveTarget::AllyTeam
            | MoveTarget::FoeSide
            | MoveTarget::All
            | MoveTarget::Scripted
    )
}

fn move_has_no_live_target(battle: &Battle, target: PokemonHandle, move_data: &MoveData) -> bool {
    move_requires_live_target(move_data) && !target_is_live_and_active(battle, target)
}

pub(crate) fn move_lacks_required_target(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_data: &MoveData,
) -> bool {
    if matches!(move_data.target, MoveTarget::AdjacentAlly) {
        return !battle.sides[source.side]
            .active
            .iter()
            .filter_map(|active| *active)
            .any(|idx| {
                idx != source.index
                    && target_is_live_and_active(battle, PokemonHandle::new(source.side, idx))
            });
    }

    move_has_no_live_target(battle, target, move_data)
}
