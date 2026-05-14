use super::*;
use crate::engine::effects::item_triggers::apply_start_update_items;

pub(crate) fn encore_forced_move_out_of_pp_after_branch(
    pokemon: &Pokemon,
    handle: PokemonHandle,
    encore_state: &crate::effect::EffectState,
    si: &StateInstructions,
) -> bool {
    let Some(forced_move) = encore_state
        .get("move")
        .and_then(crate::effect::EffectValue::as_str)
    else {
        return true;
    };
    let Some((move_index, slot)) = pokemon
        .move_slots
        .iter()
        .enumerate()
        .find(|(_, slot)| slot.id.as_str() == forced_move)
    else {
        return true;
    };
    let mut pp = slot.pp;
    for inst in &si.instruction_list {
        if let Instruction::DeductPP {
            pokemon,
            move_index: deducted_index,
            amount,
        } = inst
        {
            if *pokemon == handle && *deducted_index == move_index {
                pp = pp.saturating_sub(*amount as u32);
            }
        }
    }
    pp == 0
}

pub(crate) fn apply_once_per_battle_start_boost(
    battle: &Battle,
    target: PokemonHandle,
    flag: AbilityStartFlag,
    boosts: &BoostsTable,
    si: &mut StateInstructions,
) {
    let pokemon = battle.get_pokemon(target);
    let used = match flag {
        AbilityStartFlag::IntrepidSword => pokemon.intrepid_sword_boosted,
        AbilityStartFlag::DauntlessShield => pokemon.dauntless_shield_boosted,
    };
    if used {
        return;
    }

    si.push(Instruction::SetAbilityStartFlag {
        pokemon: target,
        flag,
        old: false,
        new: true,
    });
    emit_boost_instruction(battle, target, target, boosts, si);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SelfSwitchTransfer {
    None,
    BatonPass,
    ShedTail,
}

/// Baton Pass transfers boosts and copyable volatiles; Shed Tail
/// transfers only the freshly-created Substitute.
pub(crate) fn self_switch_transfer_mode(
    ss: &Option<crate::dex::moves::SelfSwitch>,
) -> SelfSwitchTransfer {
    match ss {
        Some(crate::dex::moves::SelfSwitch::Kind(k)) if k == "copyvolatile" => {
            SelfSwitchTransfer::BatonPass
        }
        Some(crate::dex::moves::SelfSwitch::Kind(k)) if k == "shedtail" => {
            SelfSwitchTransfer::ShedTail
        }
        _ => SelfSwitchTransfer::None,
    }
}

/// First alive non-active brought pokemon, or `None`. Deterministic by
/// party index.
pub(crate) fn pick_replacement_reserve(battle: &Battle, side_idx: usize) -> Option<usize> {
    let side = &battle.sides[side_idx];
    let active_set: Vec<usize> = side.active.iter().filter_map(|a| *a).collect();
    (0..side.pokemon.len()).find(|&pi| {
        side.pokemon[pi].brought && !side.pokemon[pi].fainted && !active_set.contains(&pi)
    })
}

/// False if blocked by Suction Cups, Guard Dog, Ingrain, a Dynamax /
/// Commander volatile, or no alive reserve.
pub(crate) fn can_force_switch_target(battle: &Battle, target: PokemonHandle) -> bool {
    let t = battle.get_pokemon(target);
    if t.fainted || t.hp == 0 {
        return false;
    }
    if matches!(t.ability.as_str(), "suctioncups" | "guarddog") {
        return false;
    }
    if t.has_volatile(&ID_INGRAIN)
        || t.has_volatile(&Id::new("dynamax"))
        || t.has_volatile(&ID_COMMANDED)
        || t.has_volatile(&ID_COMMANDING)
    {
        return false;
    }
    pick_replacement_reserve(battle, target.side).is_some()
}

/// Blocked only when no alive reserve exists.
pub(crate) fn can_self_switch(battle: &Battle, source: PokemonHandle) -> bool {
    let s = battle.get_pokemon(source);
    if s.fainted || s.hp == 0 {
        return false;
    }
    pick_replacement_reserve(battle, source.side).is_some()
}

/// Caller must check `can_force_switch_target`/`can_self_switch` first.
pub(crate) fn force_switch_one(battle: &Battle, target: PokemonHandle, si: &mut StateInstructions) {
    force_switch_one_inner(battle, target, si, SelfSwitchTransfer::None, None);
}

pub(crate) fn force_switch_one_baton_pass(
    battle: &Battle,
    target: PokemonHandle,
    si: &mut StateInstructions,
) {
    force_switch_one_inner(battle, target, si, SelfSwitchTransfer::BatonPass, None);
}

pub(crate) fn force_switch_one_shed_tail(
    battle: &Battle,
    target: PokemonHandle,
    si: &mut StateInstructions,
) {
    force_switch_one_inner(battle, target, si, SelfSwitchTransfer::ShedTail, None);
}

pub(crate) fn force_switch_one_with_triggering_move(
    battle: &Battle,
    target: PokemonHandle,
    si: &mut StateInstructions,
    triggering_move_id: Option<&Id>,
) {
    force_switch_one_inner(
        battle,
        target,
        si,
        SelfSwitchTransfer::None,
        triggering_move_id,
    );
}

pub(crate) fn force_switch_one_baton_pass_with_triggering_move(
    battle: &Battle,
    target: PokemonHandle,
    si: &mut StateInstructions,
    triggering_move_id: Option<&Id>,
) {
    force_switch_one_inner(
        battle,
        target,
        si,
        SelfSwitchTransfer::BatonPass,
        triggering_move_id,
    );
}

pub(crate) fn force_switch_one_shed_tail_with_triggering_move(
    battle: &Battle,
    target: PokemonHandle,
    si: &mut StateInstructions,
    triggering_move_id: Option<&Id>,
) {
    force_switch_one_inner(
        battle,
        target,
        si,
        SelfSwitchTransfer::ShedTail,
        triggering_move_id,
    );
}

/// Clears outgoing volatiles, resets boosts, swaps actives, and applies
/// hazards in canonical order (rocks → spikes → toxic spikes → web).
pub fn generate_switch_instructions(
    battle: &Battle,
    switching_side: usize,
    current_slot: usize,
    incoming_party_idx: usize,
    si: &mut StateInstructions,
) {
    generate_switch_instructions_inner(
        battle,
        switching_side,
        current_slot,
        incoming_party_idx,
        si,
        SelfSwitchTransfer::None,
        true,
        None,
    );
}

/// Skips switch-in ability triggers so the caller can defer firing
/// until all replacements are in place.
pub fn generate_switch_instructions_no_ability(
    battle: &Battle,
    switching_side: usize,
    current_slot: usize,
    incoming_party_idx: usize,
    si: &mut StateInstructions,
) {
    generate_switch_instructions_inner(
        battle,
        switching_side,
        current_slot,
        incoming_party_idx,
        si,
        SelfSwitchTransfer::None,
        false,
        None,
    );
}

fn force_switch_one_inner(
    battle: &Battle,
    target: PokemonHandle,
    si: &mut StateInstructions,
    transfer: SelfSwitchTransfer,
    triggering_move_id: Option<&Id>,
) {
    let side_idx = target.side;
    let replacement = match pick_replacement_reserve(battle, side_idx) {
        Some(r) => r,
        None => return,
    };
    let slot = battle.sides[side_idx]
        .current_slot(target.index)
        .unwrap_or(0);
    generate_switch_instructions_inner(
        battle,
        side_idx,
        slot,
        replacement,
        si,
        transfer,
        true,
        triggering_move_id,
    );
}

/// Rewrites stats/speed/species against `new_species`. HP is untouched.
fn apply_switch_out_forme_change(
    battle: &Battle,
    out_handle: PokemonHandle,
    out_pkmn: &Pokemon,
    new_species: Id,
    si: &mut StateInstructions,
) {
    if let Some(species) = battle.dex.get_species(&new_species) {
        let new_stats = if battle.use_vanilla_stats {
            crate::stats::calc_all_stats_vanilla(
                &species.base_stats,
                &out_pkmn.set.evs,
                &out_pkmn.set.ivs,
                out_pkmn.set.nature,
                battle.vanilla_level,
            )
        } else {
            crate::stats::calc_all_stats(
                &species.base_stats,
                &out_pkmn.set.evs,
                out_pkmn.set.nature,
                false,
            )
        };
        let mut updated = out_pkmn.stats;
        updated.atk = new_stats.atk;
        updated.def = new_stats.def;
        updated.spa = new_stats.spa;
        updated.spd = new_stats.spd;
        updated.spe = new_stats.spe;
        if updated != out_pkmn.stats {
            si.push(Instruction::SetStats {
                pokemon: out_handle,
                old: out_pkmn.stats,
                new: updated,
            });
            if updated.spe != out_pkmn.stats.spe {
                si.push(Instruction::SetSpeed {
                    pokemon: out_handle,
                    old: out_pkmn.speed,
                    new: updated.spe as u32,
                });
            }
        }
    }
    si.push(Instruction::SetSpecies {
        pokemon: out_handle,
        old_species: out_pkmn.species.id.clone(),
        new_species,
    });
}

/// Called BEFORE volatiles/boosts are cleared.
pub fn apply_switch_out_ability(
    battle: &Battle,
    out_handle: PokemonHandle,
    out_pkmn: &Pokemon,
    si: &mut StateInstructions,
) {
    let restored_ability = switch_out_restored_ability(out_pkmn);
    let (current_hp, maxhp, current_fainted) = simulate_hp_after(battle, si, out_handle);
    let current_ability = simulate_ability_after(battle, si, out_handle).clone();
    if current_hp > 0 && !current_fainted {
        apply_strong_weather_ability_end(battle, out_handle, &current_ability, si);

        match current_ability.as_str() {
            "naturalcure" => {
                if out_pkmn.status != crate::types::StatusCondition::None {
                    si.push(Instruction::SetStatus {
                        pokemon: out_handle,
                        old_status: out_pkmn.status,
                        new_status: crate::types::StatusCondition::None,
                        old_status_state: out_pkmn.status_state.clone(),
                        new_status_state: crate::effect::EffectState::default(),
                    });
                }
            }
            "regenerator" => {
                if current_hp < maxhp {
                    let heal = maxhp / 3;
                    let cap = maxhp - current_hp;
                    let actual = heal.min(cap);
                    if actual > 0 {
                        si.push(Instruction::Heal {
                            pokemon: out_handle,
                            amount: actual,
                        });
                    }
                }
            }
            "zerotohero" => {
                if out_pkmn.species.id.as_str() == "palafin" {
                    apply_switch_out_forme_change(
                        battle,
                        out_handle,
                        out_pkmn,
                        Id::new("palafinhero"),
                        si,
                    );
                }
            }
            "hungerswitch" => {
                // Morpeko-Hangry is `battleOnly`; revert to Morpeko on switch out.
                if out_pkmn.species.id.as_str() == "morpekohangry" {
                    apply_switch_out_forme_change(
                        battle,
                        out_handle,
                        out_pkmn,
                        Id::new("morpeko"),
                        si,
                    );
                }
            }
            "stancechange" => {
                if out_pkmn.base_species.id.as_str() == "aegislash"
                    && out_pkmn.species.id.as_str() == "aegislashblade"
                {
                    apply_switch_out_forme_change(
                        battle,
                        out_handle,
                        out_pkmn,
                        Id::new("aegislash"),
                        si,
                    );
                }
            }
            _ => {}
        }
    }

    if current_ability != restored_ability {
        si.push(Instruction::SetAbility {
            pokemon: out_handle,
            old: current_ability,
            new: restored_ability,
        });
    }
}

pub fn apply_switch_in_ability(
    battle: &Battle,
    switching_side: usize,
    incoming_handle: PokemonHandle,
    incoming: &Pokemon,
    si: &mut StateInstructions,
) {
    let ability = incoming.ability.as_str();
    let other_side = 1 - switching_side;
    if ability_suppressed_by_neutralizing_gas_after(battle, si, incoming_handle, &incoming.ability) {
        return;
    }

    match ability {
        "supremeoverlord" => {
            // Freeze the fallen count at switch-in so a later ally faint
            // doesn't grow Kingambit's boost.
            let fallen = battle.sides[switching_side]
                .pokemon
                .iter()
                .enumerate()
                .filter(|(idx, pokemon)| *idx != incoming_handle.index && pokemon.fainted)
                .count()
                .min(5) as i64;
            if fallen > 0 {
                let mut state = crate::effect::EffectState::new(ID_SUPREMEOVERLORD.clone());
                state.set("fallen", crate::effect::EffectValue::Int(fallen));
                si.push(Instruction::AddVolatile {
                    pokemon: incoming_handle,
                    id: ID_SUPREMEOVERLORD.clone(),
                    state,
                });
            }
        }
        "intimidate" => {
            for foe_handle in live_active_holders_on_side_after(battle, si, other_side) {
                let foe_volatiles = simulate_volatiles_after(battle, si, foe_handle);
                if foe_volatiles.contains_key(&ID_SUBSTITUTE) {
                    continue;
                }
                let pre_boosts = simulate_boosts_after(battle, si, foe_handle);
                let ability = simulate_ability_after(battle, si, foe_handle).clone();
                let attack_change_attempted = if ability.as_str() == "contrary" {
                    pre_boosts.atk < 6
                } else {
                    pre_boosts.atk > -6
                };
                let blocked_by_ability = matches!(
                    ability.as_str(),
                    "clearbody"
                        | "whitesmoke"
                        | "fullmetalbody"
                        | "hypercutter"
                        | "innerfocus"
                        | "scrappy"
                        | "oblivious"
                        | "owntempo"
                );
                if !blocked_by_ability {
                    let atk_drop = crate::stats::BoostsTable {
                        atk: -1,
                        ..Default::default()
                    };
                    emit_boost_instruction(battle, foe_handle, incoming_handle, &atk_drop, si);
                    // Rattled also fires on Intimidate (after the atk drop).
                    if ability.as_str() == "rattled" {
                        let spe_boost = crate::stats::BoostsTable {
                            spe: 1,
                            ..Default::default()
                        };
                        emit_boost_instruction(
                            battle,
                            foe_handle,
                            foe_handle,
                            &spe_boost,
                            si,
                        );
                    }
                }
                append_adrenaline_orb_after_intimidate(
                    battle,
                    si,
                    foe_handle,
                    attack_change_attempted,
                );
            }
        }
        "intrepidsword" => apply_once_per_battle_start_boost(
            battle,
            incoming_handle,
            AbilityStartFlag::IntrepidSword,
            &BoostsTable {
                atk: 1,
                ..Default::default()
            },
            si,
        ),
        "dauntlessshield" => apply_once_per_battle_start_boost(
            battle,
            incoming_handle,
            AbilityStartFlag::DauntlessShield,
            &BoostsTable {
                def: 1,
                ..Default::default()
            },
            si,
        ),
        "screencleaner" => {
            for side in 0..battle.sides.len() {
                for screen in ["reflect", "lightscreen", "auroraveil"] {
                    let id = Id::new(screen);
                    if let Some(old) = simulate_side_condition_after(battle, si, side, &id) {
                        si.push(Instruction::SetSideCondition {
                            side,
                            id,
                            old: Some(old),
                            new: None,
                        });
                    }
                }
            }
        }
        "drizzle" => set_weather_on_switch_in(
            battle,
            incoming_handle,
            Weather::RainDance,
            "raindance",
            incoming.item.as_str(),
            si,
        ),
        "drought" | "orichalcumpulse" => set_weather_on_switch_in(
            battle,
            incoming_handle,
            Weather::SunnyDay,
            "sunnyday",
            incoming.item.as_str(),
            si,
        ),
        "sandstream" => set_weather_on_switch_in(
            battle,
            incoming_handle,
            Weather::Sandstorm,
            "sandstorm",
            incoming.item.as_str(),
            si,
        ),
        "snowwarning" => set_weather_on_switch_in(
            battle,
            incoming_handle,
            Weather::Snow,
            "snow",
            incoming.item.as_str(),
            si,
        ),
        "primordialsea" => set_weather_on_switch_in(
            battle,
            incoming_handle,
            Weather::PrimordialSea,
            "primordialsea",
            incoming.item.as_str(),
            si,
        ),
        "desolateland" => set_weather_on_switch_in(
            battle,
            incoming_handle,
            Weather::DesolateLand,
            "desolateland",
            incoming.item.as_str(),
            si,
        ),
        "deltastream" => set_weather_on_switch_in(
            battle,
            incoming_handle,
            Weather::DeltaStream,
            "deltastream",
            incoming.item.as_str(),
            si,
        ),
        "forecast" => apply_forecast_for_weather_change(battle, battle.field.weather, si),
        "electricsurge" | "hadronengine" => set_terrain_on_switch_in(
            battle,
            Terrain::ElectricTerrain,
            "electricterrain",
            incoming.item.as_str(),
            si,
        ),
        "grassysurge" => set_terrain_on_switch_in(
            battle,
            Terrain::GrassyTerrain,
            "grassyterrain",
            incoming.item.as_str(),
            si,
        ),
        "mistysurge" => set_terrain_on_switch_in(
            battle,
            Terrain::MistyTerrain,
            "mistyterrain",
            incoming.item.as_str(),
            si,
        ),
        "psychicsurge" => set_terrain_on_switch_in(
            battle,
            Terrain::PsychicTerrain,
            "psychicterrain",
            incoming.item.as_str(),
            si,
        ),
        "download" => {
            let (sum_def, sum_spd) = live_active_holders_on_side_after(battle, si, other_side)
                .iter()
                .map(|handle| {
                    let p = battle.get_pokemon(*handle);
                    (
                        current_unboosted_battle_stat(p, StatName::Def) as u32,
                        current_unboosted_battle_stat(p, StatName::SpD) as u32,
                    )
                })
                .fold((0, 0), |(a, b), (d, s)| (a + d, b + s));
            if sum_def + sum_spd > 0 {
                let delta = if sum_def < sum_spd {
                    crate::stats::BoostsTable {
                        atk: 1,
                        ..Default::default()
                    }
                } else {
                    crate::stats::BoostsTable {
                        spa: 1,
                        ..Default::default()
                    }
                };
                emit_boost_instruction(battle, incoming_handle, incoming_handle, &delta, si);
            }
        }
        "supersweetsyrup" => {
            let marker_id = Id::new("supersweetsyrup");
            if incoming.has_volatile(&marker_id) {
                return;
            }
            let marker_state = crate::effect::EffectState::new(marker_id.clone());
            si.push(Instruction::AddVolatile {
                pokemon: incoming_handle,
                id: marker_id,
                state: marker_state,
            });

            let evasion_drop = crate::stats::BoostsTable {
                evasion: -1,
                ..Default::default()
            };
            for foe_handle in live_active_holders_on_side_after(battle, si, other_side) {
                emit_boost_instruction(battle, foe_handle, incoming_handle, &evasion_drop, si);
            }
        }
        "hospitality" => {
            if battle.game_type != crate::types::GameType::Singles {
                for ally_handle in active_holders_after(battle, si) {
                    if ally_handle.side != switching_side || ally_handle == incoming_handle {
                        continue;
                    }

                    let (hp, maxhp, fainted) = simulate_hp_after(battle, si, ally_handle);
                    if fainted || hp == 0 || hp >= maxhp {
                        continue;
                    }
                    if simulate_volatile_present_after(battle, si, ally_handle, &ID_HEALBLOCK) {
                        continue;
                    }

                    let heal = maxhp / 4;
                    let actual = heal.min(maxhp - hp);
                    if actual > 0 {
                        si.push(Instruction::Heal {
                            pokemon: ally_handle,
                            amount: actual,
                        });
                    }
                }
            }
        }
        "curiousmedicine" => {
            if battle.game_type != crate::types::GameType::Singles {
                for ally_handle in active_holders_after(battle, si) {
                    if ally_handle.side != switching_side || ally_handle == incoming_handle {
                        continue;
                    }
                    let (_, _, fainted) = simulate_hp_after(battle, si, ally_handle);
                    if fainted {
                        continue;
                    }
                    let old = simulate_boosts_after(battle, si, ally_handle);
                    if old != crate::stats::BoostsTable::default() {
                        si.push(Instruction::SetBoosts {
                            pokemon: ally_handle,
                            old,
                            new: crate::stats::BoostsTable::default(),
                        });
                    }
                }
            }
        }
        "trace" => {
            for foe_handle in live_active_holders_on_side_after(battle, si, other_side) {
                let foe = battle.get_pokemon(foe_handle);
                let foe_ability = &foe.ability;
                if ability_blocked_by_trace(battle, foe_ability) {
                    continue;
                }
                si.push(Instruction::SetAbility {
                    pokemon: incoming_handle,
                    old: incoming.ability.clone(),
                    new: foe_ability.clone(),
                });
                let mut traced_incoming = incoming.clone();
                traced_incoming.ability = foe_ability.clone();
                apply_switch_in_ability(
                    battle,
                    switching_side,
                    incoming_handle,
                    &traced_incoming,
                    si,
                );
                break;
            }
        }
        "imposter" => {
            // Targets the mirrored foe slot (`len - 1 - position`); falls
            // back to the first live foe if the mirror is empty/fainted.
            let foe_active_len = battle.sides[other_side].active.len();
            let foe_slot = battle.sides[switching_side]
                .current_slot(incoming_handle.index)
                .map(|pos| foe_active_len.saturating_sub(1).saturating_sub(pos))
                .unwrap_or(0);
            let mirrored = battle.sides[other_side]
                .active
                .get(foe_slot)
                .copied()
                .flatten()
                .map(|idx| PokemonHandle::new(other_side, idx))
                .filter(|handle| {
                    let (hp, _, fainted) = simulate_hp_after(battle, si, *handle);
                    !fainted && hp > 0
                });
            let target = mirrored.or_else(|| {
                live_active_holders_on_side_after(battle, si, other_side)
                    .into_iter()
                    .next()
            });
            if let Some(target) = target {
                append_transform_effects(battle, incoming_handle, target, si);
            }
        }
        _ => {}
    }
}

pub fn apply_active_trace_on_foe_switch_in(
    battle: &Battle,
    switching_side: usize,
    incoming_handle: PokemonHandle,
    incoming: &Pokemon,
    si: &mut StateInstructions,
) {
    if ability_blocked_by_trace(battle, &incoming.ability) {
        return;
    }

    let trace_side = 1 - switching_side;
    for tracer_handle in live_active_holders_on_side_after(battle, si, trace_side) {
        let tracer = battle.get_pokemon(tracer_handle);
        if tracer.newly_switched
            || tracer.ability.as_str() != "trace"
            || ability_suppressed_by_neutralizing_gas_after(
                battle,
                si,
                tracer_handle,
                &tracer.ability,
            )
        {
            continue;
        }
        si.push(Instruction::SetAbility {
            pokemon: tracer_handle,
            old: tracer.ability.clone(),
            new: incoming.ability.clone(),
        });
        let mut traced = tracer.clone();
        traced.ability = incoming.ability.clone();
        if incoming.ability.as_str() == "intimidate" {
            for foe_handle in live_active_holders_on_side_after(battle, si, switching_side) {
                let foe = battle.get_pokemon(foe_handle);
                if foe.has_volatile(&ID_SUBSTITUTE)
                    || matches!(
                        foe.ability.as_str(),
                        "clearbody"
                            | "whitesmoke"
                            | "fullmetalbody"
                            | "hypercutter"
                            | "innerfocus"
                            | "scrappy"
                            | "oblivious"
                            | "owntempo"
                    )
                {
                    continue;
                }
                let atk_drop = crate::stats::BoostsTable {
                    atk: -1,
                    ..Default::default()
                };
                emit_boost_instruction(battle, foe_handle, tracer_handle, &atk_drop, si);
            }
        } else {
            apply_switch_in_ability(battle, trace_side, tracer_handle, &traced, si);
        }
        break;
    }

    let _ = incoming_handle;
}

fn strong_weather_for_ability(ability: &Id) -> Option<(Weather, &'static str)> {
    match ability.as_str() {
        "primordialsea" => Some((Weather::PrimordialSea, "primordialsea")),
        "desolateland" => Some((Weather::DesolateLand, "desolateland")),
        "deltastream" => Some((Weather::DeltaStream, "deltastream")),
        _ => None,
    }
}

fn apply_strong_weather_ability_end(
    battle: &Battle,
    out_handle: PokemonHandle,
    ability: &Id,
    si: &mut StateInstructions,
) {
    let Some((ability_weather, weather_id)) = strong_weather_for_ability(ability) else {
        return;
    };
    let (current_weather, current_state) = simulate_weather_after(battle, si);
    if current_weather != ability_weather
        || !weather_state_source_matches(&current_state, out_handle)
    {
        return;
    }

    let mut replacement_source: Option<PokemonHandle> = None;
    crate::engine::state::state_queries::for_each_active_after(battle, si, |handle| {
        if replacement_source.is_some() || handle == out_handle {
            return;
        }
        let (hp, _, fainted) = simulate_hp_after(battle, si, handle);
        if hp > 0 && !fainted && simulate_ability_after(battle, si, handle) == ability {
            replacement_source = Some(handle);
        }
    });

    if let Some(new_source) = replacement_source {
        let mut new_state = current_state.clone();
        new_state.id = Id::new(weather_id);
        new_state.duration = None;
        new_state.source_position = Some(weather_source_position(new_source));
        si.push(Instruction::SetWeather {
            old_weather: current_weather,
            new_weather: current_weather,
            old_state: current_state,
            new_state,
        });
    } else {
        si.push(Instruction::SetWeather {
            old_weather: current_weather,
            new_weather: Weather::None,
            old_state: current_state,
            new_state: crate::effect::EffectState::default(),
        });
        apply_forecast_for_weather_change(battle, Weather::None, si);
    }
}

pub(crate) fn generate_switch_instructions_inner(
    battle: &Battle,
    switching_side: usize,
    current_slot: usize,
    incoming_party_idx: usize,
    si: &mut StateInstructions,
    transfer: SelfSwitchTransfer,
    fire_ability: bool,
    triggering_move_id: Option<&Id>,
) {
    let side = &battle.sides[switching_side];
    let current_active_idx = side.active[current_slot];

    // Switch-out abilities fire before volatiles clear; skip for
    // post-faint replacement flows (hp > 0).
    if let Some(out_idx) = current_active_idx {
        let out_handle = PokemonHandle::new(switching_side, out_idx);
        let out_pkmn = &side.pokemon[out_idx];
        if out_pkmn.hp > 0 {
            apply_switch_out_ability(battle, out_handle, out_pkmn, si);
        }
    }

    // Capture post-branch outgoing state before clearing so self-switches
    // can port boosts / volatiles to the replacement.
    let outgoing_boosts = current_active_idx.map(|out_idx| {
        let out_handle = PokemonHandle::new(switching_side, out_idx);
        simulate_boosts_after(battle, si, out_handle)
    });
    let outgoing_volatiles = current_active_idx.map(|out_idx| {
        let out_handle = PokemonHandle::new(switching_side, out_idx);
        simulate_volatiles_after(battle, si, out_handle)
    });

    let baton_boosts = if transfer == SelfSwitchTransfer::BatonPass {
        outgoing_boosts
    } else {
        None
    };
    let baton_volatiles: Vec<(Id, crate::effect::EffectState)> =
        if transfer == SelfSwitchTransfer::BatonPass {
            outgoing_volatiles
                .as_ref()
                .map(|volatiles| {
                    volatiles
                        .iter()
                        .filter(|(id, _)| {
                            let is_no_copy = volatile_no_copy_for_baton_pass(battle, id);
                            !is_no_copy || id.as_str() == "substitute"
                        })
                        .map(|(id, state)| (id.clone(), state.clone()))
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
    let shed_tail_substitute = if transfer == SelfSwitchTransfer::ShedTail {
        outgoing_volatiles
            .as_ref()
            .and_then(|volatiles| volatiles.get(&ID_SUBSTITUTE).cloned())
    } else {
        None
    };

    if let Some(out_idx) = current_active_idx {
        let out_handle = PokemonHandle::new(switching_side, out_idx);
        let out_pkmn = &side.pokemon[out_idx];
        let post_volatiles = outgoing_volatiles.clone().unwrap_or_default();
        if !post_volatiles.is_empty() {
            si.push(Instruction::ClearVolatiles {
                pokemon: out_handle,
                old: post_volatiles,
            });
        }
        let post_boosts = outgoing_boosts.unwrap_or_default();
        if post_boosts != crate::stats::BoostsTable::default() {
            si.push(Instruction::SetBoosts {
                pokemon: out_handle,
                old: post_boosts,
                new: crate::stats::BoostsTable::default(),
            });
        }
        // Tera locks types across switches: a tera'd mon forced out by
        // Dragon Tail keeps its tera type rather than reverting.
        if out_pkmn.terastallized.is_none() {
            let post_types = simulate_types_after(battle, si, out_handle);
            let species_types: PokemonTypes = out_pkmn.species.types.iter().copied().collect();
            if post_types.as_slice() != species_types.as_slice() {
                si.push(Instruction::SetTypes {
                    pokemon: out_handle,
                    old: post_types,
                    new: species_types,
                });
            }
        }
        let post_added_type = simulate_added_type_after(battle, si, out_handle);
        if post_added_type.is_some() {
            si.push(Instruction::SetAddedType {
                pokemon: out_handle,
                old: post_added_type,
                new: None,
            });
        }
        let post_species_id = simulate_species_after(battle, si, out_handle);
        if out_pkmn.base_species.id.as_str() == "aegislash"
            && post_species_id.as_str() == "aegislashblade"
        {
            si.push(Instruction::SetSpecies {
                pokemon: out_handle,
                old_species: post_species_id,
                new_species: Id::new("aegislash"),
            });
        }
        let post_stats = simulate_stats_after(battle, si, out_handle);
        let reset_species_id = simulate_species_after(battle, si, out_handle);
        let reset_species = battle
            .dex
            .get_species(&reset_species_id)
            .unwrap_or(&out_pkmn.species);
        let reset_stats = calculated_stats_for_species(battle, out_pkmn, reset_species);
        if post_stats != reset_stats {
            si.push(Instruction::SetStats {
                pokemon: out_handle,
                old: post_stats,
                new: reset_stats,
            });
        }
        let post_speed = simulate_speed_after(battle, si, out_handle);
        let reset_speed = reset_stats.spe as u32;
        if post_speed != reset_speed {
            si.push(Instruction::SetSpeed {
                pokemon: out_handle,
                old: post_speed,
                new: reset_speed,
            });
        }
        if out_pkmn.last_move.is_some() {
            si.push(Instruction::SetLastMove {
                pokemon: out_handle,
                old: out_pkmn.last_move.clone(),
                new: None,
            });
        }
        if out_pkmn.last_move_target_loc.is_some() {
            si.push(Instruction::SetLastMoveTargetLoc {
                pokemon: out_handle,
                old: out_pkmn.last_move_target_loc,
                new: None,
            });
        }
        let (post_status, post_status_state) = simulate_status_after(battle, si, out_handle);
        if post_status == crate::types::StatusCondition::Tox
            && post_status_state.get_int("stage").unwrap_or(0) != 0
        {
            let mut reset_state = post_status_state.clone();
            reset_state.set("stage", crate::effect::EffectValue::Int(0));
            si.push(Instruction::SetStatus {
                pokemon: out_handle,
                old_status: crate::types::StatusCondition::Tox,
                new_status: crate::types::StatusCondition::Tox,
                old_status_state: post_status_state,
                new_status_state: reset_state,
            });
        }
    }

    si.push(Instruction::SetActiveSlot {
        side: switching_side,
        slot: current_slot,
        old: current_active_idx,
        new: Some(incoming_party_idx),
        old_outgoing_state: current_active_idx.map(|out_idx| {
            crate::instruction::ActiveSlotState::from_pokemon(&side.pokemon[out_idx])
        }),
        old_incoming_state: Some(crate::instruction::ActiveSlotState::from_pokemon(
            &side.pokemon[incoming_party_idx],
        )),
        set_switch_state: true,
    });

    for (move_index, move_slot) in side.pokemon[incoming_party_idx]
        .move_slots
        .iter()
        .enumerate()
    {
        if move_slot.used {
            si.push(Instruction::SetMoveSlotUsed {
                pokemon: PokemonHandle::new(switching_side, incoming_party_idx),
                move_index,
                old: true,
                new: false,
            });
        }
    }

    // Baton Pass / Shed Tail transfers after the slot swap so the
    // incoming Pokemon inherits boosts and copyable volatiles.
    let incoming_handle_bp = PokemonHandle::new(switching_side, incoming_party_idx);
    if let Some(boosts) = baton_boosts {
        if boosts != crate::stats::BoostsTable::default() {
            let inc_pkmn = &side.pokemon[incoming_party_idx];
            si.push(Instruction::SetBoosts {
                pokemon: incoming_handle_bp,
                old: inc_pkmn.boosts,
                new: boosts,
            });
        }
    }
    for (vol_id, vol_state) in &baton_volatiles {
        si.push(Instruction::AddVolatile {
            pokemon: incoming_handle_bp,
            id: vol_id.clone(),
            state: vol_state.clone(),
        });
    }
    if let Some(substitute_state) = shed_tail_substitute {
        si.push(Instruction::AddVolatile {
            pokemon: incoming_handle_bp,
            id: ID_SUBSTITUTE.clone(),
            state: substitute_state,
        });
    }

    let incoming = &side.pokemon[incoming_party_idx];
    let incoming_handle = PokemonHandle::new(switching_side, incoming_party_idx);
    let heavy_duty_boots = incoming.item.as_str() == "heavydutyboots";
    let magic_guard = incoming.ability.as_str() == "magicguard";
    let grounded = battle.field.has_pseudo_weather(&ID_GRAVITY) || is_grounded(incoming);

    if side.side_conditions.contains_key(&*ID_STEALTHROCK) && !heavy_duty_boots && !magic_guard {
        let incoming_types = incoming.get_effective_types();
        let rock_mult = type_effectiveness_multiplier(battle, PokemonType::Rock, &incoming_types);
        if rock_mult > 0.0 {
            let dmg = (incoming.maxhp as f32 * rock_mult / 8.0) as u32;
            if dmg > 0 {
                let actual = dmg.min(incoming.hp);
                si.push(Instruction::Damage {
                    pokemon: incoming_handle,
                    amount: actual,
                });
                if actual >= incoming.hp {
                    si.push(Instruction::faint(
                        incoming_handle,
                        Some(current_slot),
                        crate::stats::BoostsTable::default(),
                    ));
                    return;
                }
            }
        }
    }

    if grounded && !heavy_duty_boots && !magic_guard {
        if let Some(sp_state) = side.side_conditions.get(&*ID_SPIKES) {
            let layers = sp_state
                .get("layers")
                .and_then(|v| v.as_int())
                .unwrap_or(1) as u32;
            let denom = match layers {
                1 => 8,
                2 => 6,
                3 => 4,
                _ => 8,
            };
            let dmg = incoming.maxhp / denom;
            if dmg > 0 {
                let actual = dmg.min(incoming.hp);
                si.push(Instruction::Damage {
                    pokemon: incoming_handle,
                    amount: actual,
                });
                if actual >= incoming.hp {
                    si.push(Instruction::faint(
                        incoming_handle,
                        Some(current_slot),
                        crate::stats::BoostsTable::default(),
                    ));
                    return;
                }
            }
        }

        if let Some(tsp_state) = side.side_conditions.get(&*ID_TOXICSPIKES) {
            let absorbed = incoming.types.contains(&PokemonType::Poison);
            if absorbed {
                si.push(Instruction::SetSideCondition {
                    side: switching_side,
                    id: ID_TOXICSPIKES.clone(),
                    old: Some(tsp_state.clone()),
                    new: None,
                });
            } else {
                let layers = tsp_state
                    .get("layers")
                    .and_then(|v| v.as_int())
                    .unwrap_or(1);
                let status = if layers >= 2 {
                    crate::types::StatusCondition::Tox
                } else {
                    crate::types::StatusCondition::Psn
                };
                let foe_side = 1 - switching_side;
                let foe_source = battle.sides[foe_side]
                    .active
                    .iter()
                    .filter_map(|o| *o)
                    .find(|&pi| {
                        let foe = &battle.sides[foe_side].pokemon[pi];
                        !foe.fainted && foe.hp > 0
                    })
                    .map(|pi| PokemonHandle::new(foe_side, pi))
                    .unwrap_or(incoming_handle);
                let self_immune = status_target_immune_with_weather(
                    incoming,
                    status,
                    PokemonType::Poison,
                    battle.field.weather,
                );
                let terrain_blocked = status_blocked_by_terrain(battle, incoming_handle, status);
                let ally_blocked =
                    status_blocked_by_ally_abilities(battle, incoming_handle, foe_source, status);
                let safeguard_blocked = battle.sides[switching_side]
                    .side_conditions
                    .contains_key(&ID_SAFEGUARD);
                if !self_immune && !terrain_blocked && !ally_blocked && !safeguard_blocked {
                    let st = fresh_status_state(if layers >= 2 { "tox" } else { "psn" });
                    si.push(Instruction::SetStatus {
                        pokemon: incoming_handle,
                        old_status: crate::types::StatusCondition::None,
                        new_status: status,
                        old_status_state: incoming.status_state.clone(),
                        new_status_state: st,
                    });
                }
            }
        }

        let web_id = Id::new("stickyweb");
        if side.side_conditions.contains_key(&web_id)
            && incoming.ability.as_str() != "clearbody"
            && incoming.ability.as_str() != "whitesmoke"
            && incoming.ability.as_str() != "fullmetalbody"
        {
            let spe_drop = crate::stats::BoostsTable {
                spe: -1,
                ..Default::default()
            };
            // Use a dummy source from the other side so Competitive/
            // Defiant fires (Sticky Web is opponent-caused).
            let other_side = 1 - switching_side;
            let opp_source = PokemonHandle::new(other_side, 0);
            emit_boost_instruction(battle, incoming_handle, opp_source, &spe_drop, si);
        }
    }

    resolve_healing_wish_slot_conditions(battle, switching_side, current_slot, incoming_handle, si);

    if fire_ability {
        apply_active_trace_on_foe_switch_in(battle, switching_side, incoming_handle, incoming, si);
        apply_switch_in_ability(battle, switching_side, incoming_handle, incoming, si);

        // Intimidate etc. can immediately trigger White Herb / Eject Pack.
        apply_boost_and_volatile_item_triggers(battle, si, triggering_move_id);
        apply_start_update_items(battle, si);
        apply_unburden_item_trigger(battle, si);
    }
}

pub(crate) fn resolve_healing_wish_slot_conditions(
    battle: &Battle,
    side_idx: usize,
    slot: usize,
    incoming_handle: PokemonHandle,
    si: &mut StateInstructions,
) {
    for id_str in ["healingwish", "lunardance"] {
        let id = Id::new(id_str);
        let Some(old_state) = battle.sides[side_idx]
            .get_slot_condition(slot, &id)
            .cloned()
        else {
            continue;
        };
        let (hp, maxhp, fainted) = simulate_hp_after(battle, si, incoming_handle);
        let (status, status_state) = simulate_status_after(battle, si, incoming_handle);
        if fainted || hp == 0 || (hp >= maxhp && status == StatusCondition::None) {
            continue;
        }
        if hp < maxhp {
            si.push(Instruction::Heal {
                pokemon: incoming_handle,
                amount: maxhp - hp,
            });
        }
        if status != StatusCondition::None {
            si.push(Instruction::SetStatus {
                pokemon: incoming_handle,
                old_status: status,
                new_status: StatusCondition::None,
                old_status_state: status_state,
                new_status_state: crate::effect::EffectState::default(),
            });
        }
        si.push(Instruction::SetSlotCondition {
            side: side_idx,
            slot,
            id,
            old: Some(old_state),
            new: None,
        });
    }
}

pub(crate) fn switch_out_restored_ability(pokemon: &Pokemon) -> Id {
    if pokemon.species.id != pokemon.base_species.id && !pokemon.species.abilities.slot_0.is_empty()
    {
        Id::new(&pokemon.species.abilities.slot_0)
    } else {
        pokemon.base_ability.clone()
    }
}

pub(crate) fn volatile_no_copy_for_baton_pass(battle: &Battle, id: &Id) -> bool {
    battle
        .dex
        .get_condition(id)
        .map(|c| c.no_copy)
        .unwrap_or(false)
        || matches!(
            id.as_str(),
            // Move-owned `noCopy` volatiles not yet registered as
            // condition records in the dex.
            "attract"
                | "beakblast"
                | "defensecurl"
                | "destinybond"
                | "disable"
                | "encore"
                | "foresight"
                | "glaiverush"
                | "imprison"
                | "lockon"
                | "minimize"
                | "miracleeye"
                | "nightmare"
                | "powder"
                | "saltcure"
                | "smackdown"
                | "spotlight"
                | "stockpile"
                | "syrupbomb"
                | "torment"
                | "yawn"
        )
}
