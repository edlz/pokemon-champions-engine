use super::*;

pub(crate) fn append_libero_marker_clear_on_ability_loss(
    battle: &Battle,
    si: &mut StateInstructions,
    pokemon: PokemonHandle,
    old_ability: &Id,
    new_ability: &Id,
    pending_marker_from_move_use: bool,
) {
    if !matches!(old_ability.as_str(), "protean" | "libero")
        || matches!(new_ability.as_str(), "protean" | "libero")
    {
        return;
    }
    let Some(state) = simulate_volatile_after(battle, si, pokemon, &ID_LIBERO)
        .or_else(|| pending_marker_from_move_use.then(crate::effect::EffectState::default))
    else {
        return;
    };
    si.push(Instruction::RemoveVolatile {
        pokemon,
        id: ID_LIBERO.clone(),
        state,
    });
}

pub(crate) fn append_forme_change_instructions(
    battle: &Battle,
    branch: &mut StateInstructions,
    target: PokemonHandle,
    new_species: Id,
) {
    let old_species = simulate_species_after(battle, branch, target);
    branch.push(Instruction::SetSpecies {
        pokemon: target,
        old_species,
        new_species: new_species.clone(),
    });

    if let Some(species) = battle.dex.get_species(&new_species) {
        // Tera-type override survives forme changes (e.g. Mimikyu Disguise break).
        let target_pkmn = battle.get_pokemon(target);
        let suppress_type_change = target_pkmn.terastallized.is_some();
        let old_types = simulate_types_after(battle, branch, target);
        let new_types: PokemonTypes = species.types.iter().copied().collect();
        if !suppress_type_change && old_types.as_slice() != new_types.as_slice() {
            branch.push(Instruction::SetTypes {
                pokemon: target,
                old: old_types,
                new: new_types,
            });
        }
    }
}

pub(crate) fn append_late_switch_out_cleanup(
    battle: &Battle,
    branch: &mut StateInstructions,
    source: PokemonHandle,
) {
    if !instruction_list_switches_out(&branch.instruction_list, source) {
        return;
    }

    // Tera-type override survives switches (e.g. forced out by Dragon Tail).
    let pokemon = battle.get_pokemon(source);
    if pokemon.terastallized.is_some() {
        // Skip the type reset; the libero marker is still dropped below.
    } else {
        let original_types: PokemonTypes = pokemon.species.types.iter().copied().collect();
        let post_types = simulate_types_after(battle, branch, source);
        if post_types.as_slice() != original_types.as_slice() {
            branch.push(Instruction::SetTypes {
                pokemon: source,
                old: post_types,
                new: original_types,
            });
        }
    }

    let post_volatiles = simulate_volatiles_after(battle, branch, source);
    if let Some(state) = post_volatiles.get(&ID_LIBERO) {
        branch.push(Instruction::RemoveVolatile {
            pokemon: source,
            id: ID_LIBERO.clone(),
            state: state.clone(),
        });
    }
}
