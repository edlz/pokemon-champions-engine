use super::*;

pub(crate) fn ability_blocked_by_trace(battle: &Battle, ability: &Id) -> bool {
    matches!(
        ability.as_str(),
        "" | "noability"
            | "trace"
            | "asoneglastrier"
            | "asonespectrier"
            | "battlebond"
            | "comatose"
            | "commander"
            | "disguise"
            | "embodyaspectcornerstone"
            | "embodyaspecthearthflame"
            | "embodyaspectteal"
            | "embodyaspectwellspring"
            | "flowergift"
            | "forecast"
            | "hungerswitch"
            | "iceface"
            | "illusion"
            | "imposter"
            | "multitype"
            | "neutralizinggas"
            | "poisonpuppeteer"
            | "powerconstruct"
            | "powerofalchemy"
            | "protosynthesis"
            | "quarkdrive"
            | "rkssystem"
            | "schooling"
            | "shieldsdown"
            | "stancechange"
            | "teraformzero"
            | "terashell"
            | "terashift"
            | "zenmode"
            | "zerotohero"
    ) || battle
        .dex
        .get_ability(ability)
        .is_some_and(|a| a.flags.notrace)
}

pub(crate) fn ability_blocked_by_receiver(battle: &Battle, ability: &Id) -> bool {
    matches!(ability.as_str(), "" | "noability")
        || battle
            .dex
            .get_ability(ability)
            .is_some_and(|a| a.flags.noreceiver)
}

pub(crate) fn apply_receiver_on_ally_faint(
    battle: &Battle,
    si: &mut StateInstructions,
    fainted: PokemonHandle,
) {
    if battle.game_type == crate::types::GameType::Singles {
        return;
    }

    let copied_ability = simulate_ability_after(battle, si, fainted).clone();
    if ability_blocked_by_receiver(battle, &copied_ability) {
        return;
    }

    for holder in active_holders_after(battle, si) {
        if holder.side != fainted.side || holder == fainted {
            continue;
        }
        let (hp, _, fainted_after) = simulate_hp_after(battle, si, holder);
        if fainted_after || hp == 0 {
            continue;
        }

        let holder_ability = simulate_ability_after(battle, si, holder);
        if !matches!(holder_ability.as_str(), "receiver" | "powerofalchemy") {
            continue;
        }
        if ability_suppressed_by_neutralizing_gas_after(battle, si, holder, holder_ability) {
            continue;
        }
        let holder_ability = holder_ability.clone();

        si.push(Instruction::SetAbility {
            pokemon: holder,
            old: holder_ability,
            new: copied_ability.clone(),
        });

        let mut receiver = battle.get_pokemon(holder).clone();
        receiver.ability = copied_ability.clone();
        apply_switch_in_ability(battle, holder.side, holder, &receiver, si);
        apply_boost_and_volatile_item_triggers(battle, si, None);
        apply_unburden_item_trigger(battle, si);
    }
}
