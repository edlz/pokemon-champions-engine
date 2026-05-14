use crate::battle::Battle;
use crate::engine::core::ids::{
    ID_GRAVITY, ID_INGRAIN, ID_MAGNETRISE, ID_ROOST, ID_SMACKDOWN, ID_TELEKINESIS,
};
use crate::id::Id;
use crate::pokemon::PokemonHandle;
use crate::types::{PokemonType, Terrain};

pub fn is_grounded_public(battle: &Battle, target: PokemonHandle) -> bool {
    let pokemon = battle.get_pokemon(target);
    if battle.field.has_pseudo_weather(&ID_GRAVITY) {
        return true;
    }
    if pokemon.item.as_str() == "ironball" {
        return true;
    }
    if pokemon.has_volatile(&ID_SMACKDOWN)
        || pokemon.has_volatile(&ID_INGRAIN)
        || pokemon.has_volatile(&ID_ROOST)
    {
        return true;
    }
    if pokemon.types.contains(&PokemonType::Flying) {
        return false;
    }
    if pokemon.ability.as_str() == "levitate" {
        return false;
    }
    if pokemon.has_volatile(&ID_MAGNETRISE) || pokemon.has_volatile(&ID_TELEKINESIS) {
        return false;
    }
    if pokemon.item.as_str() == "airballoon" {
        return false;
    }
    true
}

pub fn can_terastallize(_battle: &Battle, _pokemon: PokemonHandle) -> Option<PokemonType> {
    None
}

pub fn can_mega_evo(battle: &Battle, pokemon: PokemonHandle) -> Option<String> {
    let pokemon_data = battle.get_pokemon(pokemon);
    let species = &pokemon_data.base_species;

    if let Some(item_data) = battle.dex.get_item(&pokemon_data.item) {
        if let Some(mega_stones) = &item_data.mega_stone {
            if let Some(mega_forme) = mega_stones.get(&species.name) {
                return Some(mega_forme.clone());
            }
        }
    }

    if let Some(other_forme) = species.other_formes.first() {
        let forme_id = Id::new(other_forme);
        if let Some(forme_data) = battle.dex.get_species(&forme_id) {
            if forme_data.is_mega {
                if let Some(required_move) = &forme_data.required_move {
                    let required_id = Id::new(required_move);
                    if pokemon_data.base_moves.contains(&required_id) {
                        return Some(forme_data.name.clone());
                    }
                }
            }
        }
    }

    None
}

pub fn effective_terrain_for(battle: &Battle, target: PokemonHandle) -> Terrain {
    battle
        .field
        .effective_terrain(is_grounded_public(battle, target))
}
