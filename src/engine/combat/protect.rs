use super::*;

pub(crate) fn active_protective_volatiles(
    pokemon: &Pokemon,
) -> Vec<(Id, crate::effect::EffectState)> {
    // Max Guard's bypass list (Feint, G-Max One Blow, etc.) is enforced in
    // the move-block path; including it here lets standard protect machinery
    // short-circuit damaging moves.
    static PROTECT_IDS: std::sync::LazyLock<Vec<Id>> = std::sync::LazyLock::new(|| {
        [
            "protect",
            "detect",
            "spikyshield",
            "banefulbunker",
            "kingsshield",
            "obstruct",
            "silktrap",
            "burningbulwark",
            "maxguard",
        ]
        .iter()
        .map(|name| Id::new(name))
        .collect()
    });

    PROTECT_IDS
        .iter()
        .filter_map(|id| {
            pokemon
                .volatiles
                .get(id)
                .cloned()
                .map(|state| (id.clone(), state))
        })
        .collect()
}

pub(crate) fn append_break_protection_effects(
    battle: &Battle,
    target: PokemonHandle,
    si: &mut StateInstructions,
) {
    for (id, _) in active_protective_volatiles(battle.get_pokemon(target)) {
        push_remove_volatile_if_present(battle, si, target, id);
    }

    push_remove_volatile_if_present(battle, si, target, ID_STALL.clone());

    static SIDE_PROTECT_IDS: std::sync::LazyLock<[Id; 4]> = std::sync::LazyLock::new(|| {
        [
            Id::new("wideguard"),
            Id::new("quickguard"),
            Id::new("craftyshield"),
            Id::new("matblock"),
        ]
    });
    for id in SIDE_PROTECT_IDS.iter() {
        if let Some(state) = simulate_side_condition_after(battle, si, target.side, id) {
            si.push(Instruction::SetSideCondition {
                side: target.side,
                id: id.clone(),
                old: Some(state),
                new: None,
            });
        }
    }
}
