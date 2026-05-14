use super::*;

/// Grounded check used by terrain and Ground-move modifiers.
pub(crate) fn is_grounded(pokemon: &Pokemon) -> bool {
    if pokemon.item.as_str() == "ironball" {
        return true;
    }
    if pokemon.types.contains(&PokemonType::Flying) {
        return false;
    }
    if pokemon.ability.as_str() == "levitate" {
        return false;
    }
    if pokemon.item.as_str() == "airballoon" {
        return false;
    }
    if pokemon
        .volatiles
        .contains_key(&*ID_MAGNETRISE)
    {
        return false;
    }
    if pokemon
        .volatiles
        .contains_key(&*ID_TELEKINESIS)
    {
        return false;
    }
    if pokemon.has_volatile(&ID_FLY)
        || pokemon.has_volatile(&ID_DIG)
        || pokemon.has_volatile(&ID_DIVE)
        || pokemon.has_volatile(&ID_BOUNCE)
        || pokemon.has_volatile(&ID_PHANTOMFORCE)
        || pokemon.has_volatile(&ID_SHADOWFORCE)
    {
        return false;
    }
    true
}

pub(crate) fn grounded_for_ground_immunity(battle: &Battle, pokemon: &Pokemon) -> bool {
    battle.field.has_pseudo_weather(&ID_GRAVITY)
        || pokemon.item.as_str() == "ironball"
        || pokemon.has_volatile(&ID_INGRAIN)
        || pokemon.has_volatile(&ID_SMACKDOWN)
}

pub(crate) fn smack_down_volatile_applies(battle: &Battle, pokemon: &Pokemon) -> bool {
    let airborne_state = pokemon.types.contains(&PokemonType::Flying)
        || pokemon.ability.as_str() == "levitate"
        || pokemon.has_volatile(&ID_FLY)
        || pokemon
            .volatiles
            .contains_key(&*ID_BOUNCE)
        || pokemon
            .volatiles
            .contains_key(&*ID_MAGNETRISE)
        || pokemon
            .volatiles
            .contains_key(&*ID_TELEKINESIS);
    if !airborne_state {
        return false;
    }
    pokemon.item.as_str() != "ironball"
        && !pokemon.has_volatile(&ID_INGRAIN)
        && !battle.field.has_pseudo_weather(&ID_GRAVITY)
}
