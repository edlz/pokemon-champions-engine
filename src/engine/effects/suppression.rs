use super::*;

pub(crate) fn effective_weather_after(battle: &Battle, branch: &StateInstructions) -> Weather {
    let weather = simulate_weather_kind_after(battle, branch);
    if weather == Weather::None {
        return Weather::None;
    }

    let mut suppressed = false;
    for_each_active_after(battle, branch, |handle| {
        if suppressed {
            return;
        }
        let (hp, _, fainted) = simulate_hp_after(battle, branch, handle);
        if fainted || hp == 0 {
            return;
        }

        if simulate_volatile_present_after(battle, branch, handle, &ID_GASTROACID) {
            return;
        }

        let ability = simulate_ability_after(battle, branch, handle);
        if ability_suppressed_by_neutralizing_gas_after(battle, branch, handle, ability) {
            return;
        }

        // Hardcoded weather-suppressing abilities to skip the dex lookup.
        if matches!(ability.as_str(), "airlock" | "cloudnine") {
            suppressed = true;
        }
    });

    if suppressed {
        Weather::None
    } else {
        weather
    }
}

pub(crate) fn item_is_suppressed_after(
    battle: &Battle,
    branch: &StateInstructions,
    handle: PokemonHandle,
) -> bool {
    let pokemon = battle.get_pokemon(handle);
    if pokemon.ability.as_str() == "klutz" {
        return true;
    }
    // Fast path: skip instruction-list walks unless Embargo/Magic Room is
    // either already active or pending in `branch`.
    let pre_embargo = pokemon.has_volatile(&ID_EMBARGO);
    let pre_magicroom = battle.field.pseudo_weather.contains_key(&*ID_MAGICROOM);
    if !pre_embargo && !pre_magicroom {
        let mut branch_could_suppress = false;
        for inst in &branch.instruction_list {
            match inst {
                Instruction::AddVolatile { pokemon: p, id, .. }
                    if *p == handle && id == &*ID_EMBARGO =>
                {
                    branch_could_suppress = true;
                    break;
                }
                Instruction::SetPseudoWeather { id, new, .. }
                    if id == &*ID_MAGICROOM && new.is_some() =>
                {
                    branch_could_suppress = true;
                    break;
                }
                _ => {}
            }
        }
        if !branch_could_suppress {
            return false;
        }
    }
    simulate_volatile_present_after(battle, branch, handle, &ID_EMBARGO)
        || simulate_pseudo_weather_present_after(battle, branch, &ID_MAGICROOM)
}

pub(crate) fn ability_suppressed_by_neutralizing_gas_after(
    battle: &Battle,
    branch: &StateInstructions,
    handle: PokemonHandle,
    ability: &Id,
) -> bool {
    if ability.is_empty() || ability.as_str() == "neutralizinggas" {
        return false;
    }
    if ability_has_cantsuppress(ability.as_str()) {
        return false;
    }
    // Fast path: skip simulate_*_after walks and the abilityshield probe
    // unless Neutralizing Gas is on the field, or `branch` could install/
    // restore one (SetAbility / SetActiveSlot / KO of the current holder).
    let mut current_unnerve_holder: Option<PokemonHandle> = None;
    'outer: for (side_idx, side) in battle.sides.iter().enumerate() {
        for slot in &side.active {
            let Some(idx) = slot else { continue };
            let pkmn = &side.pokemon[*idx];
            if pkmn.fainted || pkmn.hp == 0 {
                continue;
            }
            if pkmn.ability.as_str() == "neutralizinggas" {
                current_unnerve_holder = Some(PokemonHandle::new(side_idx, *idx));
                break 'outer;
            }
        }
    }
    let mut branch_could_install_ng = false;
    for inst in &branch.instruction_list {
        match inst {
            Instruction::SetAbility { .. } | Instruction::SetActiveSlot { .. } => {
                branch_could_install_ng = true;
                break;
            }
            Instruction::SetFainted {
                pokemon,
                new_fainted: true,
                ..
            } if Some(*pokemon) == current_unnerve_holder => {
                branch_could_install_ng = true;
                break;
            }
            Instruction::Damage { pokemon, .. } if Some(*pokemon) == current_unnerve_holder => {
                branch_could_install_ng = true;
                break;
            }
            _ => {}
        }
    }
    if current_unnerve_holder.is_none() && !branch_could_install_ng {
        return false;
    }
    if simulate_item_after(battle, branch, handle).0.as_str() == "abilityshield" {
        return false;
    }

    // Inline the active scan to avoid an active_holders_after Vec allocation
    // on the per-damage-roll path.
    let any_slot_change = branch
        .instruction_list
        .iter()
        .any(|i| matches!(i, Instruction::SetActiveSlot { .. }));
    if !any_slot_change {
        for (side_idx, side) in battle.sides.iter().enumerate() {
            for slot in &side.active {
                let Some(idx) = slot else {
                    continue;
                };
                let active = PokemonHandle::new(side_idx, *idx);
                if active == handle {
                    continue;
                }
                let (hp, _, fainted) = simulate_hp_after(battle, branch, active);
                if hp > 0
                    && !fainted
                    && simulate_ability_after(battle, branch, active).as_str()
                        == "neutralizinggas"
                    && !simulate_volatile_present_after(battle, branch, active, &ID_GASTROACID)
                {
                    return true;
                }
            }
        }
        return false;
    }

    active_holders_after(battle, branch)
        .into_iter()
        .any(|active| {
            if active == handle {
                return false;
            }
            let (hp, _, fainted) = simulate_hp_after(battle, branch, active);
            hp > 0
                && !fainted
                && simulate_ability_after(battle, branch, active).as_str() == "neutralizinggas"
                && !simulate_volatile_present_after(battle, branch, active, &ID_GASTROACID)
        })
}

pub(crate) fn effective_weather_for_current_move_user(
    battle: &Battle,
    source: PokemonHandle,
) -> Weather {
    let attacker = battle.get_pokemon(source);
    effective_weather_for_pokemon(battle, attacker)
}

pub(crate) fn effective_weather_for_pokemon(battle: &Battle, attacker: &Pokemon) -> Weather {
    let mut weather = battle.effective_weather();
    if attacker.item.as_str() == "utilityumbrella"
        && matches!(
            weather,
            Weather::SunnyDay | Weather::RainDance | Weather::DesolateLand | Weather::PrimordialSea
        )
    {
        weather = Weather::None;
    }

    if attacker.ability.as_str() == "megasol"
        && !matches!(weather, Weather::SunnyDay | Weather::DesolateLand)
    {
        return Weather::SunnyDay;
    }

    weather
}

pub(crate) fn item_is_suppressed_now(battle: &Battle, handle: PokemonHandle) -> bool {
    let pokemon = battle.get_pokemon(handle);
    pokemon.ability.as_str() == "klutz"
        || pokemon.has_volatile(&ID_EMBARGO)
        || battle.field.has_pseudo_weather(&ID_MAGICROOM)
}

/// Hardcoded `cantsuppress` list to skip a dex HashMap lookup per hit.
fn ability_has_cantsuppress(ability: &str) -> bool {
    matches!(
        ability,
        "asoneglastrier"
            | "asonespectrier"
            | "battlebond"
            | "comatose"
            | "disguise"
            | "gulpmissile"
            | "iceface"
            | "lingeringaroma"
            | "multitype"
            | "mummy"
            | "neutralizinggas"
            | "powerconstruct"
            | "rkssystem"
            | "schooling"
            | "shieldsdown"
            | "stancechange"
            | "terashift"
            | "zenmode"
            | "zerotohero"
    )
}

pub(crate) fn ability_is_suppressed_now(
    battle: &Battle,
    handle: PokemonHandle,
    ability: &Id,
) -> bool {
    if ability.is_empty() {
        return false;
    }
    let pokemon = battle.get_pokemon(handle);
    if pokemon.item.as_str() == "abilityshield" && !item_is_suppressed_now(battle, handle) {
        return false;
    }
    if ability_has_cantsuppress(ability.as_str()) {
        return false;
    }
    if pokemon.has_volatile(&ID_GASTROACID) {
        return true;
    }
    if ability.as_str() == "neutralizinggas" {
        return false;
    }

    // Inline scan to skip an active_holders_after Vec on the per-hit path.
    for (side_idx, side) in battle.sides.iter().enumerate() {
        for slot in &side.active {
            let Some(idx) = slot else {
                continue;
            };
            if side_idx == handle.side && *idx == handle.index {
                continue;
            }
            let holder = &side.pokemon[*idx];
            if holder.hp > 0
                && !holder.fainted
                && holder.ability.as_str() == "neutralizinggas"
                && !holder.has_volatile(&ID_GASTROACID)
            {
                return true;
            }
        }
    }
    false
}

pub(crate) fn pokemon_has_effective_ability(
    battle: &Battle,
    handle: PokemonHandle,
    ability: &str,
) -> bool {
    let pokemon = battle.get_pokemon(handle);
    if pokemon.hp == 0 || pokemon.fainted {
        return false;
    }
    if pokemon.ability.as_str() != ability {
        return false;
    }
    // Reuse pokemon.ability as &Id instead of allocating a fresh Id.
    !ability_is_suppressed_now(battle, handle, &pokemon.ability)
}

pub(crate) fn active_effective_ability_exists(battle: &Battle, ability: &str) -> bool {
    // Inline scan to skip an active_holders_after Vec on the per-damage-roll
    // path (Beads/Sword/Tablets/Vessel of Ruin).
    for (side_idx, side) in battle.sides.iter().enumerate() {
        for slot in &side.active {
            let Some(idx) = slot else {
                continue;
            };
            let handle = PokemonHandle::new(side_idx, *idx);
            if pokemon_has_effective_ability(battle, handle, ability) {
                return true;
            }
        }
    }
    false
}

fn ability_is_unnerve(ability: &str) -> bool {
    matches!(
        ability,
        "unnerve"
            | "asonechillingneigh"
            | "asoneglastrier"
            | "asonegrimneigh"
            | "asonespectrier"
    )
}

/// True if the opposing side has an Unnerve (or As One) holder, blocking
/// berry consumption for `side_idx`.
pub(crate) fn opponent_has_unnerve(battle: &Battle, side_idx: usize) -> bool {
    let other = 1 - side_idx;
    for maybe in &battle.sides[other].active {
        let Some(idx) = maybe else {
            continue;
        };
        let pkmn = &battle.sides[other].pokemon[*idx];
        if pkmn.fainted || pkmn.hp == 0 {
            continue;
        }
        if ability_is_unnerve(pkmn.ability.as_str()) {
            return true;
        }
    }
    false
}

pub(crate) fn opponent_has_unnerve_after(
    battle: &Battle,
    si: &StateInstructions,
    side_idx: usize,
) -> bool {
    let other = 1 - side_idx;
    // Fast path: skip simulate_*_after walks unless Unnerve is present, or
    // `si` mutates an opposing ability/slot/holder.
    let mut current_unnerve_holder: Option<PokemonHandle> = None;
    for maybe in &battle.sides[other].active {
        let Some(idx) = maybe else { continue };
        let pkmn = &battle.sides[other].pokemon[*idx];
        if pkmn.fainted || pkmn.hp == 0 {
            continue;
        }
        if ability_is_unnerve(pkmn.ability.as_str()) {
            current_unnerve_holder = Some(PokemonHandle::new(other, *idx));
            break;
        }
    }
    let mut branch_touches_other_ability_or_slot = false;
    for inst in &si.instruction_list {
        match inst {
            Instruction::SetAbility { pokemon, .. } if pokemon.side == other => {
                branch_touches_other_ability_or_slot = true;
                break;
            }
            Instruction::SetActiveSlot { side, .. } if *side == other => {
                branch_touches_other_ability_or_slot = true;
                break;
            }
            // Fainting the current holder removes Unnerve.
            Instruction::SetFainted {
                pokemon,
                new_fainted: true,
                ..
            } if Some(*pokemon) == current_unnerve_holder => {
                branch_touches_other_ability_or_slot = true;
                break;
            }
            Instruction::Damage { pokemon, .. }
                if Some(*pokemon) == current_unnerve_holder =>
            {
                branch_touches_other_ability_or_slot = true;
                break;
            }
            _ => {}
        }
    }
    if !branch_touches_other_ability_or_slot {
        return current_unnerve_holder.is_some();
    }
    let any_slot_change = si.instruction_list.iter().any(|i| {
        matches!(
            i,
            Instruction::SetActiveSlot { side, .. } if *side == other
        )
    });
    if !any_slot_change {
        for maybe in &battle.sides[other].active {
            let Some(idx) = maybe else {
                continue;
            };
            let handle = PokemonHandle::new(other, *idx);
            let (hp, _, fainted) = simulate_hp_after(battle, si, handle);
            if fainted || hp == 0 {
                continue;
            }
            if ability_is_unnerve(simulate_ability_after(battle, si, handle).as_str()) {
                return true;
            }
        }
        return false;
    }

    let mut active = battle.sides[other].active.clone();
    for inst in &si.instruction_list {
        if let Instruction::SetActiveSlot {
            side, slot, new, ..
        } = inst
        {
            if *side == other && *slot < active.len() {
                active[*slot] = *new;
            }
        }
    }
    for maybe in active {
        let Some(idx) = maybe else {
            continue;
        };
        let handle = PokemonHandle::new(other, idx);
        let (hp, _, fainted) = simulate_hp_after(battle, si, handle);
        if fainted || hp == 0 {
            continue;
        }
        if ability_is_unnerve(simulate_ability_after(battle, si, handle).as_str()) {
            return true;
        }
    }
    false
}
