use super::*;

pub(crate) fn zero_negative_boost_components(boosts: &mut crate::stats::BoostsTable) -> bool {
    split_negative_boost_components(boosts) != crate::stats::BoostsTable::default()
}

/// Removes the negative components from `boosts` and returns them in a fresh
/// table. Used by Mirror Armor to peel reflected drops from the remainder.
fn split_negative_boost_components(
    boosts: &mut crate::stats::BoostsTable,
) -> crate::stats::BoostsTable {
    let mut taken = crate::stats::BoostsTable::default();
    macro_rules! take_neg {
        ($field:ident) => {
            if boosts.$field < 0 {
                taken.$field = boosts.$field;
                boosts.$field = 0;
            }
        };
    }
    take_neg!(atk);
    take_neg!(def);
    take_neg!(spa);
    take_neg!(spd);
    take_neg!(spe);
    take_neg!(accuracy);
    take_neg!(evasion);
    taken
}

pub(crate) fn apply_contrary_simple(boosts: &mut crate::stats::BoostsTable, ability: &str) {
    let scale: i8 = match ability {
        "contrary" => -1,
        "simple" => 2,
        _ => return,
    };
    boosts.atk = boosts.atk.saturating_mul(scale);
    boosts.def = boosts.def.saturating_mul(scale);
    boosts.spa = boosts.spa.saturating_mul(scale);
    boosts.spd = boosts.spd.saturating_mul(scale);
    boosts.spe = boosts.spe.saturating_mul(scale);
    boosts.accuracy = boosts.accuracy.saturating_mul(scale);
    boosts.evasion = boosts.evasion.saturating_mul(scale);
}

pub(crate) fn zero_boost_components_that_would_drop_after_ability(
    boosts: &mut crate::stats::BoostsTable,
    ability: &str,
) -> bool {
    let mut adjusted = *boosts;
    apply_contrary_simple(&mut adjusted, ability);

    let mut removed = false;
    macro_rules! drop_if_neg {
        ($field:ident) => {
            if adjusted.$field < 0 {
                boosts.$field = 0;
                removed = true;
            }
        };
    }
    drop_if_neg!(atk);
    drop_if_neg!(def);
    drop_if_neg!(spa);
    drop_if_neg!(spd);
    drop_if_neg!(spe);
    drop_if_neg!(accuracy);
    drop_if_neg!(evasion);
    removed
}

pub(crate) fn simulate_ability_after<'a>(
    battle: &'a Battle,
    branch: &'a StateInstructions,
    target: PokemonHandle,
) -> &'a Id {
    let mut overridden: Option<&'a Id> = None;
    for inst in &branch.instruction_list {
        if let Instruction::SetAbility { pokemon, new, .. } = inst {
            if *pokemon == target {
                overridden = Some(new);
            }
        }
    }
    overridden.unwrap_or_else(|| &battle.get_pokemon(target).ability)
}

pub(crate) fn target_has_flower_veil_ally_after(
    battle: &Battle,
    branch: &StateInstructions,
    target: PokemonHandle,
) -> bool {
    let target_pkmn = battle.get_pokemon(target);
    if !target_pkmn
        .types.contains(&crate::types::PokemonType::Grass)
    {
        return false;
    }

    let mut found = false;
    for_each_active_after(battle, branch, |ally| {
        if found || ally.side != target.side || ally.index == target.index {
            return;
        }
        let (hp, _, fainted) = simulate_hp_after(battle, branch, ally);
        if !fainted
            && hp > 0
            && simulate_ability_after(battle, branch, ally).as_str() == "flowerveil"
        {
            found = true;
        }
    });
    found
}

pub(crate) fn emit_boost_instruction(
    battle: &Battle,
    target: PokemonHandle,
    source: PokemonHandle,
    raw_boosts: &crate::stats::BoostsTable,
    si: &mut StateInstructions,
) {
    emit_boost_instruction_with_options(battle, target, source, raw_boosts, si, true);
}

pub(crate) fn emit_boost_instruction_with_options(
    battle: &Battle,
    target: PokemonHandle,
    source: PokemonHandle,
    raw_boosts: &crate::stats::BoostsTable,
    si: &mut StateInstructions,
    allow_mirror_armor: bool,
) {
    let pkmn = battle.get_pokemon(target);
    let ability = pkmn.ability.as_str();
    let source_ignores_target_ability = source.side != target.side
        && matches!(
            battle.get_pokemon(source).ability.as_str(),
            "moldbreaker" | "turboblaze" | "teravolt"
        );
    let mut adjusted_raw = *raw_boosts;

    // Flower Veil / Mist evaluate "is this still a drop after Contrary/Simple?".
    if source != target
        && (target_has_flower_veil_ally_after(battle, si, target)
            || battle.sides[target.side]
                .side_conditions
                .contains_key(&*ID_MIST))
    {
        zero_boost_components_that_would_drop_after_ability(&mut adjusted_raw, ability);
        if adjusted_raw == crate::stats::BoostsTable::default() {
            return;
        }
    }

    // Clear Amulet runs before ability handlers; self-drops still apply.
    if source != target {
        let item = simulate_item_after(battle, si, target).0.clone();
        if item.as_str() == "clearamulet" && !item_is_suppressed_after(battle, si, target) {
            zero_negative_boost_components(&mut adjusted_raw);
            if adjusted_raw == crate::stats::BoostsTable::default() {
                return;
            }
        }
    }

    // Clear Body / White Smoke / Full Metal Body — self-drops still apply.
    // Spread-move ally hits also count as non-self for the ally's check.
    if source != target
        && (source.side != target.side && !source_ignores_target_ability
            || source.side == target.side)
        && matches!(ability, "clearbody" | "whitesmoke" | "fullmetalbody")
        && zero_negative_boost_components(&mut adjusted_raw)
            && adjusted_raw == crate::stats::BoostsTable::default() {
                return;
            }
    if source != target
        && (source.side != target.side && !source_ignores_target_ability
            || source.side == target.side)
        && ability == "hypercutter"
        && adjusted_raw.atk < 0
    {
        adjusted_raw.atk = 0;
        if adjusted_raw == crate::stats::BoostsTable::default() {
            return;
        }
    }

    if allow_mirror_armor
        && source.side != target.side
        && !source_ignores_target_ability
        && ability == "mirrorarmor"
    {
        let mut remainder = adjusted_raw;
        let reflected = split_negative_boost_components(&mut remainder);
        if reflected != crate::stats::BoostsTable::default() {
            // Re-enter boost handling so Clear Body/Amulet, Contrary/Simple,
            // and reactive abilities apply on the reflected target — but with
            // mirror-armor disabled to prevent infinite bouncing.
            emit_boost_instruction_with_options(battle, source, target, &reflected, si, false);
        }
        if remainder == crate::stats::BoostsTable::default() {
            return;
        }
        return emit_boost_instruction_inner(battle, target, source, &remainder, si);
    }

    emit_boost_instruction_inner(battle, target, source, &adjusted_raw, si);
}

fn emit_boost_instruction_inner(
    battle: &Battle,
    target: PokemonHandle,
    source: PokemonHandle,
    raw_boosts: &crate::stats::BoostsTable,
    si: &mut StateInstructions,
) {
    let pkmn = battle.get_pokemon(target);
    let ability = pkmn.ability.as_str();

    let mut adjusted = *raw_boosts;
    apply_contrary_simple(&mut adjusted, ability);

    if source.side == target.side {
        let old = simulate_boosts_after(battle, si, target);
        let mut new = old;
        if new.boost_by(&adjusted) {
            let raised_any = boost_table_increased(old, new);
            si.push(Instruction::SetBoosts {
                pokemon: target,
                old,
                new,
            });
            if raised_any && !simulate_stats_raised_this_turn_after(battle, si, target) {
                si.push(Instruction::SetStatsRaisedThisTurn {
                    pokemon: target,
                    old: battle.get_pokemon(target).stats_raised_this_turn,
                    new: true,
                });
            }
            if raised_any {
                let copied_boosts = positive_boost_delta(old, new);
                append_opportunist_copies(battle, target, copied_boosts, si);
                append_mirror_herb_copies(battle, target, copied_boosts, si);
            }
        }
        return;
    }

    let deltas = [
        crate::stats::BoostsTable {
            atk: adjusted.atk,
            ..Default::default()
        },
        crate::stats::BoostsTable {
            def: adjusted.def,
            ..Default::default()
        },
        crate::stats::BoostsTable {
            spa: adjusted.spa,
            ..Default::default()
        },
        crate::stats::BoostsTable {
            spd: adjusted.spd,
            ..Default::default()
        },
        crate::stats::BoostsTable {
            spe: adjusted.spe,
            ..Default::default()
        },
        crate::stats::BoostsTable {
            accuracy: adjusted.accuracy,
            ..Default::default()
        },
        crate::stats::BoostsTable {
            evasion: adjusted.evasion,
            ..Default::default()
        },
    ];

    for delta in deltas {
        if delta == crate::stats::BoostsTable::default() {
            continue;
        }

        let old = simulate_boosts_after(battle, si, target);
        let mut new = old;
        if !new.boost_by(&delta) {
            continue;
        }
        let raised_any = boost_table_increased(old, new);
        let lowered_any = boost_table_decreased(old, new);
        si.push(Instruction::SetBoosts {
            pokemon: target,
            old,
            new,
        });

        if raised_any && !simulate_stats_raised_this_turn_after(battle, si, target) {
            si.push(Instruction::SetStatsRaisedThisTurn {
                pokemon: target,
                old: battle.get_pokemon(target).stats_raised_this_turn,
                new: true,
            });
        }
        if raised_any {
            let copied_boosts = positive_boost_delta(old, new);
            append_opportunist_copies(battle, target, copied_boosts, si);
            append_mirror_herb_copies(battle, target, copied_boosts, si);
        }
        if !lowered_any {
            continue;
        }
        if !simulate_stats_lowered_this_turn_after(battle, si, target) {
            si.push(Instruction::SetStatsLoweredThisTurn {
                pokemon: target,
                old: battle.get_pokemon(target).stats_lowered_this_turn,
                new: true,
            });
        }

        let reactive_delta: Option<crate::stats::BoostsTable> = match ability {
            "defiant" => Some(crate::stats::BoostsTable {
                atk: 2,
                ..Default::default()
            }),
            "competitive" => Some(crate::stats::BoostsTable {
                spa: 2,
                ..Default::default()
            }),
            _ => None,
        };
        if let Some(delta) = reactive_delta {
            let old2 = new;
            let mut new2 = old2;
            if new2.boost_by(&delta) {
                let raised_any = boost_table_increased(old2, new2);
                si.push(Instruction::SetBoosts {
                    pokemon: target,
                    old: old2,
                    new: new2,
                });
                if raised_any && !simulate_stats_raised_this_turn_after(battle, si, target) {
                    si.push(Instruction::SetStatsRaisedThisTurn {
                        pokemon: target,
                        old: battle.get_pokemon(target).stats_raised_this_turn,
                        new: true,
                    });
                }
                if raised_any {
                    let copied_boosts = positive_boost_delta(old2, new2);
                    append_opportunist_copies(battle, target, copied_boosts, si);
                    append_mirror_herb_copies(battle, target, copied_boosts, si);
                }
            }
        }
    }
}

fn positive_boost_delta(
    old: crate::stats::BoostsTable,
    new: crate::stats::BoostsTable,
) -> crate::stats::BoostsTable {
    crate::stats::BoostsTable {
        atk: (new.atk - old.atk).max(0),
        def: (new.def - old.def).max(0),
        spa: (new.spa - old.spa).max(0),
        spd: (new.spd - old.spd).max(0),
        spe: (new.spe - old.spe).max(0),
        accuracy: (new.accuracy - old.accuracy).max(0),
        evasion: (new.evasion - old.evasion).max(0),
    }
}

fn append_opportunist_copies(
    battle: &Battle,
    boosted: PokemonHandle,
    copied_boosts: crate::stats::BoostsTable,
    si: &mut StateInstructions,
) {
    if copied_boosts == crate::stats::BoostsTable::default() {
        return;
    }

    for holder in active_holders_after(battle, si) {
        if holder.side == boosted.side {
            continue;
        }
        let (hp, _, fainted) = simulate_hp_after(battle, si, holder);
        if fainted || hp == 0 {
            continue;
        }
        let ability = simulate_ability_after(battle, si, holder);
        if ability.as_str() != "opportunist"
            || ability_suppressed_by_neutralizing_gas_after(battle, si, holder, ability)
        {
            continue;
        }

        let old = simulate_boosts_after(battle, si, holder);
        let mut new = old;
        if !new.boost_by(&copied_boosts) {
            continue;
        }
        let raised_any = boost_table_increased(old, new);
        si.push(Instruction::SetBoosts {
            pokemon: holder,
            old,
            new,
        });
        if raised_any && !simulate_stats_raised_this_turn_after(battle, si, holder) {
            si.push(Instruction::SetStatsRaisedThisTurn {
                pokemon: holder,
                old: battle.get_pokemon(holder).stats_raised_this_turn,
                new: true,
            });
        }
    }
}

fn append_mirror_herb_copies(
    battle: &Battle,
    boosted: PokemonHandle,
    copied_boosts: crate::stats::BoostsTable,
    si: &mut StateInstructions,
) {
    if copied_boosts == crate::stats::BoostsTable::default() {
        return;
    }

    for holder in active_holders_after(battle, si) {
        if holder.side == boosted.side {
            continue;
        }
        let (hp, _, fainted) = simulate_hp_after(battle, si, holder);
        if fainted || hp == 0 {
            continue;
        }
        let (item, last_item) = { let r = simulate_item_after(battle, si, holder); (r.0.clone(), r.1.clone()) };
        if item.as_str() != "mirrorherb" || item_is_suppressed_after(battle, si, holder) {
            continue;
        }
        let item = item.clone();
        let last_item = last_item.clone();

        let old = simulate_boosts_after(battle, si, holder);
        let mut new = old;
        // Mirror Herb is consumed even when it cannot raise stats further
        // (e.g. already at +6), so emit SetItem unconditionally below.
        let boost_changed = new.boost_by(&copied_boosts);
        if boost_changed {
            let raised_any = boost_table_increased(old, new);
            si.push(Instruction::SetBoosts {
                pokemon: holder,
                old,
                new,
            });
            if raised_any && !simulate_stats_raised_this_turn_after(battle, si, holder) {
                si.push(Instruction::SetStatsRaisedThisTurn {
                    pokemon: holder,
                    old: battle.get_pokemon(holder).stats_raised_this_turn,
                    new: true,
                });
            }
        }
        si.push(Instruction::consume_item(holder, item.clone(), last_item.clone()));
        append_symbiosis_after_item_use(battle, si, holder, &item);
    }
}

pub(crate) fn boost_table_increased(
    old: crate::stats::BoostsTable,
    new: crate::stats::BoostsTable,
) -> bool {
    new.atk > old.atk
        || new.def > old.def
        || new.spa > old.spa
        || new.spd > old.spd
        || new.spe > old.spe
        || new.accuracy > old.accuracy
        || new.evasion > old.evasion
}

pub(crate) fn boost_table_decreased(
    old: crate::stats::BoostsTable,
    new: crate::stats::BoostsTable,
) -> bool {
    new.atk < old.atk
        || new.def < old.def
        || new.spa < old.spa
        || new.spd < old.spd
        || new.spe < old.spe
        || new.accuracy < old.accuracy
        || new.evasion < old.evasion
}
