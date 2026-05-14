use super::*;

pub(crate) fn push_self_damage_instruction(
    battle: &Battle,
    si: &mut StateInstructions,
    pokemon: PokemonHandle,
    raw_amount: u32,
) {
    let old_boosts = simulate_boosts_after(battle, si, pokemon);
    push_self_damage_instruction_with_old_boosts(battle, si, pokemon, raw_amount, old_boosts);
}

pub(crate) fn push_self_damage_instruction_with_old_boosts(
    battle: &Battle,
    si: &mut StateInstructions,
    pokemon: PokemonHandle,
    raw_amount: u32,
    old_boosts: BoostsTable,
) {
    let (hp, _, fainted) = simulate_hp_after(battle, si, pokemon);
    if fainted || hp == 0 {
        return;
    }

    let amount = raw_amount.min(hp);
    if amount == 0 {
        return;
    }

    si.push(Instruction::Damage { pokemon, amount });
    if amount >= hp {
        si.push(Instruction::faint(
            pokemon,
            battle.sides[pokemon.side].current_slot(pokemon.index),
            old_boosts,
        ));
    }
}

pub(crate) fn push_capped_heal_if_alive(
    battle: &Battle,
    si: &mut StateInstructions,
    pokemon: PokemonHandle,
    raw_amount: u32,
) {
    if raw_amount == 0 {
        return;
    }

    let p = battle.get_pokemon(pokemon);
    let (hp, _, fainted) = simulate_hp_after(battle, si, pokemon);
    if fainted || hp == 0 {
        return;
    }

    let amount = raw_amount.min(p.maxhp.saturating_sub(hp));
    if amount > 0 {
        si.push(Instruction::Heal { pokemon, amount });
    }
}
