use super::*;

pub(crate) fn target_blocks_confusion(target: &Pokemon) -> bool {
    target.ability.as_str() == "owntempo"
}

pub(crate) fn move_target_blocks_confusion(battle: &Battle, target: &Pokemon) -> bool {
    target_blocks_confusion(target)
        || (battle.field.terrain == crate::types::Terrain::MistyTerrain && is_grounded(target))
}

pub(crate) fn attract_blocked_by_gender(source: &Pokemon, target: &Pokemon) -> bool {
    !matches!(
        (source.gender, target.gender),
        (crate::types::Gender::Male, crate::types::Gender::Female)
            | (crate::types::Gender::Female, crate::types::Gender::Male)
    )
}

pub(crate) fn push_confusion_volatile_if_allowed(
    battle: &Battle,
    target: PokemonHandle,
    target_pkmn: &Pokemon,
    si: &mut StateInstructions,
) {
    if move_target_blocks_confusion(battle, target_pkmn) {
        return;
    }
    if target_pkmn.has_volatile(&ID_CONFUSION)
        || simulate_volatile_present_after(battle, si, target, &ID_CONFUSION)
    {
        return;
    }
    let mut confusion = crate::effect::EffectState::new(ID_CONFUSION.clone());
    if battle.force_random_chance.is_some() {
        confusion.set("time", crate::effect::EffectValue::Int(0));
    }
    si.push(Instruction::AddVolatile {
        pokemon: target,
        id: ID_CONFUSION.clone(),
        state: confusion,
    });
}
