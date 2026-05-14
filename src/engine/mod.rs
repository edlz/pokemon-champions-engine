//! Branch-generation engine.
//!
//! Produces `StateInstructions` branches for singles and doubles choices
//! without mutating the caller's battle state. Probabilistic outcomes are
//! returned as explicit weighted branches.

mod combat;
pub(crate) mod core;
mod effects;
mod flow;
mod state;

use crate::battle::Battle;
use crate::dex::moves::MoveData;
use crate::dex::typechart::Effectiveness;
use crate::effect::EffectValue;
use crate::id::Id;
use crate::instruction::{AbilityStartFlag, Instruction, StateInstructions};
use crate::pokemon::{MoveSlot, Pokemon, PokemonHandle};
use crate::stats::{BoostName, BoostsTable, StatName, StatsTable};
use crate::types::{
    Category, MoveTarget, PokemonType, PokemonTypes, StatusCondition, Terrain, Weather,
};
use combat::accuracy::{
    attacker_mold_breaks_defender, defender_breakable_ability_effective, modified_accuracy_percent,
    slow_start_active_for_handle, slow_start_active_for_pokemon,
};
use combat::attack_properties::{
    append_fling_item_consumption, apply_move_specific_bp, apply_stat_stage, beat_up_ally_slots,
    beat_up_base_power_for_ally, item_can_be_taken_flat, item_can_be_taken_from_target_flat,
    move_specific_type_override, override_move_type, symbiosis_item_transfer_allowed,
    terrain_base_power_modifier,
};
use combat::combat_metrics::{
    apply_move_damage_bookkeeping, crit_rate, crit_rate_with_move_data, effective_speed,
};
pub use combat::combat_metrics::{
    effective_priority, effective_speed_with_field, trick_room_applies_for_order,
};
use combat::damage_modifiers::{
    attacker_item_damage_modifier, defender_item_damage_modifier, defender_item_def_stat_modifier,
    gem_item_type, item_bp_modifier, move_bypasses_target_substitute, move_hits_target_substitute,
    resist_berry_triggered, weather_modifier,
};
use combat::damage_outcomes::avg_damage;
#[cfg(test)]
use combat::damage_outcomes::{compressed_outcomes, partition_rolls};
pub use combat::damage_outcomes::{generate_damage_outcomes, DamageOutcome};
use combat::grounding::{grounded_for_ground_immunity, is_grounded, smack_down_volatile_applies};
use combat::modifiers::{apply_mod, chain_mod, single_mod, CHAIN_MOD_IDENT};
use combat::weather_terrain::{
    apply_forecast_for_weather_change, set_terrain_on_switch_in, set_weather_on_switch_in,
    weather_change_blocked_by_strong_weather, weather_source_position, weather_state_for,
    weather_state_source_matches,
};
use core::bookkeeping::{
    apply_move_turn_success_state, instruction_list_marks_pre_execution_failure_lazy,
    instruction_list_switches_out, move_bookkeeping_instructions, move_turn_state,
    restore_move_turn_state,
};
use core::branching::{
    append_optional_instruction, best_deterministic_branch, branch_with_percentage,
    branch_with_prefix, insert_instruction_list_at, prepend_pre_move_updates,
    prepend_instruction_list, prepend_instruction_slice, prepend_pre_execution_status_updates,
};
pub use core::choices::{ChoiceKind, MechanicGates, MechanicKind, MoveChoice, SlotAction};
pub use core::config::{BranchConfig, DamageBranchMode};
use core::context::MoveExecutionContext;
use core::ids::*;
use effects::ability_effects::{
    absorb_ability_reaction, apply_absorb_reaction, attacker_ability_bp_modifier,
    attacker_ability_damage_modifier, attacker_ability_stat_modifier, collect_spread_aura_state,
    defender_ability_bp_modifier, defender_ability_damage_modifier,
    defender_ability_grants_immunity, defender_def_stat_modifier, defender_source_stat_modifier,
    global_aura_bp_modifier, AbsorbReaction, SpreadAuraState,
};
use effects::ability_transfers::{ability_blocked_by_trace, apply_receiver_on_ally_faint};
use effects::boosts::{
    emit_boost_instruction, simulate_ability_after, zero_negative_boost_components,
};
use effects::forms::{
    append_forme_change_instructions, append_late_switch_out_cleanup,
    append_libero_marker_clear_on_ability_loss,
};
use effects::hp::{
    push_capped_heal_if_alive, push_self_damage_instruction,
    push_self_damage_instruction_with_old_boosts,
};
use effects::item_triggers::{
    append_adrenaline_orb_after_intimidate, append_stolen_berry_eat,
    apply_hp_based_item_triggers, apply_start_update_items, apply_status_based_item_triggers,
    hp_threshold_item_heal_amount, hp_threshold_item_triggers_at, push_toxic_debris_layer,
};
pub use effects::item_triggers::{
    apply_boost_and_volatile_item_triggers, apply_unburden_item_trigger, apply_update_item_triggers,
};
use effects::items::{
    append_cheek_pouch_after_berry_use, append_direct_hit_item_removal, append_gem_consumption,
    append_ko_path_after_move_secondary_self_items, append_magician_item_transfer,
    append_pickpocket_item_transfer, append_symbiosis_after_item_use, append_thief_item_transfer,
    append_throat_spray_after_sound_move, apply_damaging_hit_item_triggers,
};
use flow::charge::{
    append_charge_release_cleanup, charge_boost_prefix_instructions,
    charge_move_weather_skips_turn, charge_turn_boost, generate_charge_turn_outcomes,
    generate_no_target_charge_release_outcomes, generate_no_target_charge_turn_outcomes,
    generate_selected_target_charge_turn_outcomes, is_charge_move,
    power_herb_charge_prefix_instructions, stored_charge_target_loc,
};
pub use flow::doubles::{
    generate_doubles_outcome_sampled, generate_instructions_from_doubles_choices, DoublesSampler,
};
pub(crate) use flow::end_turn::apply_hp_threshold_items;
use flow::end_turn_order::{
    active_handles_by_each_event_speed, resolve_future_move_slot_conditions,
};
use flow::execution::{
    determine_hit_count, multiaccuracy_hit_count_variants, status_move_targets_individual_pokemon,
    weather_recovery_heal_amount,
};
use flow::hit_helpers::{
    add_or_refresh_ally_switch_volatile, append_accumulated_contact_damage,
    append_future_move_slot_condition, append_future_move_slot_condition_for_slot,
    append_move_self_after_effects, append_partial_trap_cleanup_after_substitute_start,
    append_shell_bell_after_spread_damage, append_stockpile_consumption_after_move,
    generate_mustrecharge_outcome, move_hits_semi_invulnerable_target,
};
use flow::move_control::{
    add_or_refresh_stall_volatile, custap_berry_activation_instructions,
    default_target_loc_for_forced_move, first_turn_only_move_unusable, forced_move_id,
    forced_move_slot_unusable, force_max_fractional_priority, is_stall_move_id,
    move_blocked_by_disable, move_blocked_by_imprison, move_requires_later_action,
    redirect_forced_move_choice,
};
use flow::no_target::generate_no_target_or_before_move_outcomes;

use combat::priority::move_blocked_by_priority_protection;
use combat::protect::active_protective_volatiles;
pub use combat::targeting::resolve_targets;
use combat::targeting::{
    canonical_singles_move_target, move_lacks_required_target, move_targets_self_for_source,
    resolve_scripted_targets_for_move,
};
use combat::type_chart::{type_effectiveness_for_attack, type_effectiveness_multiplier};
use flow::damaging_hit::*;
use effects::paradox::{
    paradox_best_stat, paradox_stat_modifier, paradox_stat_modifier_for_pokemon, stat_name_id,
};
use effects::pp::{
    append_move_pp_use_instructions, move_data_for_slot, move_slot_has_pp, selected_move_has_no_pp,
};
use effects::secondary_status::{
    attract_blocked_by_gender, move_target_blocks_confusion, push_confusion_volatile_if_allowed,
};
use effects::status::{
    fresh_status_state, parse_status, powder_move_blocked_on_target, rest_sleep_status_state,
    status_blocked_by_ally_abilities, status_blocked_by_ally_abilities_after,
    status_blocked_by_terrain, status_blocked_by_terrain_at, status_tag, status_target_immune,
    status_target_immune_full, status_target_immune_with_weather,
    volatile_blocked_by_ally_abilities,
};
use effects::suppression::{
    ability_is_suppressed_now, ability_suppressed_by_neutralizing_gas_after,
    effective_weather_after, effective_weather_for_current_move_user,
    effective_weather_for_pokemon, item_is_suppressed_after, item_is_suppressed_now,
    opponent_has_unnerve, opponent_has_unnerve_after, pokemon_has_effective_ability,
};
use effects::trapped_links::{
    append_trapped_trapper_volatiles, cleanup_broken_attract_links,
    cleanup_broken_trapped_trapper_links,
};
use flow::move_prechecks::{
    append_focus_punch_charge_if_selected, append_focus_punch_lost_focus,
    append_steadfast_on_flinch, destiny_bond_clear_for_move_attempt,
    generate_heal_block_fail_outcome, move_blocked_by_heal_block, move_blocked_by_throat_chop,
    move_fails_before_targeting_due_to_field, move_fails_before_targeting_force_max,
    pokemon_has_eaten_berry_for_belch, stance_change_instructions_for_move_use,
};
use flow::pre_execution::{
    append_charge_consumption_after_electric_move, append_charge_consumption_if_not_spread,
    append_charge_consumption_to_branches_if_not_spread, append_pre_execution_failure,
    append_pre_move_fail_updates, branch_with_pre_move_status_updates, branch_with_stance_change,
    deterministic_sleep_before_move_update, freeze_cure_instruction, pre_execution_fail_branch,
    pre_execution_fail_branch_with_prefix, push_pre_execution_fail_branch,
    sleep_turns_after_before_move, PreMoveSleepUpdate,
};
use flow::secondaries::{
    boost_delta_from, collect_move_secondaries, secondary_is_deferred_after_spread,
};
pub use flow::singles::{generate_instructions_from_choices, generate_instructions_from_move_pair};

/// Re-exports for integration tests. Not stable for production callers.
pub mod flow_test_helpers {
    use crate::battle::Battle;
    use crate::engine::core::config::BranchConfig;
    use crate::id::Id;
    use crate::pokemon::PokemonHandle;

    pub fn force_max_fractional_priority_for_test(
        battle: &Battle,
        handle: PokemonHandle,
        move_id: &Id,
        config: &BranchConfig,
    ) -> f32 {
        crate::engine::flow::move_control::force_max_fractional_priority(
            battle, handle, move_id, config,
        )
    }
}
pub use flow::derived_moves::{register_basic_max_move, register_basic_z_move};
pub use flow::mega::{apply_mega_evolution, revert_mega_evolution, MegaSnapshot};
pub use flow::team_preview::{
    apply_team_orders, bring_n, revert_team_orders, TeamPreviewAction, TeamPreviewSnapshot,
};
use flow::sleep_talk::{
    generate_sleep_talk_called_before_move_fail_outcomes, generate_sleep_talk_called_move_outcomes,
    sleep_talk_called_move_id,
};
use flow::spread::apply_cursed_body_branches;
use flow::spread::sound_move_blocked_by_soundproof;
pub use flow::switch_helpers::{
    apply_active_trace_on_foe_switch_in, apply_switch_in_ability, apply_switch_out_ability,
    generate_switch_instructions, generate_switch_instructions_no_ability,
};
pub use flow::targeting::{generate_multi_target_hit_outcomes, redirect_target};
use flow::switch_helpers::{
    can_force_switch_target, can_self_switch,
    encore_forced_move_out_of_pp_after_branch, force_switch_one,
    force_switch_one_baton_pass, force_switch_one_baton_pass_with_triggering_move,
    force_switch_one_shed_tail, force_switch_one_shed_tail_with_triggering_move,
    force_switch_one_with_triggering_move, self_switch_transfer_mode, switch_out_restored_ability,
    SelfSwitchTransfer,
};
use flow::move_preparation::*;
use flow::secondary_hit_effects::*;
use flow::singles_outcomes::*;
use state::state_after::{
    battle_ended_after, branch_has_direct_damage_to, calculated_stats_for_species,
    push_remove_volatile_if_present, side_has_available_pokemon_after, simulate_added_type_after,
    simulate_boosts_after, simulate_hp_after, simulate_item_after, simulate_pseudo_weather_after,
    simulate_pseudo_weather_present_after, simulate_side_condition_after, simulate_species_after,
    simulate_speed_after,
    simulate_stats_after, simulate_stats_lowered_this_turn_after,
    simulate_stats_raised_this_turn_after, simulate_status_after, simulate_status_kind_after,
    simulate_terrain_after,
    simulate_terrain_kind_after, simulate_types_after, simulate_volatile_after,
    simulate_volatile_present_after, simulate_volatiles_after, simulate_weather_after,
    simulate_weather_kind_after,
};
use state::state_queries::{
    active_holders_after, any_active_uproar, can_switch_to_bench_after, for_each_active_after,
    live_active_holders_on_side_after,
};
use flow::status_move_effects::*;

/// Maximum damage (at roll=100%) for a move, with and without crit.
/// `None` if the move deals no damage (status move, immunity).
pub fn calc_damage_range(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_id: &Id,
) -> Option<(u32, u32)> {
    calc_damage_range_with_spread_modifier_and_bp_override(
        battle, source, target, move_id, None, None, None, None, None, None, None, None, None,
        None, None, false,
    )
}

fn calc_damage_range_with_spread_modifier_and_bp_override(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_id: &Id,
    spread_modifier: Option<(u64, u64)>,
    spread_friend_guard_allies: Option<&[PokemonHandle]>,
    spread_aura_state: Option<SpreadAuraState>,
    source_boost_delta: Option<&crate::stats::BoostsTable>,
    target_boost_delta: Option<&crate::stats::BoostsTable>,
    base_power_override: Option<u32>,
    base_damage_modifier: Option<(u64, u64)>,
    post_final_damage_modifier: Option<(u64, u64)>,
    target_hp_override: Option<u32>,
    source_status_override: Option<StatusCondition>,
    same_move_gem_type: Option<PokemonType>,
    ignore_defender_item_damage_modifier: bool,
) -> Option<(u32, u32)> {
    let base_move_data = battle.dex.get_move(move_id)?;
    let dynamic_move_data =
        dynamic_move_data_for_target(battle, source, target, move_id, base_move_data);
    let move_data = dynamic_move_data.as_ref().unwrap_or(base_move_data);
    if move_data.category == Category::Status {
        return None;
    }

    let attacker_base = battle.get_pokemon(source);
    let mut attacker_override = source_status_override.map(|status| {
        let mut pokemon = attacker_base.clone();
        pokemon.status = status;
        pokemon
    });
    let attacker = attacker_override.as_ref().unwrap_or(attacker_base);
    if let Some(with_metronome_state) =
        apply_metronome_state_to_attacker(attacker, move_data, battle.turn)
    {
        attacker_override = Some(with_metronome_state);
    }
    let attacker = attacker_override.as_ref().unwrap_or(attacker_base);
    let defender = battle.get_pokemon(target);
    let defender_hp = target_hp_override.unwrap_or(defender.hp);
    let attacker_ability_effective = !ability_is_suppressed_now(battle, source, &attacker.ability);

    let mold_break = attacker_ability_effective
        && matches!(
            attacker.ability.as_str(),
            "moldbreaker" | "turboblaze" | "teravolt"
        );
    let defender_ability_effective = !mold_break;

    // Resist berries (Colbur / Occa / etc.) skip when the hit lands on
    // Substitute. Precomputed so the final-modifier chain can read it.
    let hit_goes_to_substitute =
        move_hits_target_substitute(battle, source, target, move_id, move_data);

    // Move-type override abilities (Pixilate / Aerilate / Refrigerate /
    // Galvanize / Liquid Voice / Normalize) change the move type, so
    // they must run before damage calc. Also grants +1.2x BP.
    let (ability_move_type, ate_bonus) = if attacker_ability_effective {
        override_move_type(attacker, move_data)
    } else {
        (move_data.move_type, false)
    };

    // Move-specific overrides (Weather Ball / Terrain Pulse / Judgment /
    // Techno Blast / Revelation Dance) win over ability overrides.
    let move_type =
        move_specific_type_override(move_id.as_str(), ability_move_type, battle, attacker);

    // Ground-type attacks respect airborne states beyond Flying / Levitate:
    // Magnet Rise, Telekinesis, Air Balloon.
    if move_type == PokemonType::Ground
        && !battle.field.has_pseudo_weather(&ID_GRAVITY)
        && defender.item.as_str() != "ironball"
        && !defender.has_volatile(&ID_INGRAIN)
        && !defender.has_volatile(&ID_SMACKDOWN)
        && !defender.has_volatile(&ID_ROOST)
    {
        let airborne_from_type_or_state = defender.types.contains(&PokemonType::Flying)
            || defender.item.as_str() == "airballoon"
            || defender.has_volatile(&ID_MAGNETRISE)
            || defender.has_volatile(&ID_TELEKINESIS);
        let airborne_from_levitate =
            defender_ability_effective && defender.ability.as_str() == "levitate";
        if airborne_from_type_or_state || airborne_from_levitate {
            return None;
        }
    }

    // Respects Scrappy / Mind's Eye Normal+Fighting vs Ghost bypass and
    // Foresight / Odor Sleuth / Miracle Eye volatile bypasses.
    let defender_types = defender.get_effective_types();
    let eff_mult = type_effectiveness_for_attack(
        battle,
        attacker,
        defender,
        move_id,
        move_type,
        &defender_types,
    );
    if eff_mult == 0.0 {
        return None;
    }

    // Defender immunity abilities (Flash Fire / Lightning Rod / Storm
    // Drain / Sap Sipper / Motor Drive / Volt Absorb / Water Absorb /
    // Earth Eater / Well-Baked Body / Levitate-vs-Ground / Dry Skin-Water).
    if defender_ability_effective && defender_ability_grants_immunity(battle, defender, move_type) {
        return None;
    }
    if defender_ability_effective
        && defender.ability.as_str() == "bulletproof"
        && move_data.flags.bullet
    {
        return None;
    }

    let level = attacker.level as u32;
    let weather = effective_weather_for_pokemon(battle, attacker);
    let mut bp = base_power_override.unwrap_or(move_data.base_power);

    // Gyro Ball, Low Kick, Stored Power, etc. compute BP from battle state.
    if base_power_override.is_none() {
        let mid = move_id.as_str();
        bp = apply_move_specific_bp(mid, bp, attacker, defender, battle, source, target);
    }
    if bp == 0 {
        return None;
    }

    // BasePower handlers accumulate into one chain applied once after
    // all handlers have run.
    let mut bp_mod = CHAIN_MOD_IDENT;
    let (bp_num, bp_den) = attacker_ability_bp_modifier(
        battle, source, attacker, defender, move_data, move_type, weather,
    );
    if bp_num != bp_den {
        bp_mod = chain_mod(bp_mod, bp_num, bp_den);
    }

    // Fairy Aura / Dark Aura: any active aura holder boosts matching
    // moves from either side. Aura Break inverts.
    let (aura_num, aura_den) = global_aura_bp_modifier(battle, move_type, spread_aura_state);
    if aura_num != aura_den {
        bp_mod = chain_mod(bp_mod, aura_num, aura_den);
    }

    // Defender-side source BP modifier (Dry Skin Fire 1.25x).
    if defender_ability_effective {
        let (dbp_num, dbp_den) = defender_ability_bp_modifier(defender, move_type);
        if dbp_num != dbp_den {
            bp_mod = chain_mod(bp_mod, dbp_num, dbp_den);
        }
    }

    // -ate boost: 1.2x BP when the move was type-overridden.
    if ate_bonus {
        bp_mod = chain_mod(bp_mod, 6, 5);
    }

    // Type-boosting items (Miracle Seed, Charcoal, etc.) apply on BP,
    // not as a final damage modifier.
    let (item_bp_num, item_bp_den) =
        item_bp_modifier(battle, source, attacker, move_type, move_data.category);
    if item_bp_num != item_bp_den {
        bp_mod = chain_mod(bp_mod, item_bp_num, item_bp_den);
    }
    if same_move_gem_type == Some(move_type) {
        bp_mod = chain_mod(bp_mod, 5325, 4096);
    }

    let (terrain_bp_num, terrain_bp_den) =
        terrain_base_power_modifier(battle, attacker, defender, move_type, move_id.as_str());
    if terrain_bp_num != terrain_bp_den {
        bp_mod = chain_mod(bp_mod, terrain_bp_num, terrain_bp_den);
    }
    if move_id.as_str() == "expandingforce"
        && battle.field.terrain == Terrain::PsychicTerrain
        && is_grounded(attacker)
    {
        bp_mod = chain_mod(bp_mod, 3, 2);
    }

    // Gen 6+ crit rule: attacker ignores negative atk/spa boosts, defender
    // ignores positive def/spd boosts. Both stat values (normal and
    // crit-adjusted) are computed so max/max_crit see the right stat.
    //
    // Move overrides:
    //  - Foul Play: defender's stats and boost stage as the attacker.
    //  - Body Press: Def as offensive stat.
    //  - Psyshock / Psystrike / Secret Sword: target's Def instead of SpD.
    let mid_lc = move_id.as_str();
    let override_off_target = matches!(mid_lc, "foulplay");
    let off_stat_override_def = matches!(mid_lc, "bodypress");
    let def_stat_override_def = matches!(mid_lc, "psyshock" | "psystrike" | "secretsword");
    let wonder_room_active = battle.field.has_pseudo_weather(&ID_WONDERROOM);

    let off_src: &Pokemon = if override_off_target {
        defender
    } else {
        attacker
    };

    // Stance Change: Shield-forme Aegislash using a damaging move
    // recalculates offensive stats from Blade forme's base stats
    // (Atk/SpA 140 vs Shield's 50) before damage calc.
    let stance_change_blade_state: Option<(StatsTable, PokemonTypes)> =
        if attacker.ability.as_str() == "stancechange"
            && (attacker.species.id.as_str() == "aegislash"
                || attacker.species.name.contains("Shield"))
            && move_data.category != Category::Status
        {
            let blade_id = Id::new("aegislashblade");
            if let Some(blade_species) = battle.dex.get_species(&blade_id) {
                let new_stats = if battle.use_vanilla_stats {
                    crate::stats::calc_all_stats_vanilla(
                        &blade_species.base_stats,
                        &attacker.set.evs,
                        &attacker.set.ivs,
                        attacker.set.nature,
                        battle.vanilla_level,
                    )
                } else {
                    crate::stats::calc_all_stats(
                        &blade_species.base_stats,
                        &attacker.set.evs,
                        attacker.set.nature,
                        false,
                    )
                };
                Some((new_stats, blade_species.types.iter().copied().collect()))
            } else {
                None
            }
        } else {
            None
        };

    let atk_raw: u32 = if off_stat_override_def {
        if let Some((ref blade, _)) = stance_change_blade_state {
            if !override_off_target {
                blade.def as u32
            } else {
                current_unboosted_battle_stat(off_src, StatName::Def) as u32
            }
        } else {
            current_unboosted_battle_stat(off_src, StatName::Def) as u32
        }
    } else if let Some((ref blade, _)) = stance_change_blade_state {
        // Blade-forme offensive stat applies only when the attacker is
        // the actual source, not when Foul Play overrides.
        if !override_off_target {
            match move_data.category {
                Category::Physical => blade.atk as u32,
                Category::Special => blade.spa as u32,
                Category::Status => unreachable!("checked above"),
            }
        } else {
            match move_data.category {
                Category::Physical => current_unboosted_battle_stat(off_src, StatName::Atk) as u32,
                Category::Special => current_unboosted_battle_stat(off_src, StatName::SpA) as u32,
                Category::Status => unreachable!("checked above"),
            }
        }
    } else {
        match move_data.category {
            Category::Physical => current_unboosted_battle_stat(off_src, StatName::Atk) as u32,
            Category::Special => current_unboosted_battle_stat(off_src, StatName::SpA) as u32,
            Category::Status => unreachable!("checked above"),
        }
    };
    let def_raw: u32 = if def_stat_override_def {
        if wonder_room_active {
            current_unboosted_battle_stat(defender, StatName::SpD) as u32
        } else {
            current_unboosted_battle_stat(defender, StatName::Def) as u32
        }
    } else {
        match move_data.category {
            Category::Physical => {
                if wonder_room_active {
                    current_unboosted_battle_stat(defender, StatName::SpD) as u32
                } else {
                    current_unboosted_battle_stat(defender, StatName::Def) as u32
                }
            }
            Category::Special => {
                if wonder_room_active {
                    current_unboosted_battle_stat(defender, StatName::Def) as u32
                } else {
                    current_unboosted_battle_stat(defender, StatName::SpD) as u32
                }
            }
            Category::Status => unreachable!("checked above"),
        }
    };

    let mut atk_stage: i8 = if off_stat_override_def {
        off_src.boosts.def
    } else {
        match move_data.category {
            Category::Physical => off_src.boosts.atk,
            Category::Special => off_src.boosts.spa,
            Category::Status => 0,
        }
    };
    let mut def_stage: i8 = if def_stat_override_def {
        defender.boosts.def
    } else {
        match move_data.category {
            Category::Physical => defender.boosts.def,
            Category::Special => defender.boosts.spd,
            Category::Status => 0,
        }
    };

    if !override_off_target {
        if let Some(delta) = source_boost_delta {
            let extra = if off_stat_override_def {
                delta.def
            } else {
                match move_data.category {
                    Category::Physical => delta.atk,
                    Category::Special => delta.spa,
                    Category::Status => 0,
                }
            };
            atk_stage = (atk_stage + extra).clamp(-6, 6);
        }
    }
    if let Some(delta) = target_boost_delta {
        let extra = if def_stat_override_def {
            delta.def
        } else {
            match move_data.category {
                Category::Physical => delta.def,
                Category::Special => delta.spd,
                Category::Status => 0,
            }
        };
        def_stage = (def_stage + extra).clamp(-6, 6);
    }

    // Unaware: zeroes the opponent's atk/def boost stages.
    let attacker_unaware = attacker.ability.as_str() == "unaware";
    let defender_unaware = defender.ability.as_str() == "unaware" && defender_ability_effective;
    if defender_unaware {
        atk_stage = 0;
    }
    if attacker_unaware {
        def_stage = 0;
    }

    // Sacred Sword, Chip Away, Darkest Lariat, etc.
    if move_data.ignore_defensive {
        def_stage = 0;
    } else if move_data.ignore_positive_defensive && def_stage > 0 {
        def_stage = 0;
    }

    let mut atk_normal = apply_stat_stage(atk_raw, atk_stage);
    let mut def_normal = apply_stat_stage(def_raw, def_stage);
    let mut atk_crit = apply_stat_stage(atk_raw, atk_stage.max(0));
    let mut def_crit = apply_stat_stage(def_raw, def_stage.min(0));
    let attack_stat_name = if off_stat_override_def {
        StatName::Def
    } else {
        match move_data.category {
            Category::Physical => StatName::Atk,
            Category::Special => StatName::SpA,
            Category::Status => StatName::Atk,
        }
    };
    let defense_stat_name = if def_stat_override_def {
        StatName::Def
    } else {
        match move_data.category {
            Category::Physical => StatName::Def,
            Category::Special => StatName::SpD,
            Category::Status => StatName::Def,
        }
    };

    let (paradox_atk_num, paradox_atk_den) =
        paradox_stat_modifier(battle, source, attack_stat_name);
    atk_normal = ((atk_normal as u64 * paradox_atk_num) / paradox_atk_den) as u32;
    atk_crit = ((atk_crit as u64 * paradox_atk_num) / paradox_atk_den) as u32;

    let (paradox_def_num, paradox_def_den) =
        paradox_stat_modifier(battle, target, defense_stat_name);
    def_normal = ((def_normal as u64 * paradox_def_num) / paradox_def_den) as u32;
    def_crit = ((def_crit as u64 * paradox_def_num) / paradox_def_den) as u32;

    // Huge Power, Pure Power, Gorilla Tactics, Guts, type-boost,
    // pinch abilities.
    let (atk_num, atk_den) = attacker_ability_stat_modifier(
        battle,
        source,
        attacker,
        move_data,
        move_type,
        weather,
        battle.field.terrain,
    );
    atk_normal = ((atk_normal as u64 * atk_num) / atk_den) as u32;
    atk_crit = ((atk_crit as u64 * atk_num) / atk_den) as u32;
    let (ruin_atk_num, ruin_atk_den) =
        ruin_offensive_stat_modifier(battle, source, move_data.category);
    atk_normal = ((atk_normal as u64 * ruin_atk_num) / ruin_atk_den) as u32;
    atk_crit = ((atk_crit as u64 * ruin_atk_num) / ruin_atk_den) as u32;

    // Flash Fire: 1.5x Fire stat boost when the volatile is active.
    if move_type == PokemonType::Fire
        && attacker
            .volatiles
            .contains_key(&*ID_FLASHFIRE)
    {
        atk_normal = (atk_normal as u64 * 3 / 2) as u32;
        atk_crit = (atk_crit as u64 * 3 / 2) as u32;
    }

    // Charge volatile: 2x BP for Electric moves. Applied as a BP modifier
    // so truncation order is consistent with the rest of the chain. The
    // volatile is consumed after the move resolves.
    if move_type == PokemonType::Electric && attacker.has_volatile(&ID_CHARGE) {
        bp_mod = chain_mod(bp_mod, 2, 1);
    }
    if bp_mod != CHAIN_MOD_IDENT {
        bp = apply_mod(bp, bp_mod);
    }

    // Choice Band / Choice Specs apply as a stat modifier, not a damage
    // modifier, so truncation order matches.
    if attacker.item.as_str() == "choiceband" && move_data.category == Category::Physical {
        atk_normal = (atk_normal as u64 * 3 / 2) as u32;
        atk_crit = (atk_crit as u64 * 3 / 2) as u32;
    } else if attacker.item.as_str() == "choicespecs" && move_data.category == Category::Special {
        atk_normal = (atk_normal as u64 * 3 / 2) as u32;
        atk_crit = (atk_crit as u64 * 3 / 2) as u32;
    }
    if attacker.item.as_str() == "lightball"
        && attacker.species.base_species_name() == "Pikachu"
        && matches!(move_data.category, Category::Physical | Category::Special)
    {
        atk_normal *= 2;
        atk_crit *= 2;
    }

    // Thick Fat, Heatproof, Purifying Salt, Water Bubble defender-side
    // — applied to the attacker's stat.
    if defender_ability_effective {
        let (src_num, src_den) = defender_source_stat_modifier(defender, move_data, move_type);
        if src_num != src_den {
            atk_normal = ((atk_normal as u64 * src_num) / src_den) as u32;
            atk_crit = ((atk_crit as u64 * src_num) / src_den) as u32;
        }
    }

    // Fur Coat, Marvel Scale, Grass Pelt. Keyed off the effective
    // defensive stat (not the move category) so Psyshock-style moves
    // receive the correct modifier.
    if defender_ability_effective {
        let (def_num, def_den) = defender_def_stat_modifier(defender, defense_stat_name, battle);
        if def_num != def_den {
            def_normal = ((def_normal as u64 * def_num) / def_den) as u32;
            def_crit = ((def_crit as u64 * def_num) / def_den) as u32;
        }
    }
    let (ruin_def_num, ruin_def_den) =
        ruin_defensive_stat_modifier(battle, target, defense_stat_name);
    def_normal = ((def_normal as u64 * ruin_def_num) / ruin_def_den) as u32;
    def_crit = ((def_crit as u64 * ruin_def_num) / ruin_def_den) as u32;

    let (item_def_num, item_def_den) =
        defender_item_def_stat_modifier(battle, target, defender, defense_stat_name);
    if item_def_num != item_def_den {
        def_normal = ((def_normal as u64 * item_def_num) / item_def_den) as u32;
        def_crit = ((def_crit as u64 * item_def_num) / item_def_den) as u32;
    }

    // Sandstorm: Rock types get 1.5x SpD.
    if weather == Weather::Sandstorm
        && defense_stat_name == StatName::SpD
        && defender.types.contains(&PokemonType::Rock)
    {
        def_normal = (def_normal as u64 * 3 / 2) as u32;
        def_crit = (def_crit as u64 * 3 / 2) as u32;
    }
    // Snow: Ice types get 1.5x Def.
    if weather == Weather::Snow
        && defense_stat_name == StatName::Def
        && defender.types.contains(&PokemonType::Ice)
    {
        def_normal = (def_normal as u64 * 3 / 2) as u32;
        def_crit = (def_crit as u64 * 3 / 2) as u32;
    }

    // Burn applies as `modify(baseDamage, 0.5)` late in the chain-mod
    // pipeline below, not on the stat. Facade and Guts are exempt.
    let guts_exempt = attacker.ability.as_str() == "guts";
    let burn_halves = attacker.status == crate::types::StatusCondition::Brn
        && move_data.category == Category::Physical
        && move_id.as_str() != "facade"
        && !guts_exempt;

    // Solar Power: SpA 1.5x in sun. Residual damage is handled at EoT.
    if attacker.ability.as_str() == "solarpower"
        && move_data.category == Category::Special
        && matches!(
            battle.field.weather,
            Weather::SunnyDay | Weather::DesolateLand
        )
    {
        atk_normal = atk_normal * 3 / 2;
        atk_crit = atk_crit * 3 / 2;
    }

    // Desolate Land vanishes Water moves; Primordial Sea vanishes Fire.
    // Returns None so the caller emits an empty branch (move fizzles).
    if weather == Weather::DesolateLand && move_type == PokemonType::Water {
        return None;
    }
    if weather == Weather::PrimordialSea && move_type == PokemonType::Fire {
        return None;
    }

    // Base damage uses nested 32-bit truncation:
    //   tr(tr(tr(tr(2*L/5 + 2) * BP * A) / D) / 50)
    // The trailing `+ 2` from the canonical formula happens at the top
    // of the modifyDamage pipeline below, not here.
    let lvl_term: u64 = 2 * level as u64 / 5 + 2;
    let base_damage_raw = |atk: u32, def: u32| -> u32 {
        let def = def.max(1) as u64;
        let s1 = (lvl_term.wrapping_mul(bp as u64).wrapping_mul(atk as u64)) & 0xFFFF_FFFF;
        let s2 = (s1 / def) & 0xFFFF_FFFF;
        let s3 = (s2 / 50) & 0xFFFF_FFFF;
        s3 as u32
    };
    let base_dmg_normal = base_damage_raw(atk_normal, def_normal);
    let base_dmg_crit = base_damage_raw(atk_crit, def_crit);

    // modifyDamage pipeline order (4096 fixed-point for modify/chainModify,
    // direct tr(x * k) for the rest):
    //   1. baseDamage += 2
    //   2. spread / parental-bond modifier  (singles: skipped)
    //   3. weather modifier                 (chain-mod)
    //   4. crit                             (direct tr(d * 1.5))
    //   5. random factor                    (caller enumerates rolls)
    //   6. STAB                             (single modify)
    //   7. type effectiveness               (direct *2 / tr(/2))
    //   8. burn                             (single modify)
    //   9. final ModifyDamage event         (chain-mod stack)

    // STAB: 1.5x (2x with Adaptability). Protean / Libero grant STAB on
    // every move post type-change (gated to once-per-switch-in by the
    // libero volatile).
    let protean_active = matches!(attacker.ability.as_str(), "protean" | "libero")
        && !attacker.has_volatile(&ID_LIBERO)
        && move_type != PokemonType::Unknown;
    let move_matches_original_type =
        attacker.species.types.contains(&move_type);
    let retained_tera_stab = attacker.terastallized.is_some() && move_matches_original_type;
    let stance_change_types = stance_change_blade_state.as_ref().and_then(|(_, types)| {
        if attacker.terastallized.is_none() {
            Some(types)
        } else {
            None
        }
    });
    let attacker_types_for_stab = stance_change_types.unwrap_or(&attacker.types);
    let move_matches_current_type =
        attacker_types_for_stab.contains(&move_type);
    let has_stab = protean_active
        || move_matches_current_type
        || retained_tera_stab;
    // Dual-typed STAB: 2.0x when the attacker tera'd into one of its
    // original types (move type matches tera type AND species type).
    // Adaptability bumps to 2.25x.
    let dual_typed_stab =
        attacker.terastallized == Some(move_type) && move_matches_original_type;
    let adaptability = attacker.ability.as_str() == "adaptability"
        && (move_matches_current_type || attacker.terastallized == Some(move_type));
    let (stab_num, stab_den): (u64, u64) = match (has_stab, dual_typed_stab, adaptability) {
        (false, _, _) => (1, 1),
        (true, true, true) => (9, 4),
        (true, true, false) => (2, 1),
        (true, false, true) => (2, 1),
        (true, false, false) => (3, 2),
    };

    let is_se = eff_mult > 1.0;
    let is_resist = eff_mult < 1.0;

    // Integer typeMod exponent. `eff_mult` is in {0.25, 0.5, 1, 2, 4};
    // 0.0 was already filtered out above.
    let type_mod: i32 = if eff_mult >= 4.0 {
        2
    } else if eff_mult >= 2.0 {
        1
    } else if eff_mult >= 1.0 {
        0
    } else if eff_mult >= 0.5 {
        -1
    } else {
        -2
    };

    // Reflect halves physical, Light Screen halves special, Aurora Veil
    // halves either. Doubles uses 2732/4096 (~0.667). Crits and
    // Infiltrator bypass.
    let infiltrator = attacker.ability.as_str() == "infiltrator";
    let defender_side_idx = target.side;
    let screen_mod_k: Option<u64> = if infiltrator {
        None
    } else {
        let sc = &battle.sides[defender_side_idx].side_conditions;
        let has_reflect = sc.contains_key(&*ID_REFLECT);
        let has_lightscreen = sc.contains_key(&*ID_LIGHTSCREEN);
        let has_auroraveil = sc.contains_key(&*ID_AURORAVEIL);
        let applies = match move_data.category {
            Category::Physical => has_reflect || has_auroraveil,
            Category::Special => has_lightscreen || has_auroraveil,
            Category::Status => false,
        };
        if applies {
            let doubles = battle.game_type != crate::types::GameType::Singles;
            Some(if doubles { 2732u64 } else { 2048u64 })
        } else {
            None
        }
    };

    // Build the single final ModifyDamage chain-mod. Screens don't
    // apply on crits, so `is_crit_scope` gates them.
    let build_final_mod = |is_crit_scope: bool| -> u64 {
        let mut m = CHAIN_MOD_IDENT;

        let (anum, aden) = attacker_ability_damage_modifier(
            battle, source, attacker, move_data, move_type, is_se, is_resist, weather,
        );
        if anum != aden {
            m = chain_mod(m, anum, aden);
        }

        // Sniper: 1.5x on crit, chained with the other ModifyDamage
        // modifiers (Multiscale, Life Orb, etc.).
        if is_crit_scope && pokemon_has_effective_ability(battle, source, "sniper") {
            m = chain_mod(m, 3, 2);
        }

        let (inum, iden) =
            attacker_item_damage_modifier(battle, source, attacker, move_data.category, move_type);
        if inum != iden {
            m = chain_mod(m, inum, iden);
        }

        if defender_ability_effective {
            let (dnum, dden) = defender_ability_damage_modifier(
                defender,
                move_data,
                move_type,
                is_se,
                defender_hp,
            );
            if dnum != dden {
                m = chain_mod(m, dnum, dden);
            }
        }

        // Friend Guard (doubles): defender's ally reduces incoming damage
        // to 75%. Breakable — Mold Breaker / Turboblaze / Teravolt skip.
        if battle.game_type != crate::types::GameType::Singles {
            let attacker_has_mold_breaker = matches!(
                battle.get_pokemon(source).ability.as_str(),
                "moldbreaker" | "turboblaze" | "teravolt"
            );
            let has_friend_guard = !attacker_has_mold_breaker
                && if let Some(spread_allies) = spread_friend_guard_allies {
                    spread_allies
                        .iter()
                        .any(|ally| ally.side == target.side && ally.index != target.index)
                } else {
                    battle.sides[target.side]
                        .active
                        .iter()
                        .filter_map(|a| *a)
                        .filter(|&idx| idx != target.index)
                        .any(|idx| {
                            let ally = &battle.sides[target.side].pokemon[idx];
                            !ally.fainted && ally.ability.as_str() == "friendguard"
                        })
                };
            if has_friend_guard {
                m = chain_mod(m, 3072, 4096);
            }
        }

        if !ignore_defender_item_damage_modifier {
            let (dinum, diden) = defender_item_damage_modifier(
                battle,
                target,
                defender,
                move_type,
                is_se,
                hit_goes_to_substitute,
            );
            if dinum != diden {
                m = chain_mod(m, dinum, diden);
            }
        }

        if is_se && attacker.item.as_str() == "expertbelt" {
            m = chain_mod(m, 4915, 4096);
        }

        // 2x damage when the opposing charge move can punish mid-charge:
        //   Dig    + Earthquake / Magnitude
        //   Fly    + Gust / Twister
        //   Dive   + Surf / Whirlpool
        if (matches!(move_id.as_str(), "earthquake" | "magnitude")
            && defender.has_volatile(&ID_DIG))
            || (matches!(move_id.as_str(), "gust" | "twister")
                && defender.has_volatile(&ID_FLY))
            || (matches!(move_id.as_str(), "surf" | "whirlpool")
                && defender.has_volatile(&ID_DIVE))
        {
            m = chain_mod(m, 2, 1);
        }

        if !is_crit_scope {
            if let Some(k) = screen_mod_k {
                m = chain_mod(m, k, 4096);
            }
        }

        m
    };
    let final_mod_nocrit = build_final_mod(false);
    let final_mod_crit = build_final_mod(true);

    // STAB and burn are direct `modify` calls: `tr(num * 4096 / den)`
    // applied once. Weather goes through the chain-mod accumulator,
    // which rounds differently — preserve via `chain_mod(IDENT, ...)`.
    let (wnum, wden) = weather_modifier(weather, move_type);
    let weather_mod = if wnum == wden {
        CHAIN_MOD_IDENT
    } else {
        chain_mod(CHAIN_MOD_IDENT, wnum, wden)
    };
    let stab_mod = if stab_num == stab_den {
        CHAIN_MOD_IDENT
    } else {
        single_mod(stab_num, stab_den)
    };
    let burn_mod = if burn_halves {
        single_mod(1, 2)
    } else {
        CHAIN_MOD_IDENT
    };

    let spread_mod = spread_modifier.map(|(num, den)| single_mod(num, den));
    let base_damage_mod = base_damage_modifier.map(|(num, den)| single_mod(num, den));
    let post_final_damage_mod = post_final_damage_modifier.map(|(num, den)| single_mod(num, den));

    let compute = |base: u32, is_crit: bool| -> u32 {
        let mut d = base.wrapping_add(2);
        if let Some(step2_mod) = base_damage_mod.or(spread_mod) {
            if step2_mod != CHAIN_MOD_IDENT {
                d = apply_mod(d, step2_mod);
            }
        }
        if weather_mod != CHAIN_MOD_IDENT {
            d = apply_mod(d, weather_mod);
        }
        if is_crit {
            d = (((d as u64) * 3) / 2) as u32;
        }
        if stab_mod != CHAIN_MOD_IDENT {
            d = apply_mod(d, stab_mod);
        }
        if type_mod > 0 {
            for _ in 0..type_mod {
                d = d.wrapping_mul(2);
            }
        } else if type_mod < 0 {
            for _ in 0..(-type_mod) {
                d /= 2;
            }
        }
        if burn_mod != CHAIN_MOD_IDENT {
            d = apply_mod(d, burn_mod);
        }
        let fm = if is_crit {
            final_mod_crit
        } else {
            final_mod_nocrit
        };
        if fm != CHAIN_MOD_IDENT {
            d = apply_mod(d, fm);
        }
        if let Some(pfm) = post_final_damage_mod {
            if pfm != CHAIN_MOD_IDENT {
                d = apply_mod(d, pfm);
            }
        }
        d
    };

    let max_no_crit = compute(base_dmg_normal, false);
    let max_crit = compute(base_dmg_crit, true);

    Some((max_no_crit.max(1), max_crit.max(1)))
}

/// Emit branches for a single damaging move hit:
/// - Miss (if accuracy < 100%): empty instructions, probability `1 - acc`.
/// - Hit outcomes: Damage + optional SetFainted, weighted by `config`.
///
/// Charge moves (Fly, Solar Beam, etc.) emit the charge-turn branch
/// directly; the release turn falls through to the normal hit path with
/// `RemoveVolatile` appended to every branch.
pub fn generate_hit_outcomes(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_id: &Id,
    config: &BranchConfig,
) -> Vec<StateInstructions> {
    generate_hit_outcomes_with_spread_modifier(
        battle, source, target, move_id, config, None, None, None, true, None,
    )
}

fn generate_hit_outcomes_with_spread_modifier(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_id: &Id,
    config: &BranchConfig,
    spread_modifier: Option<(u64, u64)>,
    spread_friend_guard_allies: Option<&[PokemonHandle]>,
    spread_aura_state: Option<SpreadAuraState>,
    apply_self_after_move_effects: bool,
    same_move_gem_type: Option<PokemonType>,
) -> Vec<StateInstructions> {
    {
        let attacker = battle.get_pokemon(source);
        if let Some(move_data) = battle.dex.get_move(move_id) {
            if move_blocked_by_throat_chop(attacker, move_data) {
                return generate_before_move_only_outcomes(
                    battle,
                    MoveExecutionContext::new(source, move_data, 0, config),
                    false,
                );
            }
            let spread_move = matches!(
                move_data.target,
                MoveTarget::AllAdjacent | MoveTarget::AllAdjacentFoes
            );
            if spread_move && battle.sides[target.side].has_side_condition(&ID_WIDEGUARD) {
                if move_fails_before_targeting_force_max(
                    battle, source, attacker, move_data, config,
                ) {
                    return generate_before_move_only_outcomes(
                        battle,
                        MoveExecutionContext::new(source, move_data, 0, config),
                        true,
                    );
                }
                let mut blocked = branch_with_percentage(1.0);
                append_self_destruct_damage_if_needed(battle, source, move_data, &mut blocked);
                return vec![blocked];
            }
        }
    }

    // Charge-move pre-processing. If the `twoturnmove` volatile is
    // present this is the release turn (fall through); otherwise it's
    // the charge turn (emit volatile, skip damage) unless Power Herb is
    // held or Solar Beam/Blade is in sun.
    if let Some(kind) = is_charge_move(move_id.as_str()) {
        let attacker = battle.get_pokemon(source);
        let is_release_turn = attacker.has_volatile(&ID_TWOTURNMOVE);
        if is_release_turn {
            // Release turn: run the normal damage path, then append
            // cleanup so both volatiles (twoturnmove + per-move id) are
            // removed on every outcome (hit, miss, protect, immune).
            let mut out = generate_hit_outcomes_inner(
                battle,
                source,
                target,
                move_id,
                config,
                spread_modifier,
                spread_friend_guard_allies,
                spread_aura_state,
                None,
                apply_self_after_move_effects,
                false,
                same_move_gem_type,
            );
            for si in out.iter_mut() {
                append_charge_release_cleanup(battle, source, move_id, si);
            }
            return out;
        }
        // Turn 1: determine whether to skip the charge turn.
        let holds_power_herb = attacker.item.as_str() == "powerherb";
        let weather_skip = charge_move_weather_skips_turn(battle, source, move_id, kind);
        let charge_boost = charge_turn_boost(move_id.as_str());
        if holds_power_herb && !weather_skip {
            // Consume Power Herb, fire the attack this turn. Fall through
            // to the normal damage path (skip the inner charge-turn
            // emission). Emit the SetItem as a single branch wrapper: run
            // the inner flow, then prepend the item consumption only to
            // branches where the move actually executed and spent PP.
            let mut out = generate_hit_outcomes_inner(
                battle,
                source,
                target,
                move_id,
                config,
                spread_modifier,
                spread_friend_guard_allies,
                spread_aura_state,
                charge_boost,
                apply_self_after_move_effects,
                false,
                same_move_gem_type,
            );
            let prefix =
                power_herb_charge_prefix_instructions(battle, source, attacker, charge_boost);
            let move_category = battle
                .dex
                .get_move(move_id)
                .expect("charge move data should exist")
                .category;
            for si in out.iter_mut() {
                // Skip calc_damage_range when cheaper checks already
                // prove the branch is not a pre-execution failure.
                let move_executed = !instruction_list_marks_pre_execution_failure_lazy(
                    &si.instruction_list,
                    source,
                    || {
                        move_failed_against_damage_immunity(
                            battle,
                            source,
                            target,
                            move_id,
                            move_category,
                        )
                    },
                );
                if move_executed {
                    prepend_instruction_slice(si, &prefix);
                }
            }
            return out;
        }
        if weather_skip {
            // Weather-skipped charge moves fire immediately, but the
            // charge-turn self boost (Electro Shot / Meteor Beam) still
            // happens before damage on that same turn.
            let failed_before_execution = battle.dex.get_move(move_id).is_some_and(|move_data| {
                move_fails_before_targeting_force_max(battle, source, attacker, move_data, config)
            });
            let mut out = generate_hit_outcomes_inner(
                battle,
                source,
                target,
                move_id,
                config,
                spread_modifier,
                spread_friend_guard_allies,
                spread_aura_state,
                charge_boost,
                apply_self_after_move_effects,
                false,
                same_move_gem_type,
            );
            if let Some(delta) = charge_boost {
                let prefix = charge_boost_prefix_instructions(battle, source, Some(delta));
                for si in out.iter_mut() {
                    if failed_before_execution {
                        continue;
                    }
                    prepend_instruction_slice(si, &prefix);
                }
            }
            return out;
        }
        let mut move_vol_state = crate::effect::EffectState::new(move_id.clone());
        if let Some(target_slot) = battle.sides[target.side].current_slot(target.index) {
            move_vol_state.set(
                "target_side",
                crate::effect::EffectValue::Int(target.side as i64),
            );
            move_vol_state.set(
                "target_slot",
                crate::effect::EffectValue::Int(target_slot as i64),
            );
        }
        // Charge turns run the same pre-move wake/thaw / flinch /
        // paralysis / confusion checks before the charge volatiles are
        // added.
        return generate_charge_turn_outcomes(
            battle,
            source,
            move_id,
            config,
            charge_boost,
            move_vol_state,
        );
    }

    generate_hit_outcomes_inner(
        battle,
        source,
        target,
        move_id,
        config,
        spread_modifier,
        spread_friend_guard_allies,
        spread_aura_state,
        None,
        apply_self_after_move_effects,
        false,
        same_move_gem_type,
    )
}

/// Assumes a single-turn move (or the release turn of a charge move
/// with the `twoturnmove` volatile already consumed). Callers handling
/// charge-move pre-processing should use `generate_hit_outcomes`.
fn generate_hit_outcomes_inner(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_id: &Id,
    config: &BranchConfig,
    spread_modifier: Option<(u64, u64)>,
    spread_friend_guard_allies: Option<&[PokemonHandle]>,
    spread_aura_state: Option<SpreadAuraState>,
    source_boost_delta: Option<crate::stats::BoostsTable>,
    apply_self_after_move_effects: bool,
    skip_sleep_before_move: bool,
    same_move_gem_type: Option<PokemonType>,
) -> Vec<StateInstructions> {
    if let Some(recharge) = generate_mustrecharge_outcome(battle, source) {
        return vec![recharge];
    }

    let base_move_data = match battle.dex.get_move(move_id) {
        Some(m) => m,
        None => {
            return vec![StateInstructions {
                percentage: 1.0,
                ..Default::default()
            }]
        }
    };
    let dynamic_move_data =
        dynamic_move_data_for_target(battle, source, target, move_id, base_move_data);
    let move_data = dynamic_move_data.as_ref().unwrap_or(base_move_data);

    // Fan-out is at most a handful of damage rolls (<=2-3 post-compression)
    // times optional crit / secondary / status / contact-ability branches.
    // Pre-size to 8 to skip the doubling-grow chain.
    let mut out: Vec<StateInstructions> = Vec::with_capacity(8);

    // Pre-move status checks. Order: sleep/freeze wake-thaw, flinch,
    // then move-specific gates like Taunt.
    let attacker = battle.get_pokemon(source);
    let pre_move_destiny_bond_clear = if move_id.as_str() != "destinybond" {
        attacker
            .volatiles
            .get(&ID_DESTINYBOND)
            .cloned()
            .map(|state| Instruction::RemoveVolatile {
                pokemon: source,
                id: ID_DESTINYBOND.clone(),
                state,
            })
    } else {
        None
    };
    let pre_execution_destiny_bond_clear = destiny_bond_clear_for_move_attempt(attacker, source);

    // Probability that the move executes at all.
    let mut execute_prob: f32 = 1.0;
    let force_max = config.force_max_damage;
    let sleep_usable = move_data.sleep_usable;

    // Snore and Sleep Talk only work while asleep or under Comatose.
    // Awake users still pass through pre-move volatile gates (confusion)
    // before the move-specific fail.
    let sleep_usable_awake_fail = sleep_usable
        && attacker.status != crate::types::StatusCondition::Slp
        && attacker.ability.as_str() != "comatose";

    // Sleep: status_state.data["time"] is the wake counter. onBeforeMove
    // decrements it; on <= 0 the pokemon wakes and the move proceeds.
    // Early Bird decrements twice. In force-max mode the counter is read
    // directly; otherwise a posterior wake probability is used.
    let mut pre_move_sleep_wake: Option<Instruction> = None;
    if !skip_sleep_before_move && attacker.status == crate::types::StatusCondition::Slp {
        if force_max {
            match deterministic_sleep_before_move_update(source, attacker) {
                PreMoveSleepUpdate::Wake(wake) => pre_move_sleep_wake = Some(wake),
                PreMoveSleepUpdate::StayAsleep(sleep_tick) => {
                    if sleep_usable {
                        // Snore / Sleep Talk execute while asleep; only
                        // the counter update is applied first.
                        pre_move_sleep_wake = Some(sleep_tick);
                    } else {
                        let mut stay_asleep = branch_with_percentage(1.0);
                        stay_asleep.push(sleep_tick);
                        append_optional_instruction(
                            &mut stay_asleep,
                            &pre_execution_destiny_bond_clear,
                        );
                        append_pre_execution_failure(&mut stay_asleep, source, attacker);
                        out.push(stay_asleep);
                        return out;
                    }
                }
            }
        } else {
            if sleep_usable {
                // Compressed mode: keep the move executable while
                // asleep without modeling the counter mutation.
            } else {
                // Posterior wake-on-this-attempt probability is
                // 1 / time. Stay-asleep branch decrements the counter;
                // wake branch proceeds without emitting SetStatus — the
                // next attempt re-evaluates.
                let wake_prob =
                    crate::engine::flow::pre_execution::sleep_wake_probability(attacker);
                if wake_prob < 1.0 {
                    let mut stay = branch_with_percentage((1.0 - wake_prob) * execute_prob);
                    stay.push(
                        crate::engine::flow::pre_execution::sleep_stay_asleep_decrement(
                            source, attacker,
                        ),
                    );
                    append_optional_instruction(&mut stay, &pre_move_destiny_bond_clear);
                    append_pre_execution_failure(&mut stay, source, attacker);
                    out.push(stay);
                }
                execute_prob *= wake_prob;
            }
        }
    }
    let sleep_usable_woke_up_fail = sleep_usable
        && attacker.ability.as_str() != "comatose"
        && matches!(
            pre_move_sleep_wake,
            Some(Instruction::SetStatus {
                new_status: crate::types::StatusCondition::None,
                ..
            })
        );

    // Freeze: 20% thaw per turn (force_max always thaws). Defrost moves
    // are different: frz.onBeforeMove returns early and the cure happens
    // later in onModifyMove only if earlier gates (flinch) let the move
    // continue.
    let mut pre_move_cure: Option<Instruction> = None;
    let mut defrost_move_cure: Option<Instruction> = None;
    if attacker.status == crate::types::StatusCondition::Frz {
        let cure = freeze_cure_instruction(source, attacker);
        let burn_up_without_fire =
            move_id.as_str() == "burnup" && !attacker.types.contains(&PokemonType::Fire);
        if move_data.flags.defrost && !burn_up_without_fire {
            defrost_move_cure = Some(cure);
        } else if force_max {
            pre_move_cure = Some(cure);
        } else {
            let thaw_prob = 0.20;
            let mut stay_frozen = branch_with_percentage((1.0 - thaw_prob) * execute_prob);
            append_optional_instruction(&mut stay_frozen, &pre_execution_destiny_bond_clear);
            out.push(stay_frozen);
            execute_prob *= thaw_prob;
        }
    }

    if attacker.has_volatile(&ID_FLINCH) {
        let mut fail = pre_execution_fail_branch(
            execute_prob,
            source,
            attacker,
            &pre_move_cure,
            &pre_move_sleep_wake,
            &pre_execution_destiny_bond_clear,
        );
        append_steadfast_on_flinch(battle, source, &mut fail);
        append_charge_consumption_after_electric_move(
            battle,
            source,
            &move_data.id,
            move_data,
            &mut fail,
        );
        out.push(fail);
        return out;
    }

    let releasing_charge_move = is_charge_move(move_id.as_str()).is_some()
        && attacker.has_volatile(&ID_TWOTURNMOVE);
    if !releasing_charge_move && selected_move_has_no_pp(attacker, move_id) {
        push_pre_execution_fail_branch(
            &mut out,
            execute_prob,
            source,
            attacker,
            &pre_move_cure,
            &pre_move_sleep_wake,
            &None,
        );
        return out;
    }

    // Throat Chop fails the move flatly, but resolves after wake/thaw
    // handlers — those state updates still apply on the fail branch.
    if attacker.has_volatile(&ID_THROATCHOP) && move_data.flags.sound {
        let mut fail = pre_execution_fail_branch(
            execute_prob,
            source,
            attacker,
            &pre_move_cure,
            &pre_move_sleep_wake,
            &None,
        );
        append_charge_consumption_after_electric_move(
            battle,
            source,
            &move_data.id,
            move_data,
            &mut fail,
        );
        out.push(fail);
        return out;
    }

    if let Some(required_type) = match move_id.as_str() {
        "burnup" => Some(PokemonType::Fire),
        "doubleshock" => Some(PokemonType::Electric),
        _ => None,
    } {
        if !attacker.get_effective_types().contains(&required_type) {
            let mut fail = pre_execution_fail_branch(
                execute_prob,
                source,
                attacker,
                &pre_move_cure,
                &pre_move_sleep_wake,
                &None,
            );
            // PP is deducted before onTry runs, so a type-stripped
            // Burn Up / Double Shock still costs a PP even though it
            // just prints "But it failed!".
            append_move_pp_use_instructions(&mut fail, attacker, source, &move_data.id);
            out.push(fail);
            return out;
        }
    }

    if attacker.has_volatile(&ID_TAUNT) && move_data.category == crate::types::Category::Status {
        let mut fail = pre_execution_fail_branch(
            execute_prob,
            source,
            attacker,
            &pre_move_cure,
            &pre_move_sleep_wake,
            &pre_move_destiny_bond_clear,
        );
        append_charge_consumption_after_electric_move(
            battle,
            source,
            &move_data.id,
            move_data,
            &mut fail,
        );
        out.push(fail);
        return out;
    }

    if move_blocked_by_heal_block(attacker, move_data) {
        out.push(generate_heal_block_fail_outcome(
            battle,
            source,
            move_data,
            execute_prob,
            pre_move_cure.clone(),
            pre_move_sleep_wake.clone(),
            pre_move_destiny_bond_clear.clone(),
        ));
        return out;
    }

    if move_blocked_by_imprison(battle, source, &move_data.id) {
        let mut fail = pre_execution_fail_branch(
            execute_prob,
            source,
            attacker,
            &pre_move_cure,
            &pre_move_sleep_wake,
            &pre_move_destiny_bond_clear,
        );
        append_charge_consumption_after_electric_move(
            battle,
            source,
            &move_data.id,
            move_data,
            &mut fail,
        );
        out.push(fail);
        return out;
    }

    let pre_move_status_update = pre_move_cure
        .as_ref()
        .or(defrost_move_cure.as_ref())
        .or(pre_move_sleep_wake.as_ref());

    // Protean / Libero: change attacker's type to the move's type
    // before hitting (gated to once-per-switch-in by the "libero"
    // volatile). STAB is granted in calc_damage_range; here we emit
    // the SetTypes + AddVolatile instructions.
    let protean_instructions =
        protean_instructions_for_move_use(battle, source, move_id, move_data);
    let metronome_instructions =
        metronome_state_update_instructions(source, attacker, move_data, battle.turn);

    let prepend_pre_move_updates_full =
        |branches: &mut Vec<StateInstructions>, skip_protean_branches: usize| {
            prepend_pre_move_updates(
                branches,
                &pre_move_cure,
                &defrost_move_cure,
                &pre_move_sleep_wake,
                &pre_move_destiny_bond_clear,
                &protean_instructions,
                skip_protean_branches,
            );
            if !metronome_instructions.is_empty() {
                for branch in branches.iter_mut().skip(skip_protean_branches) {
                    prepend_instruction_slice(branch, &metronome_instructions);
                }
            }
        };

    // Confusion: 33% self-hit (always under force_max).
    let mut confusion_self_hit_branches = 0usize;
    if attacker.has_volatile(&ID_CONFUSION) {
        let self_hit_prob = if force_max { 1.0 } else { 0.33 };
        let self_hit = confusion_self_hit_branch(
            battle,
            source,
            move_id,
            move_data,
            self_hit_prob * execute_prob,
            force_max,
        );
        out.push(self_hit);
        confusion_self_hit_branches = 1;
        execute_prob *= 1.0 - self_hit_prob;
        if force_max {
            // Confusion always self-hits — return immediately with the
            // self-hit branch. Protean/Libero run from the move's
            // prepare-hit hook, so they do not fire here.
            prepend_pre_execution_status_updates(
                &mut out,
                &pre_move_cure,
                &pre_move_sleep_wake,
                &pre_move_destiny_bond_clear,
            );
            return out;
        }
    }

    // Focus Punch lostFocus runs AFTER confusion's priority-3 handler —
    // confusion's self-hit branch above must already be emitted so a
    // confused Focus Punch user takes self-damage instead of silently
    // canceling.
    if move_id.as_str() == "focuspunch"
        && attacker
            .volatiles
            .get(&ID_FOCUSPUNCH)
            .and_then(|state| state.get("lostFocus"))
            .and_then(crate::effect::EffectValue::as_bool)
            == Some(true)
    {
        // Focus Punch aborts before deductPP and before lastMove is
        // recorded — skip both. Encore onTry then sees no prior move
        // and fails cleanly next turn.
        let mut fail = branch_with_percentage(execute_prob);
        append_pre_move_fail_updates(
            &mut fail,
            &pre_move_cure,
            &pre_move_sleep_wake,
            &pre_execution_destiny_bond_clear,
        );
        append_pre_execution_failure(&mut fail, source, attacker);
        out.push(fail);
        prepend_pre_move_updates_full(&mut out, confusion_self_hit_branches);
        return out;
    }

    if move_fails_before_targeting_due_to_field(battle, move_data) {
        let mut fail = branch_with_percentage(execute_prob);
        append_pre_execution_failure(&mut fail, source, attacker);
        out.push(fail);
        prepend_pre_execution_status_updates(
            &mut out,
            &pre_move_cure,
            &pre_move_sleep_wake,
            &pre_move_destiny_bond_clear,
        );
        return out;
    }

    if move_id.as_str() == "lastresort" && !last_resort_requirements_met(attacker) {
        let mut fail =
            branch_with_pre_move_status_updates(execute_prob, &pre_move_cure, &pre_move_sleep_wake);
        append_move_pp_use_instructions(&mut fail, attacker, source, &move_data.id);
        append_pre_execution_failure(&mut fail, source, attacker);
        return vec![fail];
    }

    // Fake Out / First Impression: only on the first action since
    // switching in.
    if matches!(move_id.as_str(), "fakeout" | "firstimpression")
        && first_turn_only_move_unusable(battle, attacker) {
            let fail = branch_with_pre_move_status_updates(
                execute_prob,
                &pre_move_cure,
                &pre_move_sleep_wake,
            );
            return vec![fail];
        }

    if sleep_usable_awake_fail || sleep_usable_woke_up_fail {
        let mut fail =
            branch_with_pre_move_status_updates(execute_prob, &pre_move_cure, &pre_move_sleep_wake);
        append_optional_instruction(&mut fail, &pre_execution_destiny_bond_clear);
        append_move_pp_use_instructions(&mut fail, attacker, source, &move_data.id);
        // Stance Change normally runs in setActiveMove before onTry
        // rejects Snore/Sleep Talk on an awake user. With force_max,
        // a paralyzed / attracted user skips setActiveMove entirely —
        // skip the forme change in that case.
        let skip_forme_for_full_block = force_max
            && (attacker.status == crate::types::StatusCondition::Par
                || attacker.has_volatile(&ID_ATTRACT));
        if !skip_forme_for_full_block {
            for inst in stance_change_instructions_for_move_use(battle, source, move_data) {
                fail.push(inst);
            }
        }
        append_pre_execution_failure(&mut fail, source, attacker);
        out.push(fail);
        return out;
    }

    // Paralysis: 25% full-para. Confusion is checked first — a
    // deterministic confusion self-hit prevents the full-para branch.
    if attacker.status == crate::types::StatusCondition::Par {
        if force_max {
            let mut full_para = branch_with_percentage(1.0);
            append_optional_instruction(&mut full_para, &pre_execution_destiny_bond_clear);
            append_pre_execution_failure(&mut full_para, source, attacker);
            out.push(full_para);
            return out;
        }
        let fp_prob = 0.25;
        out.push(branch_with_percentage(fp_prob * execute_prob));
        execute_prob *= 1.0 - fp_prob;
    }

    // Attract: 50% immobilization chance (always under force_max).
    if attacker.has_volatile(&ID_ATTRACT) {
        let immobilized_prob = if force_max { 1.0 } else { 0.5 };
        let mut immobilized = branch_with_percentage(immobilized_prob * execute_prob);
        append_pre_execution_failure(&mut immobilized, source, attacker);
        out.push(immobilized);
        execute_prob *= 1.0 - immobilized_prob;
        if force_max {
            prepend_pre_move_updates_full(&mut out, confusion_self_hit_branches);
            return out;
        }
    }

    if move_id.as_str() == "belch" && !pokemon_has_eaten_berry_for_belch(battle, attacker) {
        let mut fail =
            branch_with_pre_move_status_updates(execute_prob, &pre_move_cure, &pre_move_sleep_wake);
        append_optional_instruction(&mut fail, &pre_execution_destiny_bond_clear);
        append_pre_execution_failure(&mut fail, source, attacker);
        out.push(fail);
        prepend_pre_move_updates_full(&mut out, confusion_self_hit_branches);
        return out;
    }

    // Spit Up / Swallow fail before targeting when no Stockpile is up.
    if matches!(move_id.as_str(), "spitup" | "swallow")
        && !battle
            .get_pokemon(source)
            .volatiles
            .contains_key(&*ID_STOCKPILE)
    {
        let mut fail =
            branch_with_pre_move_status_updates(execute_prob, &pre_move_cure, &pre_move_sleep_wake);
        append_optional_instruction(&mut fail, &pre_execution_destiny_bond_clear);
        append_pre_execution_failure(&mut fail, source, attacker);
        out.push(fail);
        prepend_pre_move_updates_full(&mut out, confusion_self_hit_branches);
        return out;
    }

    // Poltergeist's item check runs after pre-move status gates but
    // after Stance Change for an otherwise executable damaging move.
    if move_id.as_str() == "poltergeist" && battle.get_pokemon(target).item.is_empty() {
        let mut fail =
            branch_with_pre_move_status_updates(execute_prob, &pre_move_cure, &pre_move_sleep_wake);
        for inst in &stance_change_instructions_for_move_use(battle, source, move_data) {
            fail.push(inst.clone());
        }
        append_pre_execution_failure(&mut fail, source, attacker);
        out.push(fail);
        return out;
    }

    let stance_change_instrs = stance_change_instructions_for_move_use(battle, source, move_data);

    // Miss branch scaled by execute_prob so pre-move failure branches
    // sum cleanly with hit/miss. force_max collapses miss to 0.
    let accuracy_pct = modified_accuracy_percent(battle, source, target, move_data).unwrap_or(100);
    let hit_prob = if force_max {
        execute_prob
    } else {
        (accuracy_pct as f32 / 100.0).min(1.0) * execute_prob
    };
    let miss_prob = if force_max {
        0.0
    } else {
        (1.0 - (accuracy_pct as f32 / 100.0).min(1.0)) * execute_prob
    };
    if miss_prob > 0.0 {
        let mut miss = branch_with_stance_change(miss_prob, &stance_change_instrs);
        append_self_destruct_damage_if_needed(battle, source, move_data, &mut miss);
        append_mind_blown_recoil_if_needed(battle, source, move_data, &mut miss);
        if !move_data.ohko.is_ohko() {
            let src = battle.get_pokemon(source);
            if src.item.as_str() == "blunderpolicy" && !item_is_suppressed_now(battle, source) {
                miss.push(Instruction::consume_item(
                    source,
                    src.item.clone(),
                    src.last_item.clone(),
                ));
                let speed_boost = crate::stats::BoostsTable {
                    spe: 2,
                    ..Default::default()
                };
                emit_boost_instruction(battle, source, source, &speed_boost, &mut miss);
            }
        }
        append_charge_consumption_if_not_spread(
            battle,
            source,
            move_id,
            move_data,
            spread_modifier,
            &mut miss,
        );
        out.push(miss);
    }

    if move_data.flags.futuremove {
        let stance_change_instrs =
            stance_change_instructions_for_move_use(battle, source, move_data);
        let mut hit = branch_with_stance_change(hit_prob, &stance_change_instrs);
        append_future_move_slot_condition(battle, source, target, move_id, &mut hit);
        out.push(hit);
        prepend_pre_move_updates_full(&mut out, confusion_self_hit_branches);
        return out;
    }

    // Priority blocking: Armor Tail / Queenly Majesty / Dazzling /
    // Psychic Terrain. Mold Breaker (and Turboblaze / Teravolt) bypass
    // the ability-based blocks but NOT Psychic Terrain. Self-targeting
    // moves are never blocked.
    if move_blocked_by_priority_protection(battle, source, target, move_id, move_data) {
        let stance_change_instrs =
            stance_change_instructions_for_move_use(battle, source, move_data);
        let blocked = branch_with_stance_change(hit_prob, &stance_change_instrs);
        let mut blocked_out = vec![blocked];
        prepend_pre_move_updates_full(&mut blocked_out, 0);
        return blocked_out;
    }

    let target_protect_states = active_protective_volatiles(battle.get_pokemon(target));
    let target_protected = !target_protect_states.is_empty();
    let target_has_max_guard = target_protect_states
        .iter()
        .any(|(id, _)| id.as_str() == "maxguard");
    let source_ability = battle.get_pokemon(source).ability.as_str();
    let contact_ability_bypasses_protect = target_protected
        && move_data.flags.protect
        && move_data.flags.contact
        && matches!(source_ability, "unseenfist" | "piercingdrill");
    let move_breaks_protect = move_data.breaks_protect
        || matches!(
            move_id.as_str(),
            "feint" | "phantomforce" | "shadowforce" | "hyperspacefury" | "hyperspacehole"
        );
    // Max Guard blocks every move except a hardcoded bypass list; does
    // NOT require flags.protect.
    let move_bypasses_max_guard = matches!(
        move_id.as_str(),
        "acupressure"
            | "afteryou"
            | "allyswitch"
            | "aromatherapy"
            | "aromaticmist"
            | "coaching"
            | "confide"
            | "copycat"
            | "curse"
            | "decorate"
            | "doomdesire"
            | "feint"
            | "futuresight"
            | "gmaxoneblow"
            | "gmaxrapidflow"
            | "healbell"
            | "holdhands"
            | "howl"
            | "junglehealing"
            | "lifedew"
            | "meanlook"
            | "perishsong"
            | "playnice"
            | "powertrick"
            | "roar"
            | "roleplay"
            | "tearfullook"
    );
    // Side- and field-target moves (Spikes, Reflect, weather) call
    // addSideCondition / setWeather / setTerrain directly, so the
    // protected mon's Max Guard onTryHit never fires for them.
    let move_targets_side_or_field = matches!(
        move_data.target,
        crate::types::MoveTarget::FoeSide
            | crate::types::MoveTarget::AllySide
            | crate::types::MoveTarget::AllyTeam
            | crate::types::MoveTarget::All
    );
    let blocked_by_max_guard = target_has_max_guard
        && !move_bypasses_max_guard
        && !move_breaks_protect
        && !move_targets_side_or_field;
    let blocked_by_standard_protect = target_protected
        && move_data.flags.protect
        && !move_breaks_protect
        && !contact_ability_bypasses_protect;
    if blocked_by_standard_protect || blocked_by_max_guard {
        let mut hit = branch_with_stance_change(hit_prob, &stance_change_instrs);
        append_crash_damage_if_needed(battle, source, move_id, &mut hit);
        // Self-destruct KOs the user even when Protect blocks damage.
        append_self_destruct_damage_if_needed(battle, source, move_data, &mut hit);
        // Steel Beam / Mind Blown recoil still applies on a protected hit.
        append_mind_blown_recoil_if_needed(battle, source, move_data, &mut hit);
        // Contact vs protective variants:
        //   Spiky Shield: 1/8 max HP to attacker.
        //   King's Shield: -1 atk.
        //   Baneful Bunker: poison.
        //   Silk Trap: -1 spe.
        //   Obstruct: -2 def.
        if move_data.flags.contact {
            let tgt = battle.get_pokemon(target);
            let src = battle.get_pokemon(source);
            let spiky = tgt
                .volatiles
                .contains_key(&*ID_SPIKYSHIELD);
            let kings = tgt
                .volatiles
                .contains_key(&*ID_KINGSSHIELD);
            let baneful = tgt
                .volatiles
                .contains_key(&*ID_BANEFULBUNKER);
            let silk = tgt.has_volatile(&ID_SILKTRAP);
            let obstruct = tgt.has_volatile(&ID_OBSTRUCT);
            if spiky && src.ability.as_str() != "magicguard" {
                let dmg = (src.maxhp / 8).max(1).min(src.hp);
                if dmg > 0 {
                    hit.push(Instruction::Damage {
                        pokemon: source,
                        amount: dmg,
                    });
                    if dmg >= src.hp {
                        hit.push(Instruction::faint(
                            source,
                            battle.sides[source.side].current_slot(source.index),
                            src.boosts,
                        ));
                    }
                }
            }
            if kings {
                let atk_drop = crate::stats::BoostsTable {
                    atk: -1,
                    ..Default::default()
                };
                emit_boost_instruction(battle, source, target, &atk_drop, &mut hit);
            }
            if baneful {
                let poison = crate::types::StatusCondition::Psn;
                let blocked_by_safeguard = battle.sides[source.side]
                    .side_conditions
                    .contains_key(&ID_SAFEGUARD);
                let blocked_by_terrain =
                    is_grounded(src) && battle.field.terrain == crate::types::Terrain::MistyTerrain;
                let blocked_by_ally =
                    status_blocked_by_ally_abilities(battle, source, target, poison);
                let protector_has_corrosion = tgt.ability.as_str() == "corrosion";
                let blocked_by_immunity = status_target_immune_full(
                    src,
                    poison,
                    crate::types::PokemonType::Unknown,
                    battle.field.weather,
                    protector_has_corrosion,
                    false,
                );
                if blocked_by_safeguard
                    || blocked_by_terrain
                    || blocked_by_ally
                    || blocked_by_immunity
                {
                    // No-op.
                } else {
                    let st = fresh_status_state("psn");
                    hit.push(Instruction::SetStatus {
                        pokemon: source,
                        old_status: src.status,
                        new_status: poison,
                        old_status_state: src.status_state.clone(),
                        new_status_state: st,
                    });
                }
            }
            if silk {
                let spe_drop = crate::stats::BoostsTable {
                    spe: -1,
                    ..Default::default()
                };
                emit_boost_instruction(battle, source, target, &spe_drop, &mut hit);
            }
            if obstruct {
                let def_drop = crate::stats::BoostsTable {
                    def: -2,
                    ..Default::default()
                };
                emit_boost_instruction(battle, source, target, &def_drop, &mut hit);
            }
        }
        append_charge_consumption_if_not_spread(
            battle,
            source,
            move_id,
            move_data,
            spread_modifier,
            &mut hit,
        );
        append_fling_item_consumption(battle, source, move_id, &mut hit);
        // Spit Up / Swallow consume Stockpile even on a protected hit
        // (onAfterMove fires regardless), which also clears the
        // accumulated def/spd boosts.
        if matches!(move_id.as_str(), "spitup" | "swallow") {
            append_stockpile_consumption_after_move(battle, source, &mut hit);
        }
        out.push(hit);
        prepend_pre_move_updates_full(&mut out, confusion_self_hit_branches);
        return out;
    }
    let bypass_protect_damage_modifier = if contact_ability_bypasses_protect && !move_breaks_protect
    {
        Some((1, 4))
    } else {
        None
    };

    if source.side == target.side
        && source != target
        && move_data.category != Category::Status
        && battle.get_pokemon(target).ability.as_str() == "telepathy"
    {
        let hit = branch_with_percentage(hit_prob);
        out.push(hit);
        prepend_pre_move_updates_full(&mut out, confusion_self_hit_branches);
        return out;
    }

    let semi_invulnerable_can_avoid_move = move_data.category != Category::Status
        || status_move_targets_individual_pokemon(move_data.target);
    if semi_invulnerable_can_avoid_move
        && !move_hits_semi_invulnerable_target(battle, source, target, move_id)
    {
        let mut miss = branch_with_stance_change(hit_prob, &stance_change_instrs);
        append_crash_damage_if_needed(battle, source, move_id, &mut miss);
        append_mind_blown_recoil_if_needed(battle, source, move_data, &mut miss);
        if let Some(cure) = pre_move_cure {
            miss.instruction_list.push(cure);
        }
        if let Some(cure) = pre_move_sleep_wake {
            miss.instruction_list.insert(0, cure);
        }
        prepend_instruction_list(&mut miss, protean_instructions);
        out.push(miss);
        return out;
    }

    if move_data.category == Category::Status {
        // Magic Bounce reflects reflectable status moves back at the
        // user. Side-targeting hazards can bounce from any active foe
        // on the target side. Mold Breaker suppresses. Self-targeting
        // moves are never bounced.
        let bounce_source = if move_data.flags.reflectable && source != target {
            let mold_break = matches!(
                battle.get_pokemon(source).ability.as_str(),
                "moldbreaker" | "turboblaze" | "teravolt"
            );
            if mold_break {
                None
            } else if battle.get_pokemon(target).ability.as_str() == "magicbounce" {
                Some(target)
            } else if matches!(move_data.target, crate::types::MoveTarget::FoeSide) {
                battle.sides[target.side]
                    .active
                    .iter()
                    .flatten()
                    .copied()
                    .find(|&idx| {
                        let pokemon = &battle.sides[target.side].pokemon[idx];
                        !pokemon.fainted
                            && pokemon.hp > 0
                            && pokemon.ability.as_str() == "magicbounce"
                    })
                    .map(|idx| PokemonHandle::new(target.side, idx))
            } else {
                None
            }
        } else {
            None
        };
        // On bounce, the Magic Bounce holder becomes the source and
        // the original attacker becomes the target — hazards land on
        // the attacker's side, status moves hit the attacker.
        let bounced = bounce_source.is_some();
        let (eff_source, mut eff_target) = if let Some(bounce_source) = bounce_source {
            (bounce_source, source)
        } else {
            (source, target)
        };

        if bounced && status_move_targets_individual_pokemon(move_data.target) {
            let attacker = battle.get_pokemon(eff_source);
            let (ability_type, _) = override_move_type(attacker, move_data);
            let eff_type =
                move_specific_type_override(move_id.as_str(), ability_type, battle, attacker);
            eff_target = redirect_target(battle, eff_source, eff_target, eff_type, move_data);
        }

        // Prankster Dark immunity is checked after Magic Bounce resolves
        // the effective user/target: a bounced status move is owned by
        // the Magic Bounce holder, so the original Prankster user's
        // Dark target can still reflect it back.
        if status_move_targets_individual_pokemon(move_data.target)
            && eff_source.side != eff_target.side
            && battle.get_pokemon(eff_source).ability.as_str() == "prankster"
            && battle
                .get_pokemon(eff_target)
                .types.contains(&PokemonType::Dark)
        {
            let hit = branch_with_percentage(hit_prob);
            out.push(hit);
            prepend_pre_move_updates_full(&mut out, confusion_self_hit_branches);
            return out;
        }

        if move_blocked_by_throat_chop(battle.get_pokemon(eff_source), move_data) {
            let hit = branch_with_percentage(hit_prob);
            out.push(hit);
            prepend_pre_move_updates_full(&mut out, confusion_self_hit_branches);
            return out;
        }

        if !matches!(move_data.target, crate::types::MoveTarget::All)
            && sound_move_blocked_by_soundproof(battle, eff_source, eff_target, move_data)
        {
            let hit = branch_with_percentage(hit_prob);
            out.push(hit);
            prepend_pre_move_updates_full(&mut out, confusion_self_hit_branches);
            return out;
        }

        // Reactive absorb abilities (Lightning Rod, Storm Drain, Sap
        // Sipper, Wind Rider) fire BEFORE type-immunity checks, so a
        // Ground-type with Lightning Rod still absorbs Thunder Wave.
        // Mold Breaker suppresses.
        if status_move_targets_individual_pokemon(move_data.target) {
            let attacker_pkmn = battle.get_pokemon(eff_source);
            let defender_pkmn = battle.get_pokemon(eff_target);
            let mold_break = matches!(
                attacker_pkmn.ability.as_str(),
                "moldbreaker" | "turboblaze" | "teravolt"
            );
            if !mold_break && eff_source != eff_target {
                let (ability_move_type, _ate) = override_move_type(attacker_pkmn, move_data);
                let effective_type = move_specific_type_override(
                    move_id.as_str(),
                    ability_move_type,
                    battle,
                    attacker_pkmn,
                );
                if defender_pkmn.ability.as_str() == "windrider" && move_data.flags.wind {
                    let mut hit = branch_with_percentage(hit_prob);
                    apply_absorb_reaction(battle, eff_target, AbsorbReaction::WindRider, &mut hit);
                    append_charge_consumption_after_electric_move(
                        battle, eff_source, move_id, move_data, &mut hit,
                    );
                    out.push(hit);
                    prepend_pre_move_updates_full(&mut out, confusion_self_hit_branches);
                    return out;
                }
                if let Some(reaction) = absorb_ability_reaction(defender_pkmn, effective_type) {
                    let mut hit = branch_with_percentage(hit_prob);
                    apply_absorb_reaction(battle, eff_target, reaction, &mut hit);
                    append_charge_consumption_after_electric_move(
                        battle, eff_source, move_id, move_data, &mut hit,
                    );
                    out.push(hit);
                    prepend_pre_move_updates_full(&mut out, confusion_self_hit_branches);
                    return out;
                }
            }
        }
        // Status moves without ignoreImmunity fail on a type-immune
        // target (Thunder Wave vs Ground, Glare vs Ghost-if-not-Normal).
        if status_move_targets_individual_pokemon(move_data.target)
            && !move_data.ignore_immunity.ignores_any()
        {
            let defender = battle.get_pokemon(eff_target);
            let (ability_type, _) = override_move_type(battle.get_pokemon(eff_source), move_data);
            let eff_type = move_specific_type_override(
                move_id.as_str(),
                ability_type,
                battle,
                battle.get_pokemon(eff_source),
            );
            let defender_types = defender.get_effective_types();
            let eff = type_effectiveness_for_attack(
                battle,
                battle.get_pokemon(eff_source),
                defender,
                move_id,
                eff_type,
                &defender_types,
            );
            if eff == 0.0 {
                let mut hit = branch_with_percentage(hit_prob);
                append_charge_consumption_if_not_spread(
                    battle,
                    source,
                    move_id,
                    move_data,
                    spread_modifier,
                    &mut hit,
                );
                out.push(hit);
                prepend_pre_move_updates_full(&mut out, confusion_self_hit_branches);
                return out;
            }
        }
        // Substitute blocks opponent-targeting status moves (unless
        // bypasssub or sound). Self-/side-/field-targeting are never
        // blocked.
        let status_not_blocked_by_sub = matches!(
            move_data.target,
            crate::types::MoveTarget::Self_
                | crate::types::MoveTarget::Allies
                | crate::types::MoveTarget::AllyTeam
                | crate::types::MoveTarget::AllySide
                | crate::types::MoveTarget::FoeSide
                | crate::types::MoveTarget::All
        );
        if !status_not_blocked_by_sub {
            let defender = battle.get_pokemon(eff_target);
            if defender.has_volatile(&ID_SUBSTITUTE)
                && !move_bypasses_target_substitute(battle, source, move_id, move_data)
            {
                let mut hit = branch_with_percentage(hit_prob);
                append_charge_consumption_if_not_spread(
                    battle,
                    source,
                    move_id,
                    move_data,
                    spread_modifier,
                    &mut hit,
                );
                out.push(hit);
                prepend_pre_move_updates_full(&mut out, confusion_self_hit_branches);
                return out;
            }
        }
        if powder_move_blocked_on_target(battle, eff_source, eff_target, move_data) {
            let hit = branch_with_percentage(hit_prob);
            out.push(hit);
            prepend_pre_move_updates_full(&mut out, confusion_self_hit_branches);
            return out;
        }

        // Consecutive-Protect gate: stall moves succeed with probability
        // 1/counter where the counter starts at 3 after the first
        // success and triples each subsequent success (cap 729). On
        // failure the volatile is deleted and PP is still consumed.
        // First-use Protect always succeeds. Bounced moves skip the
        // gate. Ally Switch uses its own `allyswitch` volatile.
        // force_max collapses to always-succeed.
        let stall_gate_prob = if !bounced
            && crate::engine::flow::move_control::is_stall_move_id(move_id.as_str())
        {
            if config.force_max_damage {
                1.0
            } else {
                let counter = crate::engine::flow::move_control::current_stall_counter(
                    battle,
                    &StateInstructions::new(),
                    eff_source,
                );
                if counter > 1 { 1.0 / counter as f32 } else { 1.0 }
            }
        } else if !bounced && move_id.as_str() == "allyswitch" {
            if config.force_max_damage {
                1.0
            } else {
                let id = Id::new("allyswitch");
                let counter = battle
                    .get_pokemon(eff_source)
                    .volatiles
                    .get(&id)
                    .and_then(|s| s.get_int("counter"))
                    .unwrap_or(1)
                    .max(1);
                if counter > 1 { 1.0 / counter as f32 } else { 1.0 }
            }
        } else {
            1.0
        };

        let mut hit = branch_with_percentage(hit_prob * stall_gate_prob);
        let reflected_target_current_move = if bounced { Some(move_id) } else { None };
        // Bounced spread status moves (String Shot with
        // target=AllAdjacentFoes) re-run from the bounce holder's side,
        // hitting every adjacent foe of the bounce holder.
        if bounced
            && matches!(
                move_data.target,
                crate::types::MoveTarget::AllAdjacentFoes | crate::types::MoveTarget::AllAdjacent
            )
        {
            let bounce_holder_side = eff_source.side;
            let reflected_foes: Vec<PokemonHandle> = battle.sides[1 - bounce_holder_side]
                .active
                .iter()
                .flatten()
                .copied()
                .filter(|&idx| {
                    let p = &battle.sides[1 - bounce_holder_side].pokemon[idx];
                    !p.fainted && p.hp > 0
                })
                .map(|idx| PokemonHandle::new(1 - bounce_holder_side, idx))
                .collect();
            for reflected_target in reflected_foes {
                apply_status_move_effects(
                    battle,
                    eff_source,
                    reflected_target,
                    move_data,
                    &mut hit,
                    config,
                    reflected_target_current_move,
                );
            }
        } else {
            apply_status_move_effects(
                battle,
                eff_source,
                eff_target,
                move_data,
                &mut hit,
                config,
                reflected_target_current_move,
            );
        }
        append_charge_consumption_if_not_spread(
            battle,
            source,
            move_id,
            move_data,
            spread_modifier,
            &mut hit,
        );
        out.push(hit);

        // Stall-gate failure: delete the volatile, mark the move failed.
        // PP is still consumed below.
        if stall_gate_prob < 1.0 {
            let mut fail = branch_with_percentage(hit_prob * (1.0 - stall_gate_prob));
            if move_id.as_str() == "allyswitch" {
                push_remove_volatile_if_present(
                    battle,
                    &mut fail,
                    eff_source,
                    Id::new("allyswitch"),
                );
                let pkmn = battle.get_pokemon(eff_source);
                crate::engine::flow::status_move_effects::append_failed_executed_move_result(
                    &mut fail, eff_source, pkmn, move_id,
                );
            } else {
                crate::engine::flow::move_control::append_stall_fail_instructions(
                    battle, &mut fail, eff_source, move_id,
                );
            }
            append_charge_consumption_if_not_spread(
                battle,
                source,
                move_id,
                move_data,
                spread_modifier,
                &mut fail,
            );
            out.push(fail);
        }

        prepend_pre_move_updates_full(&mut out, confusion_self_hit_branches);
        return out;
    }

    if powder_move_blocked_on_target(battle, source, target, move_data) {
        let hit = branch_with_stance_change(hit_prob, &stance_change_instrs);
        out.push(hit);
        prepend_pre_move_updates_full(&mut out, confusion_self_hit_branches);
        return out;
    }

    if sound_move_blocked_by_soundproof(battle, source, target, move_data) {
        let hit = branch_with_stance_change(hit_prob, &stance_change_instrs);
        out.push(hit);
        prepend_pre_move_updates_full(&mut out, confusion_self_hit_branches);
        return out;
    }

    // Reactive type-absorb abilities run BEFORE damage calc: emit
    // the absorb reaction and return a single zero-damage branch.
    // Mold Breaker skips. Wind Rider uses the same mechanism for
    // wind-flag moves.
    {
        let attacker_pkmn = battle.get_pokemon(source);
        let defender_pkmn = battle.get_pokemon(target);
        let mold_break = matches!(
            attacker_pkmn.ability.as_str(),
            "moldbreaker" | "turboblaze" | "teravolt"
        );
        let (ability_move_type, _ate) = override_move_type(attacker_pkmn, move_data);
        let effective_type =
            move_specific_type_override(move_id.as_str(), ability_move_type, battle, attacker_pkmn);

        if !mold_break {
            if defender_pkmn.ability.as_str() == "windrider" && move_data.flags.wind {
                let mut hit = branch_with_stance_change(hit_prob, &stance_change_instrs);
                apply_absorb_reaction(battle, target, AbsorbReaction::WindRider, &mut hit);
                append_crash_damage_if_needed(battle, source, move_id, &mut hit);
                append_charge_consumption_if_not_spread(
                    battle,
                    source,
                    move_id,
                    move_data,
                    spread_modifier,
                    &mut hit,
                );
                out.push(hit);
                prepend_pre_move_updates_full(&mut out, confusion_self_hit_branches);
                return out;
            }
            if let Some(reaction) = absorb_ability_reaction(defender_pkmn, effective_type) {
                let mut hit = branch_with_stance_change(hit_prob, &stance_change_instrs);
                apply_absorb_reaction(battle, target, reaction, &mut hit);
                append_crash_damage_if_needed(battle, source, move_id, &mut hit);
                append_charge_consumption_if_not_spread(
                    battle,
                    source,
                    move_id,
                    move_data,
                    spread_modifier,
                    &mut hit,
                );
                out.push(hit);
                prepend_pre_move_updates_full(&mut out, confusion_self_hit_branches);
                return out;
            }
            if defender_ability_grants_immunity(battle, defender_pkmn, effective_type) {
                let mut hit = branch_with_stance_change(hit_prob, &stance_change_instrs);
                append_charge_consumption_if_not_spread(
                    battle,
                    source,
                    move_id,
                    move_data,
                    spread_modifier,
                    &mut hit,
                );
                out.push(hit);
                prepend_pre_move_updates_full(&mut out, confusion_self_hit_branches);
                return out;
            }
        }
    }

    // Damage-category branch. compute_custom_damage returns:
    //   Some(Some(n)) — fixed `n` damage (custom `damage` / OHKO).
    //   Some(None)    — move fails this hit.
    //   None          — fall through to the standard damage formula.
    let source_status_override = [
        pre_move_cure.as_ref(),
        defrost_move_cure.as_ref(),
        pre_move_sleep_wake.as_ref(),
    ]
    .into_iter()
    .find_map(|inst| match inst {
        Some(Instruction::SetStatus { new_status, .. }) => Some(*new_status),
        _ => None,
    });
    let custom = compute_custom_damage(battle, source, target, move_data, move_id);
    let (max, max_crit, suppress_crit) = match custom {
        Some(None) => {
            let mut hit = branch_with_stance_change(hit_prob, &stance_change_instrs);
            if spread_modifier.is_none() {
                append_pre_execution_failure(&mut hit, source, battle.get_pokemon(source));
            }
            out.push(hit);
            prepend_pre_move_updates_full(&mut out, confusion_self_hit_branches);
            return out;
        }
        Some(Some(n)) => (n, n, true),
        None => {
            let force_max_bp_override = if config.force_max_damage && move_id.as_str() == "ficklebeam"
            {
                Some(move_data.base_power.saturating_mul(2))
            } else {
                None
            };
            match calc_damage_range_with_spread_modifier_and_bp_override(
                battle,
                source,
                target,
                move_id,
                spread_modifier,
                spread_friend_guard_allies,
                spread_aura_state,
                source_boost_delta.as_ref(),
                None,
                force_max_bp_override,
                None,
                bypass_protect_damage_modifier,
                None,
                source_status_override,
                same_move_gem_type,
                false,
            ) {
                Some((m, mc)) => (m, mc, false),
                None => {
                    let mut hit = branch_with_stance_change(hit_prob, &stance_change_instrs);
                    append_crash_damage_if_needed(battle, source, move_id, &mut hit);
                    append_self_destruct_damage_if_needed(battle, source, move_data, &mut hit);
                    append_charge_consumption_if_not_spread(
                        battle,
                        source,
                        move_id,
                        move_data,
                        spread_modifier,
                        &mut hit,
                    );
                    if spread_modifier.is_none() {
                        append_pre_execution_failure(&mut hit, source, battle.get_pokemon(source));
                    }
                    out.push(hit);
                    prepend_pre_move_updates_full(&mut out, confusion_self_hit_branches);
                    return out;
                }
            }
        }
    };

    let defender = battle.get_pokemon(target);
    let defender_hp = defender.hp;
    let move_bypasses_substitute =
        move_bypasses_target_substitute(battle, source, move_id, move_data);
    let damage_threshold_hp =
        if defender.has_volatile(&ID_SUBSTITUTE) && !move_bypasses_substitute {
            defender
                .volatiles
                .get(&ID_SUBSTITUTE)
                .and_then(|state| state.get_int("hp"))
                .map(|hp| hp.max(1) as u32)
                .unwrap_or(defender_hp)
        } else {
            defender_hp
        };
    let base_crit_rate = if suppress_crit {
        0.0
    } else {
        crit_rate_with_move_data(battle, source, target, move_id, Some(move_data))
    };
    // force_max: crit always fires (Battle/Shell Armor already
    // returns 0 from crit_rate, so this is safe).
    let crit_rate = if force_max && base_crit_rate > 0.0 {
        1.0
    } else {
        base_crit_rate
    };

    // Parental Bond: doubles the hit count on non-status, non-multihit,
    // non-charge moves. Applies in singles and doubles, but the
    // spread-modifier gate below disables it on multi-target spread hits.
    let parental_bond_base = attacker.ability.as_str() == "parentalbond"
        && move_data.category != Category::Status
        && move_data.multihit.is_none()
        && !move_data.flags.charge
        && !matches!(
            move_id.as_str(),
            "endeavor"
                | "fling"
                | "iceball"
                | "rollout"
                | "beatup"
                | "dragondarts"
                | "bonemerang"
                | "bonerush"
                | "tripleaxel"
                | "triplekick"
                | "populationbomb"
                | "doublehit"
                | "doubleironbash"
                | "twineedle"
                | "tripledive"
        );
    let parental_bond = parental_bond_base && spread_modifier.is_none();
    let hit_count = if parental_bond {
        2
    } else if custom.is_some() {
        1
    } else if move_id.as_str() == "dragondarts" && spread_modifier == Some((4096, 4096)) {
        1
    } else {
        determine_hit_count(move_data, battle, source, force_max)
    };
    let hit_count_variants =
        multiaccuracy_hit_count_variants(battle, source, target, move_data, hit_count, force_max);
    let sheer_force_active = {
        let atk_pkmn = battle.get_pokemon(source);
        atk_pkmn.ability.as_str() == "sheerforce"
            && (move_data
                .secondaries
                .as_ref()
                .map(|ss| !ss.is_empty())
                .unwrap_or(false)
                || move_data.secondary.is_some()
                || move_data.has_sheer_force_boost)
    };
    let secondaries = collect_move_secondaries(move_data, sheer_force_active);
    let deterministic_multi_hit_secondaries = force_max && hit_count > 1 && !secondaries.is_empty();

    let outcomes = generate_damage_outcomes(max, max_crit, damage_threshold_hp, crit_rate, config);

    for outcome in outcomes {
        for (effective_hit_count, hit_count_probability) in &hit_count_variants {
            let effective_hit_count = *effective_hit_count;
            let mut si =
                branch_with_percentage(hit_prob * outcome.probability * *hit_count_probability);

            for inst in &stance_change_instrs {
                si.push(inst.clone());
            }

            if target_protected && move_breaks_protect {
                for (id, state) in &target_protect_states {
                    si.push(Instruction::RemoveVolatile {
                        pokemon: target,
                        id: id.clone(),
                        state: state.clone(),
                    });
                }
                if let Some(stall_state) = battle.get_pokemon(target).volatiles.get(&ID_STALL) {
                    si.push(Instruction::RemoveVolatile {
                        pokemon: target,
                        id: ID_STALL.clone(),
                        state: stall_state.clone(),
                    });
                }
            }

            // selfdestruct="always": user faints BEFORE damage applies.
            append_self_destruct_damage_if_needed(battle, source, move_data, &mut si);

            append_fling_item_consumption(battle, source, move_id, &mut si);
            let attacker_pkmn = battle.get_pokemon(source);
            let (ability_move_type_for_gem, _) = override_move_type(attacker_pkmn, move_data);
            let effective_move_type_for_gem = move_specific_type_override(
                move_id.as_str(),
                ability_move_type_for_gem,
                battle,
                attacker_pkmn,
            );
            append_gem_consumption(
                battle,
                &mut si,
                source,
                target,
                move_data,
                effective_move_type_for_gem,
            );
            if move_id.as_str() == "uproar" {
                append_uproar_wake_instructions(battle, &mut si);
            }

            // Substitute: first hit absorbs; subsequent hits damage HP.
            let target_has_sub = battle
                .get_pokemon(target)
                .volatiles
                .contains_key(&ID_SUBSTITUTE);
            let move_bypasses_sub =
                move_bypasses_target_substitute(battle, source, move_id, move_data);

            // Contact flag used by Gooey / Tangling Hair / Static /
            // Flame Body / Poison Point checks below.
            let attacker_alive_precheck =
                !battle.get_pokemon(source).fainted && battle.get_pokemon(source).hp > 0;
            let contact = move_data.flags.contact
                && battle.get_pokemon(source).ability.as_str() != "longreach"
                && battle.get_pokemon(source).item.as_str() != "protectivepads"
                && attacker_alive_precheck;

            let target_pkmn_init = battle.get_pokemon(target);
            let target_maxhp = target_pkmn_init.maxhp;
            let has_focus_sash = target_pkmn_init.item.as_str() == "focussash"
                && !item_is_suppressed_now(battle, target);
            let has_focus_band = config.force_max_damage
                && target_pkmn_init.item.as_str() == "focusband"
                && !item_is_suppressed_now(battle, target);
            let attacker_mold_break =
                attacker_mold_breaks_defender(battle.get_pokemon(source), move_data);
            let has_sturdy = !attacker_mold_break && target_pkmn_init.ability.as_str() == "sturdy";
            let has_endure = target_pkmn_init
                .volatiles
                .contains_key(&*ID_ENDURE);

            // Disguise: first direct hit is negated, Mimikyu transforms
            // to Busted and takes 1/8 max HP. Mold Breaker bypasses.
            let mut has_disguise = !attacker_mold_break
                && target_pkmn_init.ability.as_str() == "disguise"
                && matches!(
                    target_pkmn_init.species.id.as_str(),
                    "mimikyu" | "mimikyutotem"
                );

            // Ice Face: first physical hit is negated; Eiscue transforms
            // to Eiscue-Noice. No HP cost. Mold Breaker bypasses.
            let mut has_ice_face = !attacker_mold_break
                && target_pkmn_init.ability.as_str() == "iceface"
                && target_pkmn_init.species.id.as_str() == "eiscue"
                && move_data.category == Category::Physical;

            // Triple Kick / Triple Axel rerun damage at 1x/2x/3x BP;
            // integer floors make later hits non-multiples of hit 1, so
            // each hit's amount must be recomputed explicitly.
            let escalating_bp = matches!(move_id.as_str(), "tripleaxel" | "triplekick");
            let beat_up_bp = move_id.as_str() == "beatup";
            let per_hit_base: u32 = outcome.amount;
            let varying_hit_amounts: Option<Vec<u32>> = if escalating_bp {
                Some(
                    (0..hit_count)
                        .map(|hit_idx| {
                            let hit_bp = move_data.base_power.saturating_mul(hit_idx + 1);
                            calc_damage_range_with_spread_modifier_and_bp_override(
                                battle,
                                source,
                                target,
                                move_id,
                                spread_modifier,
                                spread_friend_guard_allies,
                                spread_aura_state,
                                source_boost_delta.as_ref(),
                                None,
                                Some(hit_bp),
                                None,
                                bypass_protect_damage_modifier,
                                None,
                                source_status_override,
                                same_move_gem_type,
                                false,
                            )
                            .map(|(max, max_crit)| {
                                if config.force_max_damage {
                                    if outcome.was_crit {
                                        max_crit
                                    } else {
                                        max
                                    }
                                } else if outcome.was_crit {
                                    avg_damage(max_crit)
                                } else {
                                    avg_damage(max)
                                }
                            })
                            .unwrap_or_else(|| per_hit_base.saturating_mul(hit_idx + 1))
                        })
                        .collect(),
                )
            } else if beat_up_bp {
                let ally_slots = beat_up_ally_slots(battle, source);
                Some(
                    ally_slots
                        .iter()
                        .map(|ally_slot| {
                            let hit_bp = battle.sides[source.side]
                                .pokemon
                                .get(*ally_slot)
                                .map(beat_up_base_power_for_ally)
                                .unwrap_or(move_data.base_power);
                            calc_damage_range_with_spread_modifier_and_bp_override(
                                battle,
                                source,
                                target,
                                move_id,
                                spread_modifier,
                                spread_friend_guard_allies,
                                spread_aura_state,
                                source_boost_delta.as_ref(),
                                None,
                                Some(hit_bp),
                                None,
                                bypass_protect_damage_modifier,
                                None,
                                source_status_override,
                                same_move_gem_type,
                                false,
                            )
                            .map(|(max, max_crit)| {
                                if config.force_max_damage {
                                    if outcome.was_crit {
                                        max_crit
                                    } else {
                                        max
                                    }
                                } else if outcome.was_crit {
                                    avg_damage(max_crit)
                                } else {
                                    avg_damage(max)
                                }
                            })
                            .unwrap_or(per_hit_base)
                        })
                        .collect(),
                )
            } else if parental_bond && custom.is_none() && hit_count == 2 {
                let bond_num = 1;
                let bond_den = if battle.gen > 6 { 4 } else { 2 };
                let second_hit = calc_damage_range_with_spread_modifier_and_bp_override(
                    battle,
                    source,
                    target,
                    move_id,
                    spread_modifier,
                    spread_friend_guard_allies,
                    spread_aura_state,
                    source_boost_delta.as_ref(),
                    None,
                    None,
                    Some((bond_num, bond_den)),
                    bypass_protect_damage_modifier,
                    None,
                    source_status_override,
                    same_move_gem_type,
                    false,
                )
                .map(|(max, max_crit)| {
                    if config.force_max_damage {
                        if outcome.was_crit {
                            max_crit
                        } else {
                            max
                        }
                    } else if outcome.was_crit {
                        avg_damage(max_crit)
                    } else {
                        avg_damage(max)
                    }
                })
                .unwrap_or_else(|| apply_mod(per_hit_base, single_mod(bond_num, bond_den)));
                Some(vec![per_hit_base, second_hit])
            } else {
                None
            };

            let mut remaining_hp: u32 = defender_hp;
            let mut total_damage: u32 = 0; // summed damage to target
            let mut total_recoil_damage: u32 = 0; // damage dealt to target or substitute
            let mut total_drain_damage: u32 = 0; // drain basis from target HP damage
            let mut total_parental_bond_drain_heal: u32 = 0; // Parental Bond rounds HP drain per hit
            let mut total_substitute_drain_damage: u32 = 0; // substitute drain uses ceil rounding
            let mut total_attacker_contact_dmg: u32 = 0; // Rocky Helmet / Rough Skin (cumulative)
            let mut attacker_hp_after_contact: u32 = battle.get_pokemon(source).hp;
            let mut attacker_fainted_from_contact: bool = false;
            let mut accumulated_boost_delta = crate::stats::BoostsTable::default();
            let mut killed: bool = false;
            let mut restore_fainted_target_ability: bool = false;
            let mut restore_fainted_source_ability: bool = false;
            let mut focus_sash_consumed: bool = false;
            let mut sturdy_saved_once: bool = false;
            let mut sub_active: bool = target_has_sub && !move_bypasses_sub;
            let mut sub_absorbed: bool = false;
            let mut direct_hit_landed_on_target: bool = false;
            let mut sub_hp: u32 = if sub_active {
                battle
                    .get_pokemon(target)
                    .volatiles
                    .get(&ID_SUBSTITUTE)
                    .and_then(|s| s.get_int("hp"))
                    .unwrap_or(0) as u32
            } else {
                0
            };
            let drain_heal_nearest = |damage: u32| -> u32 {
                let Some([dn, dd]) = move_data.drain else {
                    return 0;
                };
                if dd == 0 || damage == 0 {
                    return 0;
                }
                ((damage as u64 * dn as u64 + dd as u64 / 2) / dd as u64) as u32
            };

            for hit_idx in 0..effective_hit_count {
                if remaining_hp == 0 {
                    break;
                }

                let mut per_hit = varying_hit_amounts
                    .as_ref()
                    .and_then(|amounts| amounts.get(hit_idx as usize).copied())
                    .unwrap_or(per_hit_base);

                // Per-hit damage is recalculated after applying prior
                // hit effects so Multiscale, Weak Armor, Sitrus/resist
                // berries, and per-hit secondaries affect later rolls.
                if effective_hit_count > 1 && hit_idx > 0 {
                    let defender_pkmn = battle.get_pokemon(target);
                    let current_source_boosts = simulate_boosts_after(battle, &si, source);
                    let mut current_target_boosts = simulate_boosts_after(battle, &si, target);
                    current_target_boosts.boost_by(&accumulated_boost_delta);
                    let source_delta =
                        boost_delta_from(battle.get_pokemon(source).boosts, current_source_boosts);
                    let target_delta =
                        boost_delta_from(battle.get_pokemon(target).boosts, current_target_boosts);
                    let hit_bp_override = if escalating_bp {
                        Some(move_data.base_power.saturating_mul(hit_idx + 1))
                    } else if beat_up_bp {
                        beat_up_ally_slots(battle, source)
                            .get(hit_idx as usize)
                            .and_then(|ally_slot| battle.sides[source.side].pokemon.get(*ally_slot))
                            .map(beat_up_base_power_for_ally)
                    } else if move_id.as_str() == "assurance"
                        && (defender_pkmn.hurt_this_turn > 0 || total_damage > 0)
                    {
                        Some(move_data.base_power.saturating_mul(2))
                    } else {
                        None
                    };
                    let base_damage_modifier =
                        if parental_bond && custom.is_none() && hit_count == 2 && hit_idx == 1 {
                            Some((1, if battle.gen > 6 { 4 } else { 2 }))
                        } else {
                            None
                        };
                    let sim_item_b = simulate_item_after(battle, &si, target).0.clone();
                    let ignore_defender_item_damage_modifier = sim_item_b != defender_pkmn.item;
                    per_hit = calc_damage_range_with_spread_modifier_and_bp_override(
                        battle,
                        source,
                        target,
                        move_id,
                        spread_modifier,
                        spread_friend_guard_allies,
                        spread_aura_state,
                        Some(&source_delta),
                        Some(&target_delta),
                        hit_bp_override,
                        base_damage_modifier,
                        bypass_protect_damage_modifier,
                        Some(remaining_hp),
                        source_status_override,
                        same_move_gem_type,
                        ignore_defender_item_damage_modifier,
                    )
                    .map(|(max, max_crit)| {
                        if config.force_max_damage {
                            if outcome.was_crit {
                                max_crit
                            } else {
                                max
                            }
                        } else if outcome.was_crit {
                            avg_damage(max_crit)
                        } else {
                            avg_damage(max)
                        }
                    })
                    .unwrap_or(per_hit);
                }

                if effective_hit_count > 1 && hit_idx > 0 {
                    per_hit = adjust_per_hit_damage_for_simulated_burn(
                        battle, source, move_id, move_data, &si, per_hit,
                    );
                }

                if per_hit == 0 {
                    continue;
                }
                // Sub absorbs this hit. Once sub HP reaches 0, the
                // volatile is removed and subsequent hits go through.
                if sub_active {
                    sub_absorbed = true;
                    let sub_dmg = per_hit.min(sub_hp);
                    total_recoil_damage = total_recoil_damage.saturating_add(sub_dmg);
                    total_substitute_drain_damage =
                        total_substitute_drain_damage.saturating_add(sub_dmg);
                    if sub_dmg >= sub_hp {
                        let sub_state = battle
                            .get_pokemon(target)
                            .volatiles
                            .get(&ID_SUBSTITUTE)
                            .cloned()
                            .unwrap_or_default();
                        si.push(Instruction::RemoveVolatile {
                            pokemon: target,
                            id: ID_SUBSTITUTE.clone(),
                            state: sub_state,
                        });
                        sub_active = false;
                        sub_hp = 0;
                    } else {
                        let new_sub_hp = sub_hp - sub_dmg;
                        si.push(Instruction::SetVolatileData {
                            pokemon: target,
                            volatile_id: ID_SUBSTITUTE.clone(),
                            key: "hp".to_string(),
                            old_val: Some(crate::effect::EffectValue::Int(sub_hp as i64)),
                            new_val: Some(crate::effect::EffectValue::Int(new_sub_hp as i64)),
                        });
                        sub_hp = new_sub_hp;
                    }
                    continue;
                }

                if has_ice_face {
                    direct_hit_landed_on_target = true;
                    has_ice_face = false;
                    let noice_id = Id::new("eiscuenoice");
                    append_forme_change_instructions(battle, &mut si, target, noice_id);
                    append_direct_hit_item_removal(battle, &mut si, source, move_id, target);
                    continue;
                }

                if has_disguise {
                    direct_hit_landed_on_target = true;
                    has_disguise = false;
                    let busted_id =
                        if battle.get_pokemon(target).species.id.as_str() == "mimikyutotem" {
                            Id::new("mimikyubustedtotem")
                        } else {
                            Id::new("mimikyubusted")
                        };
                    append_forme_change_instructions(battle, &mut si, target, busted_id);
                    let disguise_cost = (target_maxhp / 8).max(1).min(remaining_hp);
                    if disguise_cost > 0 {
                        si.push(Instruction::Damage {
                            pokemon: target,
                            amount: disguise_cost,
                        });
                        remaining_hp = remaining_hp.saturating_sub(disguise_cost);
                    }
                    append_direct_hit_item_removal(battle, &mut si, source, move_id, target);
                    if remaining_hp == 0 {
                        let old_boosts = battle.get_pokemon(target).boosts;
                        si.push(Instruction::faint(target, Some(0), old_boosts));
                        restore_fainted_target_ability = true;
                        killed = true;
                        break;
                    }
                    continue;
                }

                // Focus Sash / Sturdy fire on a KO-from-full-HP hit.
                let at_full_hp_this_hit = remaining_hp == target_maxhp && total_damage == 0;
                let would_ko = per_hit >= remaining_hp;
                let mut this_hit_damage = per_hit.min(remaining_hp);
                if would_ko && at_full_hp_this_hit {
                    if has_sturdy && !sturdy_saved_once {
                        this_hit_damage = remaining_hp.saturating_sub(1);
                        sturdy_saved_once = true;
                    } else if has_focus_sash && !focus_sash_consumed && !has_endure {
                        this_hit_damage = remaining_hp.saturating_sub(1);
                        focus_sash_consumed = true;
                    }
                }
                if would_ko && has_focus_band && remaining_hp > 0 {
                    this_hit_damage = remaining_hp.saturating_sub(1);
                }
                // Endure leaves the target at 1 HP on any KO-ing hit
                // (does not require full HP, unlike Focus Sash / Sturdy).
                if would_ko && has_endure && remaining_hp > 0 {
                    this_hit_damage = remaining_hp.saturating_sub(1);
                }

                if this_hit_damage == 0 {
                    direct_hit_landed_on_target = true;
                    si.push(Instruction::Damage {
                        pokemon: target,
                        amount: 0,
                    });
                    continue;
                }
                direct_hit_landed_on_target = true;
                append_focus_punch_lost_focus(battle, &mut si, target);

                si.push(Instruction::Damage {
                    pokemon: target,
                    amount: this_hit_damage,
                });
                total_damage = total_damage.saturating_add(this_hit_damage);
                total_recoil_damage = total_recoil_damage.saturating_add(this_hit_damage);
                if parental_bond {
                    total_parental_bond_drain_heal = total_parental_bond_drain_heal
                        .saturating_add(drain_heal_nearest(this_hit_damage));
                } else {
                    total_drain_damage = total_drain_damage.saturating_add(this_hit_damage);
                }
                let hp_before_hit = remaining_hp;
                remaining_hp = remaining_hp.saturating_sub(this_hit_damage);

                if battle.get_pokemon(target).ability.as_str() == "toxicdebris"
                    && move_data.category == Category::Physical
                {
                    push_toxic_debris_layer(battle, &mut si, target);
                }

                // Per-hit contact damage must run before the killed-break:
                // Rough Skin / Iron Barbs / Rocky Helmet still recoil
                // when the defender faints.
                if contact {
                    let defender = battle.get_pokemon(target);
                    let attacker = battle.get_pokemon(source);
                    let magic_guard_attacker = attacker.ability.as_str() == "magicguard";
                    let per_hit_contact = if magic_guard_attacker {
                        0
                    } else if defender.item.as_str() == "rockyhelmet" {
                        attacker.maxhp / 6
                    } else if matches!(defender.ability.as_str(), "roughskin" | "ironbarbs") {
                        attacker.maxhp / 8
                    } else {
                        0
                    };
                    let actual_contact = if move_data.drain.is_some() {
                        per_hit_contact
                    } else {
                        per_hit_contact.min(attacker_hp_after_contact)
                    };
                    total_attacker_contact_dmg =
                        total_attacker_contact_dmg.saturating_add(actual_contact);
                    if move_data.drain.is_none() {
                        attacker_hp_after_contact =
                            attacker_hp_after_contact.saturating_sub(actual_contact);
                        if actual_contact > 0 && attacker_hp_after_contact == 0 {
                            attacker_fainted_from_contact = true;
                        }
                    }
                }

                // Spicy Spray fires per strike — later physical hits in
                // a multi-hit move must see the burn from earlier hits.
                if effective_hit_count > 1 {
                    append_spicy_spray_burn(battle, source, target, move_data, &mut si);
                }

                // Contact-status ability hooks fire per strike. Under
                // force_max they always proc, so a first-hit Flame Body
                // burn must affect the second hit's physical damage.
                if force_max && effective_hit_count > 1 && contact && remaining_hp > 0 {
                    let branches = apply_contact_status_ability_branches(
                        battle,
                        source,
                        target,
                        move_data,
                        vec![si],
                        true,
                        pre_move_status_update,
                    );
                    si = branches
                        .into_iter()
                        .next()
                        .expect("forced contact-status branch");
                    apply_status_based_item_triggers(battle, &mut si);
                }

                // Gooey / Tangling Hair fire on every contact hit,
                // including the final KO hit.
                if contact {
                    let def_ab = battle.get_pokemon(target).ability.as_str();
                    if matches!(def_ab, "gooey" | "tanglinghair") {
                        let (atk_hp_now, _, atk_fainted_now) =
                            simulate_hp_after(battle, &si, source);
                        if atk_hp_now > 0 && !atk_fainted_now && attacker_hp_after_contact > 0 {
                            let spe_drop = crate::stats::BoostsTable {
                                spe: -1,
                                ..Default::default()
                            };
                            emit_boost_instruction(battle, source, target, &spe_drop, &mut si);
                        }
                    }
                }

                if remaining_hp == 0 {
                    // onDamagingHit doesn't run on a fatal hit.
                    accumulated_boost_delta = crate::stats::BoostsTable::default();
                    let old_boosts = battle.get_pokemon(target).boosts;
                    si.push(Instruction::faint(target, Some(0), old_boosts));
                    restore_fainted_target_ability = true;
                    // Destiny Bond: if the KO'd target had it up, the
                    // source faints too. Guarded on opposite sides so a
                    // spread move that KOs an ally doesn't backfire on
                    // the attacking partner.
                    if source.side != target.side
                        && simulate_volatile_present_after(battle, &si, target, &ID_DESTINYBOND)
                    {
                        let (source_hp_after, _, source_fainted_after) =
                            simulate_hp_after(battle, &si, source);
                        if !source_fainted_after && source_hp_after > 0 {
                            si.push(Instruction::Damage {
                                pokemon: source,
                                amount: source_hp_after,
                            });
                            si.push(Instruction::faint(
                                source,
                                battle.sides[source.side].current_slot(source.index),
                                simulate_boosts_after(battle, &si, source),
                            ));
                            restore_fainted_source_ability = true;
                        }
                    }

                    killed = true;
                    break;
                }

                // Defender-ability boosts on damaging hit (Stamina,
                // Rattled, Weak Armor, Water Compaction, Steam Engine,
                // Berserk, Anger Point). Per-hit deltas are accumulated
                // so multi-hit stacks add up correctly.
                let attacker_pkmn = battle.get_pokemon(source);
                let defender_pkmn = battle.get_pokemon(target);
                let (ability_move_type_h, _ate_h) = override_move_type(attacker_pkmn, move_data);
                let effective_type_h = move_specific_type_override(
                    move_id.as_str(),
                    ability_move_type_h,
                    battle,
                    attacker_pkmn,
                );
                let mold_break_h = matches!(
                    attacker_pkmn.ability.as_str(),
                    "moldbreaker" | "turboblaze" | "teravolt"
                );
                let defender_ability_id = simulate_ability_after(battle, &si, target);
                let defender_ability_suppressed =
                    simulate_volatile_present_after(battle, &si, target, &ID_GASTROACID)
                        || ability_suppressed_by_neutralizing_gas_after(
                            battle,
                            &si,
                            target,
                            defender_ability_id,
                        );
                let defender_ability = if defender_ability_suppressed {
                    ""
                } else {
                    defender_ability_id.as_str()
                };
                let hit_delta = if defender_ability_suppressed {
                    crate::stats::BoostsTable::default()
                } else if mold_break_h
                    && !matches!(
                        defender_ability,
                        "berserk" | "stamina" | "weakarmor" | "angerpoint"
                    )
                {
                    crate::stats::BoostsTable::default()
                } else if defender_ability == "berserk" && effective_hit_count > 1 {
                    crate::stats::BoostsTable::default()
                } else if defender_ability == "angerpoint" && outcome.was_crit {
                    let old = simulate_boosts_after(battle, &si, target);
                    if old.atk < 6 {
                        let mut new = old;
                        new.atk = 6;
                        si.push(Instruction::SetBoosts {
                            pokemon: target,
                            old,
                            new,
                        });
                    }
                    crate::stats::BoostsTable::default()
                } else {
                    on_damaging_hit_boost(
                        defender_pkmn,
                        move_data,
                        effective_type_h,
                        outcome.was_crit,
                        hp_before_hit,
                        remaining_hp,
                    )
                };
                let empty_h = crate::stats::BoostsTable::default();
                if hit_delta != empty_h {
                    accumulated_boost_delta.boost_by(&hit_delta);
                }

                // HP-threshold berries proc per hit so Sitrus can heal
                // before the next strike.
                if effective_hit_count > 1 && !opponent_has_unnerve_after(battle, &si, target.side)
                {
                    let defender_pkmn = battle.get_pokemon(target);
                    if remaining_hp > 0 && !item_is_suppressed_after(battle, &si, target) {
                        let ripen = defender_pkmn.ability.as_str() == "ripen";
                        let ability_str = simulate_ability_after(battle, &si, target).clone();
                        let (held_item, last_item) = { let r = simulate_item_after(battle, &si, target); (r.0.clone(), r.1.clone()) };
                        if hp_threshold_item_triggers_at(
                            &held_item,
                            remaining_hp,
                            defender_pkmn.maxhp,
                            ability_str.as_str(),
                        ) {
                            if let Some(heal) = hp_threshold_item_heal_amount(
                                &held_item,
                                defender_pkmn.maxhp,
                                ripen,
                            ) {
                                let actual_heal =
                                    heal.min(defender_pkmn.maxhp.saturating_sub(remaining_hp));
                                if actual_heal > 0 {
                                    si.push(Instruction::Heal {
                                        pokemon: target,
                                        amount: actual_heal,
                                    });
                                    remaining_hp = remaining_hp.saturating_add(actual_heal);
                                }
                                si.push(Instruction::consume_item(target, held_item.clone(), last_item.clone()));
                                append_symbiosis_after_item_use(
                                    battle, &mut si, target, &held_item,
                                );
                            }
                        }

                        // Pinch berries (Liechi / Ganlon / Salac /
                        // Petaya / Apicot) trigger at <=25% HP (or
                        // <=50% with Gluttony), so remaining multi-hit
                        // strikes hit a buffed mon.
                        let pinch_threshold = if ability_str.as_str() == "gluttony" {
                            remaining_hp * 2 <= defender_pkmn.maxhp
                        } else {
                            remaining_hp * 4 <= defender_pkmn.maxhp
                        };
                        if pinch_threshold {
                            let (sim_item, sim_last_item) = { let r = simulate_item_after(battle, &si, target); (r.0.clone(), r.1.clone()) };
                            let pinch_stat: Option<&str> = match sim_item.as_str() {
                                "liechiberry" => Some("atk"),
                                "ganlonberry" => Some("def"),
                                "salacberry" => Some("spe"),
                                "petayaberry" => Some("spa"),
                                "apicotberry" => Some("spd"),
                                _ => None,
                            };
                            if let Some(stat) = pinch_stat {
                                let mut new_boosts = simulate_boosts_after(battle, &si, target);
                                let boost = if ripen { 2 } else { 1 };
                                let current = match stat {
                                    "atk" => new_boosts.atk,
                                    "def" => new_boosts.def,
                                    "spa" => new_boosts.spa,
                                    "spd" => new_boosts.spd,
                                    "spe" => new_boosts.spe,
                                    _ => 6,
                                };
                                if current < 6 {
                                    let updated = (current + boost).min(6);
                                    match stat {
                                        "atk" => new_boosts.atk = updated,
                                        "def" => new_boosts.def = updated,
                                        "spa" => new_boosts.spa = updated,
                                        "spd" => new_boosts.spd = updated,
                                        "spe" => new_boosts.spe = updated,
                                        _ => {}
                                    }
                                    si.push(Instruction::SetBoosts {
                                        pokemon: target,
                                        old: simulate_boosts_after(battle, &si, target),
                                        new: new_boosts,
                                    });
                                    si.push(Instruction::consume_item(target, sim_item.clone(), sim_last_item.clone()));
                                    append_symbiosis_after_item_use(
                                        battle, &mut si, target, &sim_item,
                                    );
                                }
                            }
                        }
                    }
                }

                // Resist berries (Colbur / Occa, etc.) are consumed
                // after the hit they weaken — later hits in multi-hit
                // moves must not keep applying the reduction.
                if effective_hit_count > 1
                    && custom.is_none()
                    && this_hit_damage > 0
                    && !move_data.ohko.is_ohko()
                {
                    let attacker_pkmn = battle.get_pokemon(source);
                    let defender_pkmn = battle.get_pokemon(target);
                    let (ability_move_type_b, _ate_b) =
                        override_move_type(attacker_pkmn, move_data);
                    let effective_type_b = move_specific_type_override(
                        move_id.as_str(),
                        ability_move_type_b,
                        battle,
                        attacker_pkmn,
                    );
                    let unnerve_b = opponent_has_unnerve_after(battle, &si, target.side);
                    let defender_types_b = defender_pkmn.get_effective_types();
                    let eff_mult_b = type_effectiveness_for_attack(
                        battle,
                        attacker_pkmn,
                        defender_pkmn,
                        move_id,
                        effective_type_b,
                        &defender_types_b,
                    );
                    let is_se_b = eff_mult_b > 1.0;
                    let (sim_item_b, sim_last_item_b) = { let r = simulate_item_after(battle, &si, target); (r.0.clone(), r.1.clone()) };
                    if !unnerve_b
                        && resist_berry_triggered(
                            battle,
                            target,
                            defender_pkmn,
                            effective_type_b,
                            is_se_b,
                            false,
                        )
                        && sim_item_b == defender_pkmn.item
                    {
                        si.push(Instruction::consume_item(target, sim_item_b.clone(), sim_last_item_b.clone()));
                        append_symbiosis_after_item_use(battle, &mut si, target, &sim_item_b);
                    }
                }

                if deterministic_multi_hit_secondaries {
                    for sec in &secondaries {
                        apply_secondary_effect(battle, target, source, sec, move_data, &mut si);
                    }
                    // Status-curing berries can fire mid-sequence
                    // (first-hit Body Slam burns, Lum Berry cures, then
                    // hit 2 can re-status). Run per-hit so later hits
                    // see post-cure state.
                    apply_status_based_item_triggers(battle, &mut si);
                }

                if attacker_fainted_from_contact {
                    break;
                }
            }

            // Total HP damage dealt to the target across all hits;
            // used by drain, recoil, secondaries, Color Change, etc.
            let actual = total_damage;

            if !killed && effective_hit_count > 1 {
                let defender_pkmn = battle.get_pokemon(target);
                if defender_pkmn.ability.as_str() == "berserk" && remaining_hp > 0 {
                    let half = defender_pkmn.maxhp / 2;
                    if remaining_hp <= half && remaining_hp.saturating_add(actual) > half {
                        accumulated_boost_delta.boost_by(&crate::stats::BoostsTable {
                            spa: 1,
                            ..Default::default()
                        });
                    }
                }
            }

            // Ceaseless Edge adds a Spikes layer after a successful
            // hit. Custom onAfterHit/onAfterSubDamage behavior, not
            // serialized as a normal sideCondition.
            if move_id.as_str() == "ceaselessedge"
                && (actual > 0 || sub_absorbed)
                && battle.get_pokemon(source).ability.as_str() != "sheerforce"
            {
                let side_idx = target.side;
                if let Some(old_state) = battle.sides[side_idx]
                    .side_conditions
                    .get(&*ID_SPIKES)
                    .cloned()
                {
                    let layers = old_state
                        .get("layers")
                        .and_then(|v| v.as_int())
                        .unwrap_or(1);
                    if layers < 3 {
                        let mut new_state = old_state.clone();
                        new_state.data_mut().insert(
                            "layers".to_string(),
                            crate::effect::EffectValue::Int(layers + 1),
                        );
                        si.push(Instruction::SetSideCondition {
                            side: side_idx,
                            id: ID_SPIKES.clone(),
                            old: Some(old_state),
                            new: Some(new_state),
                        });
                    }
                } else {
                    let mut state = crate::effect::EffectState::new(ID_SPIKES.clone());
                    state
                        .data_mut()
                        .insert("layers".to_string(), crate::effect::EffectValue::Int(1));
                    si.push(Instruction::SetSideCondition {
                        side: side_idx,
                        id: ID_SPIKES.clone(),
                        old: None,
                        new: Some(state),
                    });
                }
            }

            // Stone Axe adds Stealth Rock after a successful hit.
            // Custom onAfterHit/onAfterSubDamage hook, not serialized.
            if move_id.as_str() == "stoneaxe"
                && (actual > 0 || sub_absorbed)
                && battle.get_pokemon(source).ability.as_str() != "sheerforce"
            {
                let (source_hp_after, _, source_fainted_after) =
                    simulate_hp_after(battle, &si, source);
                if source_hp_after > 0 && !source_fainted_after {
                    let side_idx = target.side;
                    if !battle.sides[side_idx]
                        .side_conditions
                        .contains_key(&*ID_STEALTHROCK)
                    {
                        let state = crate::effect::EffectState::new(ID_STEALTHROCK.clone());
                        si.push(Instruction::SetSideCondition {
                            side: side_idx,
                            id: ID_STEALTHROCK.clone(),
                            old: None,
                            new: Some(state),
                        });
                    }
                }
            }

            if move_id.as_str() == "clearsmog" && actual > 0 {
                let (target_hp_after, _, target_fainted_after) =
                    simulate_hp_after(battle, &si, target);
                if target_hp_after > 0 && !target_fainted_after {
                    let old = simulate_boosts_after(battle, &si, target);
                    let new = crate::stats::BoostsTable::default();
                    if old != new {
                        si.push(Instruction::SetBoosts {
                            pokemon: target,
                            old,
                            new,
                        });
                    }
                }
            }

            if matches!(
                move_id.as_str(),
                "brickbreak" | "psychicfangs" | "ragingbull"
            ) && (actual > 0 || sub_absorbed)
            {
                for screen in ["reflect", "lightscreen", "auroraveil"] {
                    let id = Id::new(screen);
                    if let Some(old_state) =
                        battle.sides[target.side].side_conditions.get(&id).cloned()
                    {
                        si.push(Instruction::SetSideCondition {
                            side: target.side,
                            id,
                            old: Some(old_state),
                            new: None,
                        });
                    }
                }
            }

            // Electromorphosis: defender gains the `charge` volatile on
            // any damaging hit. No type or contact requirement; not
            // breakable, so Mold Breaker does NOT suppress.
            if !killed {
                let def_pkmn = battle.get_pokemon(target);
                if def_pkmn.ability.as_str() == "electromorphosis"
                    && !def_pkmn.has_volatile(&ID_CHARGE) {
                        let state = crate::effect::EffectState::new(ID_CHARGE.clone());
                        si.push(Instruction::AddVolatile {
                            pokemon: target,
                            id: ID_CHARGE.clone(),
                            state,
                        });
                    }
            }

            // Drain moves heal before Rough Skin / Iron Barbs / Rocky
            // Helmet recoil — flush accumulated contact damage here.
            if total_attacker_contact_dmg > 0 && move_data.drain.is_none() {
                append_accumulated_contact_damage(
                    battle,
                    &mut si,
                    source,
                    total_attacker_contact_dmg,
                );
            }

            // Focus Sash is consumed on save; Sturdy is not.
            if focus_sash_consumed {
                let target_pkmn = battle.get_pokemon(target);
                let consumed_item = target_pkmn.item.clone();
                si.push(Instruction::consume_item(
                    target,
                    consumed_item.clone(),
                    target_pkmn.last_item.clone(),
                ));
                append_symbiosis_after_item_use(battle, &mut si, target, &consumed_item);
            }

            // Consume resist berry after the hit it weakened. Removed
            // even if the holder fainted. Skipped if the hit dealt no
            // damage (sub absorbed, 0-BP, or dodged).
            if actual > 0 {
                let attacker_pkmn = battle.get_pokemon(source);
                let defender_pkmn = battle.get_pokemon(target);
                let (ability_move_type_b, _ate_b) = override_move_type(attacker_pkmn, move_data);
                let effective_type_b = move_specific_type_override(
                    move_id.as_str(),
                    ability_move_type_b,
                    battle,
                    attacker_pkmn,
                );
                let unnerve_b = opponent_has_unnerve_after(battle, &si, target.side);
                let defender_types_b = defender_pkmn.get_effective_types();
                let eff_mult_b = type_effectiveness_for_attack(
                    battle,
                    attacker_pkmn,
                    defender_pkmn,
                    move_id,
                    effective_type_b,
                    &defender_types_b,
                );
                let is_se_b = eff_mult_b > 1.0;
                // Read the post-`si` item to avoid double-consume when
                // an earlier hook in this resolution already consumed
                // the same held item.
                let (sim_item_b, sim_last_item_b) = { let r = simulate_item_after(battle, &si, target); (r.0.clone(), r.1.clone()) };
                // Berry consumption only fires when the hit landed on
                // the pokemon (not on its Substitute). `actual > 0`
                // already excludes sub-absorbed hits.
                if custom.is_none()
                    && !move_data.ohko.is_ohko()
                    && !unnerve_b
                    && resist_berry_triggered(
                        battle,
                        target,
                        defender_pkmn,
                        effective_type_b,
                        is_se_b,
                        false,
                    )
                    && sim_item_b == defender_pkmn.item
                {
                    si.push(Instruction::consume_item(target, sim_item_b.clone(), sim_last_item_b.clone()));
                    append_symbiosis_after_item_use(battle, &mut si, target, &sim_item_b);
                }
                if matches!(move_id.as_str(), "bugbite" | "pluck") {
                    let (stolen_item, stolen_last_item) = { let r = simulate_item_after(battle, &si, target); (r.0.clone(), r.1.clone()) };
                    let is_berry = battle
                        .dex
                        .get_item(&stolen_item)
                        .is_some_and(|item| item.is_berry);
                    if is_berry && item_can_be_taken_from_target_flat(battle, source, target) {
                        si.push(Instruction::consume_item(target, stolen_item.clone(), stolen_last_item.clone()));
                        append_stolen_berry_eat(battle, &mut si, source, &stolen_item);
                        append_cheek_pouch_after_berry_use(battle, &mut si, source, &stolen_item);
                    }
                }
                // Mid-turn Sitrus / Oran / pinch-berry. If the holder's
                // HP crosses the <=50% threshold, the berry fires
                // immediately rather than waiting for end-of-turn.
                if !killed && !unnerve_b && !item_is_suppressed_after(battle, &si, target) {
                    let post_damage_hp = defender_pkmn.hp.saturating_sub(actual);
                    if post_damage_hp > 0 {
                        let ripen = defender_pkmn.ability.as_str() == "ripen";
                        let item_removed_by_move =
                            matches!(move_id.as_str(), "knockoff" | "corrosivegas")
                                && item_can_be_taken_from_target_flat(battle, source, target)
                                && !defender_pkmn.item.is_empty();
                        let sim_item_b = simulate_item_after(battle, &si, target).0.clone();
                        let held_item_after_hit = if item_removed_by_move {
                            Id::none()
                        } else {
                            sim_item_b.clone()
                        };
                        // Heal Block blocks heal berries. Check both
                        // already-applied Heal Block AND any 100%-chance
                        // secondary that's about to add healblock
                        // (Psychic Noise) — onUpdate runs only after
                        // all secondaries resolve.
                        let heal_block_already =
                            simulate_volatile_present_after(battle, &si, target, &ID_HEALBLOCK);
                        let mut secondary_will_add_healblock = false;
                        if let Some(secs) = move_data.secondaries.as_ref() {
                            for sec in secs {
                                if sec.volatile_status.as_deref() == Some("healblock")
                                    && sec.chance.unwrap_or(0) >= 100
                                {
                                    secondary_will_add_healblock = true;
                                    break;
                                }
                            }
                        }
                        if let Some(sec) = move_data.secondary.as_ref() {
                            if sec.volatile_status.as_deref() == Some("healblock")
                                && sec.chance.unwrap_or(0) >= 100
                            {
                                secondary_will_add_healblock = true;
                            }
                        }
                        let heal_blocked_imminent =
                            heal_block_already || secondary_will_add_healblock;
                        if heal_blocked_imminent
                            && matches!(
                                held_item_after_hit.as_str(),
                                "sitrusberry"
                                    | "oranberry"
                                    | "figyberry"
                                    | "wikiberry"
                                    | "magoberry"
                                    | "aguavberry"
                                    | "iapapaberry"
                                    | "berryjuice"
                            )
                        {
                            // Re-evaluated by apply_hp_threshold_items
                            // after secondaries, where Heal Block blocks
                            // the berry from eating.
                        } else if hp_threshold_item_triggers_at(
                            &held_item_after_hit,
                            post_damage_hp,
                            defender_pkmn.maxhp,
                            defender_pkmn.ability.as_str(),
                        ) {
                            if let Some(heal) = hp_threshold_item_heal_amount(
                                &held_item_after_hit,
                                defender_pkmn.maxhp,
                                ripen,
                            ) {
                                let cap = defender_pkmn.maxhp - post_damage_hp;
                                let actual_heal = heal.min(cap);
                                if actual_heal > 0 {
                                    si.push(Instruction::Heal {
                                        pokemon: target,
                                        amount: actual_heal,
                                    });
                                }
                                let (_, last_item_after_hit) =
                                    simulate_item_after(battle, &si, target);
                                let last_item_after_hit = last_item_after_hit.clone();
                                si.push(Instruction::consume_item(
                                    target,
                                    held_item_after_hit.clone(),
                                    last_item_after_hit,
                                ));
                                append_symbiosis_after_item_use(
                                    battle,
                                    &mut si,
                                    target,
                                    &held_item_after_hit,
                                );
                            }
                        }
                    }
                }
            }

            // Final Gambit: user faints after dealing damage equal to
            // their current HP.
            if move_id.as_str() == "finalgambit" {
                let src = battle.get_pokemon(source);
                if src.hp > 0 && !src.fainted {
                    si.push(Instruction::Damage {
                        pokemon: source,
                        amount: src.hp,
                    });
                    si.push(Instruction::faint(
                        source,
                        battle.sides[source.side].current_slot(source.index),
                        src.boosts,
                    ));
                }
            }

            // Fire-type or thawsTarget moves (Matcha Gotcha, Scald,
            // Steam Eruption) cure a frozen target on hit. Does NOT
            // run through substitutes — sub_absorbed hits already
            // `continue` above.
            if !killed {
                let defender_status = battle.get_pokemon(target).status;
                if defender_status == crate::types::StatusCondition::Frz {
                    let attacker_pkmn = battle.get_pokemon(source);
                    let (ability_move_type, _) = override_move_type(attacker_pkmn, move_data);
                    let eff_type = move_specific_type_override(
                        move_id.as_str(),
                        ability_move_type,
                        battle,
                        attacker_pkmn,
                    );
                    if eff_type == PokemonType::Fire || move_data.thaws_target {
                        si.push(Instruction::SetStatus {
                            pokemon: target,
                            old_status: crate::types::StatusCondition::Frz,
                            new_status: crate::types::StatusCondition::None,
                            old_status_state: battle.get_pokemon(target).status_state.clone(),
                            new_status_state: crate::effect::EffectState::default(),
                        });
                    }
                }
            }

            // Knock Off / Corrosive Gas: remove target's item after a
            // direct hit (BP boost already applied above). Item is
            // removed even if the target faints.
            if !sub_absorbed && direct_hit_landed_on_target {
                append_direct_hit_item_removal(battle, &mut si, source, move_id, target);
            }

            // Sticky Barb: on contact, transfers from holder to a
            // bare-handed attacker. Skipped if the holder fainted from
            // the hit.
            if contact && !killed {
                let attacker_after = battle.get_pokemon(source);
                let defender_after = battle.get_pokemon(target);
                if defender_after.item.as_str() == "stickybarb"
                    && attacker_after.item.is_empty()
                    && !attacker_after.fainted
                    && attacker_after.hp > 0
                {
                    si.push(Instruction::consume_item(
                        target,
                        defender_after.item.clone(),
                        defender_after.last_item.clone(),
                    ));
                    si.push(Instruction::SetItem {
                        pokemon: source,
                        old_item: attacker_after.item.clone(),
                        new_item: Id::new("stickybarb"),
                        old_last_item: attacker_after.last_item.clone(),
                        new_last_item: attacker_after.item.clone(),
                    });
                }
            }

            append_thief_item_transfer(battle, &mut si, source, target, move_data, actual);
            append_magician_item_transfer(battle, &mut si, source, target, move_data, actual);

            // Rapid Spin / Mortal Spin: clear hazards on the user's
            // side and free the user from partial-trap volatiles.
            // Speed boost is handled via the secondary.self.boosts data.
            if actual > 0 && matches!(move_data.id.as_str(), "rapidspin" | "mortalspin") {
                for condition in [
                    "spikes",
                    "toxicspikes",
                    "stealthrock",
                    "stickyweb",
                    "gmaxsteelsurge",
                ] {
                    let id = Id::new(condition);
                    if let Some(old) = battle.sides[source.side]
                        .side_conditions
                        .get(&id)
                        .cloned()
                    {
                        si.push(Instruction::SetSideCondition {
                            side: source.side,
                            id,
                            old: Some(old),
                            new: None,
                        });
                    }
                }
                let attacker_now = battle.get_pokemon(source);
                for trap_id in [
                    "bind",
                    "wrap",
                    "firespin",
                    "whirlpool",
                    "clamp",
                    "sandtomb",
                    "magmastorm",
                    "infestation",
                    "thunderclaw",
                    "snaptrap",
                    "partiallytrapped",
                ] {
                    let id = Id::new(trap_id);
                    if let Some(state) = attacker_now.get_volatile(&id).cloned() {
                        si.push(Instruction::RemoveVolatile {
                            pokemon: source,
                            id,
                            state,
                        });
                    }
                }
            }

            if let Some([dn, dd]) = move_data.drain {
                if dd > 0
                    && (total_drain_damage > 0
                        || total_parental_bond_drain_heal > 0
                        || total_substitute_drain_damage > 0)
                {
                    let src = battle.get_pokemon(source);
                    let hp_heal = if parental_bond {
                        total_parental_bond_drain_heal
                    } else {
                        ((total_drain_damage as u64 * dn as u64 + dd as u64 / 2) / dd as u64) as u32
                    };
                    let sub_heal = ((total_substitute_drain_damage as u64 * dn as u64
                        + dd.saturating_sub(1) as u64)
                        / dd as u64) as u32;
                    let raw_heal = hp_heal.saturating_add(sub_heal);
                    let heal_cap = src.maxhp.saturating_sub(src.hp);
                    let heal = raw_heal.min(heal_cap);
                    if heal > 0 {
                        si.push(Instruction::Heal {
                            pokemon: source,
                            amount: heal,
                        });
                    }
                }
            }
            if total_attacker_contact_dmg > 0 && move_data.drain.is_some() {
                append_accumulated_contact_damage(
                    battle,
                    &mut si,
                    source,
                    total_attacker_contact_dmg,
                );
            }

            // Recoil: substitute-absorbed damage counts. Rock Head /
            // Magic Guard suppress — read the ability AFTER prior
            // instructions, since Wandering Spirit on contact can swap
            // Rock Head away before recoil fires.
            if let Some([rn, rd]) = move_data.recoil {
                if rd > 0 && total_recoil_damage > 0 {
                    let current_ability = simulate_ability_after(battle, &si, source);
                    let recoil_immune =
                        matches!(current_ability.as_str(), "rockhead" | "magicguard");
                    if !recoil_immune {
                        // Round half-up.
                        let raw = ((total_recoil_damage as u64 * rn as u64 + rd as u64 / 2)
                            / rd as u64) as u32;
                        push_self_damage_instruction(battle, &mut si, source, raw.max(1));
                    }
                }
            }

            // Struggle recoil: 1/4 max HP, independent of the regular
            // recoil table. Still fires when only the sub takes damage.
            if move_data.struggle_recoil || move_id.as_str() == "struggle" {
                let src = battle.get_pokemon(source);
                let amount = ((src.maxhp + 2) / 4).max(1);
                push_self_damage_instruction(battle, &mut si, source, amount);
            }

            append_mind_blown_recoil_if_needed(battle, source, move_data, &mut si);

            // Sub-absorbed hits run the self-damage / move-self-after
            // hooks above but skip the rest of the target-side pipeline.
            if sub_absorbed && actual == 0 {
                if move_data.category != Category::Status
                    && source != target
                    && spread_modifier.is_none()
                    && total_substitute_drain_damage > 0
                {
                    let atk = battle.get_pokemon(source);
                    let has_life_orb = atk.item.as_str() == "lifeorb";
                    let magic_guard = atk.ability.as_str() == "magicguard";
                    let sheer_force_suppresses = atk.ability.as_str() == "sheerforce"
                        && (move_data
                            .secondaries
                            .as_ref()
                            .map(|ss| !ss.is_empty())
                            .unwrap_or(false)
                            || move_data.secondary.is_some());
                    if has_life_orb
                        && !magic_guard
                        && !sheer_force_suppresses
                        && !item_is_suppressed_after(battle, &si, source)
                    {
                        let lo_dmg = atk.maxhp / 10;
                        push_self_damage_instruction_with_old_boosts(
                            battle, &mut si, source, lo_dmg, atk.boosts,
                        );
                    }
                }
                apply_scripted_substitute_damage_effects(
                    battle,
                    source,
                    move_data,
                    total_substitute_drain_damage,
                    &mut si,
                );
                if apply_self_after_move_effects {
                    append_move_self_after_effects(battle, source, move_data, &mut si);
                    append_throat_spray_after_sound_move(battle, source, move_data, &mut si);
                }
                let mut sub_branches = vec![si];
                if !deterministic_multi_hit_secondaries && !sheer_force_active {
                    sub_branches = apply_secondary_self_effect_branches(
                        battle,
                        source,
                        move_data,
                        sub_branches,
                        force_max,
                    );
                }
                for mut branch in sub_branches {
                    append_charge_consumption_if_not_spread(
                        battle,
                        source,
                        move_id,
                        move_data,
                        spread_modifier,
                        &mut branch,
                    );
                    if move_data.self_switch.is_some() && can_self_switch(battle, source) {
                        let (source_hp_after, _, source_fainted_after) =
                            simulate_hp_after(battle, &branch, source);
                        if source_hp_after > 0 && !source_fainted_after {
                            match self_switch_transfer_mode(&move_data.self_switch) {
                                SelfSwitchTransfer::BatonPass => {
                                    force_switch_one_baton_pass(battle, source, &mut branch);
                                }
                                SelfSwitchTransfer::ShedTail => {
                                    force_switch_one_shed_tail(battle, source, &mut branch);
                                }
                                SelfSwitchTransfer::None => {
                                    force_switch_one(battle, source, &mut branch);
                                }
                            }
                        }
                    }
                    out.push(branch);
                }
                continue;
            }

            if apply_self_after_move_effects {
                append_move_self_after_effects(battle, source, move_data, &mut si);
                append_throat_spray_after_sound_move(battle, source, move_data, &mut si);
            }

            // On-faint reactives: Aftermath (contact 1/4 to attacker)
            // and Innards Out (damage = actual dealt). Both require the
            // attacker still alive + non-Magic-Guard. Aftermath also
            // requires contact. Fires per-target so spread moves
            // trigger once per fainted target.
            if killed {
                let defender_ability = battle.get_pokemon(target).ability.clone();
                let atk_snap = battle.get_pokemon(source);
                let atk_alive_now = !atk_snap.fainted && atk_snap.hp > 0 && {
                    // Account for damage already booked on source this
                    // branch (e.g. Rocky Helmet above).
                    let mut hp_sim = atk_snap.hp;
                    let mut fainted_sim = atk_snap.fainted;
                    for inst in &si.instruction_list {
                        if let Instruction::Damage { pokemon, amount } = inst {
                            if *pokemon == source {
                                hp_sim = hp_sim.saturating_sub(*amount);
                            }
                        }
                        if let Instruction::SetFainted {
                            pokemon,
                            new_fainted,
                            ..
                        } = inst
                        {
                            if *pokemon == source {
                                fainted_sim = *new_fainted;
                            }
                        }
                    }
                    hp_sim > 0 && !fainted_sim
                };
                let mg_attacker = atk_snap.ability.as_str() == "magicguard";
                if atk_alive_now && !mg_attacker {
                    // Innards Out damages by the target's full HP loss
                    // from this move. On a multi-hit KO that's the sum
                    // of every hit, not just the final one, so walk all
                    // Damage instructions targeting `target` here.
                    let innards_out_damage_sum: u32 = si
                        .instruction_list
                        .iter()
                        .filter_map(|inst| match inst {
                            Instruction::Damage { pokemon, amount } if *pokemon == target => {
                                Some(*amount)
                            }
                            _ => None,
                        })
                        .sum();
                    let innards_out_damage = if innards_out_damage_sum > 0 {
                        innards_out_damage_sum
                    } else {
                        actual
                    };
                    let damage_to_attacker: u32 = match defender_ability.as_str() {
                        "aftermath" if contact => atk_snap.maxhp / 4,
                        "innardsout" => innards_out_damage,
                        _ => 0,
                    };
                    if damage_to_attacker > 0 {
                        let actual_atk = damage_to_attacker.min(atk_snap.hp);
                        si.push(Instruction::Damage {
                            pokemon: source,
                            amount: actual_atk,
                        });
                        if actual_atk >= atk_snap.hp {
                            si.push(Instruction::faint(
                                source,
                                battle.sides[source.side].current_slot(source.index),
                                atk_snap.boosts,
                            ));
                        }
                    }
                }
            }

            // KO-triggered attacker abilities (Moxie, Beast Boost,
            // Chilling/Grim Neigh, As One variants) fire after the
            // move fully resolves all targets — for spread moves the
            // boost doesn't surface between hits, so defer there.
            // Innards Out / Aftermath above are onDamagingHit reactions
            // which DO fire per-target on spreads.
            if killed && spread_modifier.is_none() {
                let (atk_hp_now, _, atk_fainted_now) = simulate_hp_after(battle, &si, source);
                let attacker_alive = atk_hp_now > 0 && !atk_fainted_now;

                let foe_side_has_pokemon_left =
                    side_has_available_pokemon_after(battle, &si, 1 - source.side);
                if attacker_alive && foe_side_has_pokemon_left {
                    let atk_ability = battle.get_pokemon(source).ability.clone();
                    let ko_boost: Option<crate::stats::BoostsTable> = match atk_ability.as_str() {
                        "moxie" | "chillingneigh" | "asonechillingneigh" | "asoneglastrier" => {
                            Some(crate::stats::BoostsTable {
                                atk: 1,
                                ..Default::default()
                            })
                        }
                        "grimneigh" | "asonegrimneigh" | "asonespectrier" => {
                            Some(crate::stats::BoostsTable {
                                spa: 1,
                                ..Default::default()
                            })
                        }
                        // Beast Boost: +1 to the attacker's highest
                        // unboosted non-HP stat. Tiebreak Atk > Def >
                        // SpA > SpD > Spe.
                        "beastboost" => {
                            let pkmn = battle.get_pokemon(source);
                            let stats_order = [
                                (
                                    current_unboosted_battle_stat(pkmn, StatName::Atk),
                                    crate::stats::BoostsTable {
                                        atk: 1,
                                        ..Default::default()
                                    },
                                ),
                                (
                                    current_unboosted_battle_stat(pkmn, StatName::Def),
                                    crate::stats::BoostsTable {
                                        def: 1,
                                        ..Default::default()
                                    },
                                ),
                                (
                                    current_unboosted_battle_stat(pkmn, StatName::SpA),
                                    crate::stats::BoostsTable {
                                        spa: 1,
                                        ..Default::default()
                                    },
                                ),
                                (
                                    current_unboosted_battle_stat(pkmn, StatName::SpD),
                                    crate::stats::BoostsTable {
                                        spd: 1,
                                        ..Default::default()
                                    },
                                ),
                                (
                                    current_unboosted_battle_stat(pkmn, StatName::Spe),
                                    crate::stats::BoostsTable {
                                        spe: 1,
                                        ..Default::default()
                                    },
                                ),
                            ];
                            let best = stats_order.iter().max_by_key(|(val, _)| *val).unwrap();
                            Some(best.1)
                        }
                        _ => None,
                    };
                    if let Some(boosts) = ko_boost {
                        emit_boost_instruction(battle, source, source, &boosts, &mut si);
                    }

                    // Fell Stinger: +3 Atk to the attacker on KO.
                    if move_id.as_str() == "fellstinger" {
                        let boosts = crate::stats::BoostsTable {
                            atk: 3,
                            ..Default::default()
                        };
                        emit_boost_instruction(battle, source, source, &boosts, &mut si);
                    }
                }

                // Soul-Heart: +1 SpA on any Pokemon fainting (not just
                // the holder's KO). Triggers across all active mons on
                // both sides.
                for side_idx in 0..battle.sides.len() {
                    for &slot in &battle.sides[side_idx].active {
                        if let Some(pi) = slot {
                            let handle = PokemonHandle {
                                side: side_idx,
                                index: pi,
                            };
                            if handle == target {
                                continue;
                            }
                            let (h_hp, _, h_fainted) = simulate_hp_after(battle, &si, handle);
                            if h_fainted || h_hp == 0 {
                                continue;
                            }
                            if battle.get_pokemon(handle).ability.as_str() == "soulheart" {
                                let spa_boost = crate::stats::BoostsTable {
                                    spa: 1,
                                    ..Default::default()
                                };
                                emit_boost_instruction(battle, handle, handle, &spa_boost, &mut si);
                            }
                        }
                    }
                }

                apply_receiver_on_ally_faint(battle, &mut si, target);
            }

            // On a KO, skip target-side followups but still apply
            // self-only secondaries (Ancient Power, Charge Beam) and
            // self-switch (U-turn, Volt Switch, Flip Turn, Parting Shot).
            if killed {
                let defender_pkmn = battle.get_pokemon(target);
                // Sand Spit fires even on a KO (not breakable). Deferred
                // on spread moves so per-target damage calc uses the
                // pre-spread weather snapshot.
                if actual > 0
                    && spread_modifier.is_none()
                    && defender_pkmn.ability.as_str() == "sandspit"
                {
                    let (current_weather, current_weather_state) =
                        simulate_weather_after(battle, &si);
                    if current_weather != Weather::Sandstorm
                        && !weather_change_blocked_by_strong_weather(
                            current_weather,
                            Weather::Sandstorm,
                        )
                    {
                        let state = weather_state_for(
                            Weather::Sandstorm,
                            "sandstorm",
                            defender_pkmn.item.as_str(),
                            Some(target),
                        );
                        si.push(Instruction::SetWeather {
                            old_weather: current_weather,
                            new_weather: Weather::Sandstorm,
                            old_state: current_weather_state,
                            new_state: state,
                        });
                        apply_forecast_for_weather_change(battle, Weather::Sandstorm, &mut si);
                    }
                }
                append_spicy_spray_burn(battle, source, target, move_data, &mut si);

                apply_scripted_damaging_move_effects(
                    battle,
                    source,
                    target,
                    move_data,
                    sheer_force_active,
                    actual,
                    direct_hit_landed_on_target,
                    &mut si,
                );
                append_contact_ability_replacement(
                    battle,
                    source,
                    target,
                    contact,
                    !protean_instructions.is_empty(),
                    &mut si,
                );
                if restore_fainted_target_ability {
                    append_faint_restored_ability(battle, &mut si, target);
                }
                if restore_fainted_source_ability {
                    append_faint_restored_ability(battle, &mut si, source);
                }

                let mut killed_branches: Vec<StateInstructions> = vec![si];
                if !deterministic_multi_hit_secondaries && !sheer_force_active {
                    killed_branches = apply_secondary_self_effect_branches(
                        battle,
                        source,
                        move_data,
                        killed_branches,
                        force_max,
                    );
                }

                if contact {
                    killed_branches = apply_contact_status_ability_branches(
                        battle,
                        source,
                        target,
                        move_data,
                        killed_branches,
                        force_max,
                        pre_move_status_update,
                    );
                    killed_branches = apply_cute_charm_branches(
                        battle,
                        source,
                        target,
                        killed_branches,
                        force_max,
                    );
                }

                if actual > 0 {
                    killed_branches = apply_cursed_body_branches(
                        battle,
                        source,
                        target,
                        move_id,
                        killed_branches,
                        force_max,
                    );
                }

                for mut branch in killed_branches {
                    append_ko_path_after_move_secondary_self_items(
                        battle,
                        &mut branch,
                        source,
                        target,
                        move_data,
                        actual,
                        spread_modifier.is_none(),
                    );
                    append_charge_consumption_if_not_spread(
                        battle,
                        source,
                        move_id,
                        move_data,
                        spread_modifier,
                        &mut branch,
                    );
                    if move_data.self_switch.is_some()
                        && can_self_switch(battle, source)
                        && side_has_available_pokemon_after(battle, &branch, 1 - source.side)
                    {
                        // Source may have been KO'd by Rough Skin /
                        // Rocky Helmet on a U-turn-style move.
                        let (atk_hp_now, _, atk_fainted_now) =
                            simulate_hp_after(battle, &branch, source);
                        if atk_hp_now > 0 && !atk_fainted_now {
                            match self_switch_transfer_mode(&move_data.self_switch) {
                                SelfSwitchTransfer::BatonPass => {
                                    force_switch_one_baton_pass(battle, source, &mut branch);
                                }
                                SelfSwitchTransfer::ShedTail => {
                                    force_switch_one_shed_tail(battle, source, &mut branch);
                                }
                                SelfSwitchTransfer::None => {
                                    force_switch_one(battle, source, &mut branch);
                                }
                            }
                        }
                    }
                    out.push(branch);
                }
                continue;
            }

            // Move-root volatile_status on a damaging move (the
            // partial-trap family — Fire Spin / Bind / Wrap / Whirlpool
            // / Clamp / Magma Storm / Sand Tomb / Infestation /
            // Thunder Cage / Snap Trap). Recharge's mustrecharge is
            // handled as a move.self volatile by
            // append_move_self_after_effects, so skip it here. Source
            // info is stashed on the state so EoT residual knows where
            // it came from.
            if let Some(vol_str) = &move_data.volatile_status {
                if vol_str != "mustrecharge" {
                    let vol_id = Id::new(vol_str);
                    let target_pkmn = battle.get_pokemon(target);
                    let blocked_by_sub = target_pkmn.has_volatile(&ID_SUBSTITUTE)
                        && !move_bypasses_target_substitute(battle, source, move_id, move_data);
                    let blocked_by_type = vol_str == "leechseed"
                        && target_pkmn.types.contains(&PokemonType::Grass);
                    let blocked_by_no_smack_down_effect =
                        vol_str == "smackdown" && !smack_down_volatile_applies(battle, target_pkmn);
                    let existing_volatile = target_pkmn.get_volatile(&vol_id).cloned();
                    let can_add_volatile =
                        existing_volatile.is_none() || vol_str == "partiallytrapped";
                    if !blocked_by_sub
                        && !blocked_by_type
                        && !blocked_by_no_smack_down_effect
                        && can_add_volatile
                    {
                        if let Some(old_state) = existing_volatile {
                            si.push(Instruction::RemoveVolatile {
                                pokemon: target,
                                id: vol_id.clone(),
                                state: old_state,
                            });
                        }
                        let mut state = crate::effect::EffectState::new(vol_id.clone());
                        if vol_str == "partiallytrapped" {
                            let src_pkmn = battle.get_pokemon(source);
                            let dur = partial_trap_duration(src_pkmn, config);
                            state.duration = Some(dur);
                            let divisor: i64 = if src_pkmn.item.as_str() == "bindingband" {
                                6
                            } else {
                                8
                            };
                            state.set("boundDivisor", crate::effect::EffectValue::Int(divisor));
                            state.set(
                                "source_side",
                                crate::effect::EffectValue::Int(source.side as i64),
                            );
                            state.set(
                                "source_index",
                                crate::effect::EffectValue::Int(source.index as i64),
                            );
                        } else if vol_str == "syrupbomb" {
                            state.duration = Some(4);
                            state.set(
                                "source_side",
                                crate::effect::EffectValue::Int(source.side as i64),
                            );
                            state.set(
                                "source_index",
                                crate::effect::EffectValue::Int(source.index as i64),
                            );
                        }
                        si.push(Instruction::AddVolatile {
                            pokemon: target,
                            id: vol_id,
                            state,
                        });
                    }
                }
            }

            apply_scripted_damaging_move_effects(
                battle,
                source,
                target,
                move_data,
                sheer_force_active,
                actual,
                direct_hit_landed_on_target,
                &mut si,
            );

            // Defender-side one-shot effects (Color Change, Mummy,
            // Cotton Down, Sand Spit). Per-hit on_damaging_hit_boost
            // is already stacked above; these are one-shot (idempotent
            // after first). None are breakable, so Mold Breaker /
            // Turboblaze / Teravolt do NOT suppress.
            if actual > 0 {
                let attacker_pkmn = battle.get_pokemon(source);
                let defender_pkmn = battle.get_pokemon(target);
                let (ability_move_type, _ate) = override_move_type(attacker_pkmn, move_data);
                let effective_type = move_specific_type_override(
                    move_id.as_str(),
                    ability_move_type,
                    battle,
                    attacker_pkmn,
                );

                // Color Change: target's type becomes the move's effective
                // type. Damaging moves only.
                if defender_pkmn.ability.as_str() == "colorchange"
                    && move_data.category != Category::Status
                    && !defender_pkmn.types.contains(&effective_type)
                {
                    si.push(Instruction::SetTypes {
                        pokemon: target,
                        old: defender_pkmn.types.clone(),
                        new: smallvec::smallvec![effective_type],
                    });
                }

                append_contact_ability_replacement(
                    battle,
                    source,
                    target,
                    contact,
                    !protean_instructions.is_empty(),
                    &mut si,
                );

                // Cotton Down: on being hit, lower every other active
                // pokemon's speed by 1 (foes and allies).
                if defender_pkmn.ability.as_str() == "cottondown" {
                    let mut others: Vec<PokemonHandle> = Vec::with_capacity(4);
                    for side_idx in 0..battle.sides.len() {
                        let side = &battle.sides[side_idx];
                        for slot in 0..side.active_slots {
                            if let Some(p_idx) = side.active[slot] {
                                let h = PokemonHandle::new(side_idx, p_idx);
                                if h != target && !side.pokemon[p_idx].fainted {
                                    others.push(h);
                                }
                            }
                        }
                    }
                    let spe_drop = crate::stats::BoostsTable {
                        spe: -1,
                        ..Default::default()
                    };
                    for other in others {
                        emit_boost_instruction(battle, other, target, &spe_drop, &mut si);
                    }
                }

                // Sand Spit: on being hit, set sandstorm. Deferred on
                // spread moves so per-target calc uses the pre-spread
                // weather snapshot.
                if spread_modifier.is_none() && defender_pkmn.ability.as_str() == "sandspit" {
                    let (current_weather, current_weather_state) =
                        simulate_weather_after(battle, &si);
                    if current_weather != Weather::Sandstorm
                        && !weather_change_blocked_by_strong_weather(
                            current_weather,
                            Weather::Sandstorm,
                        )
                    {
                        let state = weather_state_for(
                            Weather::Sandstorm,
                            "sandstorm",
                            defender_pkmn.item.as_str(),
                            Some(target),
                        );
                        si.push(Instruction::SetWeather {
                            old_weather: current_weather,
                            new_weather: Weather::Sandstorm,
                            old_state: current_weather_state,
                            new_state: state,
                        });
                        apply_forecast_for_weather_change(battle, Weather::Sandstorm, &mut si);
                    }
                }

                append_spicy_spray_burn(battle, source, target, move_data, &mut si);
            }

            // Always run the working-branch flow even with no
            // secondaries — the contact-status block below splits on
            // Static / Flame Body / Poison Point procs.
            let mut working: Vec<StateInstructions> = Vec::with_capacity(8);
            working.push(si);
            if !deterministic_multi_hit_secondaries {
                for sec in &secondaries {
                    if spread_modifier.is_some() && secondary_is_deferred_after_spread(sec) {
                        continue;
                    }
                    let raw_chance = sec.chance.unwrap_or(100).min(100) as f32 / 100.0;
                    let chance = if force_max { 1.0 } else { raw_chance };
                    let mut next: Vec<StateInstructions> = Vec::with_capacity(working.len() * 2);
                    for base in working {
                        if chance < 1.0 {
                            let mut skip = base.clone();
                            skip.percentage *= 1.0 - chance;
                            next.push(skip);
                        }
                        let mut trigger = base;
                        trigger.percentage *= chance;
                        apply_secondary_effect(
                            battle,
                            target,
                            source,
                            sec,
                            move_data,
                            &mut trigger,
                        );
                        next.push(trigger);
                    }
                    working = next;
                }
            }
            for branch in working.iter_mut() {
                apply_status_based_item_triggers(battle, branch);
            }
            // Defender's on-damaging-hit boosts (Stamina, Weak Armor)
            // resolve after move secondaries — branch-local so capped
            // stats see prior secondary drops first.
            let empty_boost_delta = crate::stats::BoostsTable::default();
            if accumulated_boost_delta != empty_boost_delta {
                for branch in working.iter_mut() {
                    emit_boost_instruction(
                        battle,
                        target,
                        target,
                        &accumulated_boost_delta,
                        branch,
                    );
                }
            }
            // Contact-status abilities: Static / Flame Body / Poison Point.
            // 30% chance per contact; each splits every working branch.
            // Skipped on Long Reach / Protective Pads / Magic Guard /
            // already-statused / immune attackers.
            if contact && spread_modifier.is_none() {
                working = apply_contact_status_ability_branches(
                    battle,
                    source,
                    target,
                    move_data,
                    working,
                    force_max,
                    pre_move_status_update,
                );
            }

            // Effect Spore: 30% chance on contact to status the
            // attacker. Canonical branch collapses to poison at 30%
            // rather than the 11%/10%/9% slp/par/psn split.
            if contact && actual > 0 && spread_modifier.is_none() {
                working = apply_effect_spore_branches(
                    battle, source, target, move_data, working, force_max,
                );
            }

            // Cute Charm: 30% chance on contact to infatuate the
            // attacker. Requires opposite, non-genderless genders.
            if contact && actual > 0 && spread_modifier.is_none() {
                working = apply_cute_charm_branches(battle, source, target, working, force_max);
            }

            // Cursed Body: 30% chance on any damaging hit (not
            // contact-gated) to disable the attacker's last-used move.
            // Aroma Veil block check is intentionally skipped here.
            if actual > 0 && spread_modifier.is_none() {
                working =
                    apply_cursed_body_branches(battle, source, target, move_id, working, force_max);
            }

            // Perish Body: on contact, both pokemon get a 4-turn
            // perishsong volatile. Skipped if either already has it or
            // is fainted.
            if contact && actual > 0 {
                let def_pkmn = battle.get_pokemon(target);
                if def_pkmn.ability.as_str() == "perishbody" {
                    let atk_pkmn = battle.get_pokemon(source);
                    let def_has = def_pkmn.has_volatile(&ID_PERISHSONG);
                    let atk_has = atk_pkmn.has_volatile(&ID_PERISHSONG);
                    let atk_alive = !atk_pkmn.fainted && atk_pkmn.hp > 0;
                    let def_alive = !def_pkmn.fainted && def_pkmn.hp > 0;
                    if atk_alive && def_alive {
                        let make_state = || {
                            let mut s = crate::effect::EffectState::new(ID_PERISHSONG.clone());
                            s.duration = Some(4);
                            s
                        };
                        for w in working.iter_mut() {
                            if !atk_has {
                                w.push(Instruction::AddVolatile {
                                    pokemon: source,
                                    id: ID_PERISHSONG.clone(),
                                    state: make_state(),
                                });
                            }
                            if !def_has {
                                w.push(Instruction::AddVolatile {
                                    pokemon: target,
                                    id: ID_PERISHSONG.clone(),
                                    state: make_state(),
                                });
                            }
                        }
                    }
                }
            }

            // Toxic Chain: 30% chance on any damaging hit (no contact
            // requirement) to badly-poison the target. Skipped per
            // branch if the target was already statused earlier this
            // turn (e.g. Sludge Bomb's psn secondary firing first).
            if actual > 0 && move_data.category != Category::Status {
                let atk_ab = battle.get_pokemon(source).ability.as_str();
                if atk_ab == "toxicchain" {
                    let defender_pkmn = battle.get_pokemon(target);
                    let blocked =
                        target_secondary_effect_blocked(battle, source, target, move_data);
                    let target_immune = status_target_immune(
                        defender_pkmn,
                        crate::types::StatusCondition::Tox,
                        move_data.move_type,
                    );
                    if !blocked && !target_immune {
                        let mut next: Vec<StateInstructions> =
                            Vec::with_capacity(working.len() * 2);
                        let raw_chance = 30.0 / 100.0;
                        let chance = if force_max { 1.0 } else { raw_chance };
                        for base in working {
                            let (target_status, target_status_state) =
                                simulate_status_after_with_optional_prefix(
                                    battle, &base, target, None,
                                );
                            if target_status != crate::types::StatusCondition::None {
                                next.push(base);
                                continue;
                            }
                            if chance < 1.0 {
                                let mut skip = base.clone();
                                skip.percentage *= 1.0 - chance;
                                next.push(skip);
                            }
                            let mut fire = base;
                            fire.percentage *= chance;
                            let state = fresh_status_state("tox");
                            fire.push(Instruction::SetStatus {
                                pokemon: target,
                                old_status: target_status,
                                new_status: crate::types::StatusCondition::Tox,
                                old_status_state: target_status_state,
                                new_status_state: state,
                            });
                            next.push(fire);
                        }
                        working = next;
                    }
                }
            }

            // Poison Touch: 30% chance on contact to poison the target.
            // Blocked by Shield Dust / Covert Cloak.
            if contact && actual > 0 {
                let atk_ab = battle.get_pokemon(source).ability.as_str();
                if atk_ab == "poisontouch" {
                    let defender_pkmn = battle.get_pokemon(target);
                    let blocked =
                        target_secondary_effect_blocked(battle, source, target, move_data);
                    let target_immune = status_target_immune(
                        defender_pkmn,
                        crate::types::StatusCondition::Psn,
                        move_data.move_type,
                    );
                    if !blocked && !target_immune {
                        let mut next: Vec<StateInstructions> =
                            Vec::with_capacity(working.len() * 2);
                        let raw_chance = 30.0 / 100.0;
                        let chance = if force_max { 1.0 } else { raw_chance };
                        for base in working {
                            if chance < 1.0 {
                                let mut skip = base.clone();
                                skip.percentage *= 1.0 - chance;
                                next.push(skip);
                            }
                            let mut fire = base;
                            fire.percentage *= chance;
                            let state = fresh_status_state("psn");
                            fire.push(Instruction::SetStatus {
                                pokemon: target,
                                old_status: defender_pkmn.status,
                                new_status: crate::types::StatusCondition::Psn,
                                old_status_state: defender_pkmn.status_state.clone(),
                                new_status_state: state,
                            });
                            next.push(fire);
                        }
                        working = next;
                    }
                }
            }

            if contact && actual > 0 {
                for w in working.iter_mut() {
                    append_pickpocket_item_transfer(battle, w, source, target);
                }
            }

            if apply_self_after_move_effects {
                for w in working.iter_mut() {
                    append_throat_spray_after_sound_move(battle, source, move_data, w);
                }
            }

            // King's Rock / Razor Fang / Stench: 10% flinch on any
            // damaging move. Skipped if the move already has a flinch
            // secondary. No contact requirement.
            if actual > 0 && move_data.category != Category::Status {
                let atk_item = battle.get_pokemon(source).item.as_str();
                let atk_ability = battle.get_pokemon(source).ability.as_str();
                let has_bonus_flinch_source =
                    matches!(atk_item, "kingsrock" | "razorfang") || atk_ability == "stench";
                let mut move_has_flinch = false;
                if let Some(ss) = &move_data.secondaries {
                    for s in ss {
                        if s.volatile_status.as_deref() == Some("flinch") {
                            move_has_flinch = true;
                            break;
                        }
                    }
                }
                if !move_has_flinch {
                    if let Some(s) = &move_data.secondary {
                        if s.volatile_status.as_deref() == Some("flinch") {
                            move_has_flinch = true;
                        }
                    }
                }
                if has_bonus_flinch_source && !move_has_flinch {
                    let target_pkmn = battle.get_pokemon(target);
                    let inner_focus = target_pkmn.ability.as_str() == "innerfocus";
                    let mold_break = matches!(
                        battle.get_pokemon(source).ability.as_str(),
                        "moldbreaker" | "turboblaze" | "teravolt"
                    );
                    let already_has_flinch = target_pkmn.has_volatile(&ID_FLINCH);
                    // Dynamaxed pokemon are flinch-immune.
                    let dynamax_immune = target_pkmn.has_volatile(&ID_DYNAMAX);
                    if !already_has_flinch && !(inner_focus && !mold_break) && !dynamax_immune {
                        let mut next: Vec<StateInstructions> =
                            Vec::with_capacity(working.len() * 2);
                        let raw_chance = 10.0 / 100.0;
                        let chance = if force_max { 1.0 } else { raw_chance };
                        for base in working {
                            if chance < 1.0 {
                                let mut skip = base.clone();
                                skip.percentage *= 1.0 - chance;
                                next.push(skip);
                            }
                            let mut fire = base;
                            fire.percentage *= chance;
                            let state = crate::effect::EffectState::new(ID_FLINCH.clone());
                            fire.push(Instruction::AddVolatile {
                                pokemon: target,
                                id: ID_FLINCH.clone(),
                                state,
                            });
                            next.push(fire);
                        }
                        working = next;
                    }
                }
            }

            // Life Orb: 10% max HP recoil on a damaging hit. Magic
            // Guard / Sheer Force suppress (the Sheer Force gate when
            // the suppressed move had a chance-secondary isn't modeled).
            if actual > 0
                && move_data.category != Category::Status
                && source != target
                && spread_modifier.is_none()
            {
                let atk = battle.get_pokemon(source);
                let magic_guard = atk.ability.as_str() == "magicguard";
                let sheer_force_suppresses = atk.ability.as_str() == "sheerforce"
                    && (move_data
                        .secondaries
                        .as_ref()
                        .map(|ss| !ss.is_empty())
                        .unwrap_or(false)
                        || move_data.secondary.is_some());
                if !magic_guard && !sheer_force_suppresses {
                    let lo_dmg = atk.maxhp / 10;
                    for w in working.iter_mut() {
                        let source_item = simulate_item_after(battle, w, source).0.clone();
                        if source_item.as_str() != "lifeorb" {
                            continue;
                        }
                        if item_is_suppressed_after(battle, w, source) {
                            continue;
                        }
                        push_self_damage_instruction_with_old_boosts(
                            battle, w, source, lo_dmg, atk.boosts,
                        );
                    }
                }
            }

            // Shell Bell heals 1/8 of damage dealt (not 1/8 max HP).
            // Substitute-absorbed damage doesn't heal (sub path returns
            // before reaching here).
            if actual > 0 && source != target && spread_modifier.is_none() {
                let heal = (actual / 8).max(1);
                for w in working.iter_mut() {
                    let held_item = simulate_item_after(battle, w, source).0.clone();
                    if held_item.as_str() != "shellbell" {
                        continue;
                    }
                    push_capped_heal_if_alive(battle, w, source, heal);
                }
            }

            // Force-switch (Dragon Tail / Circle Throw) drags the
            // target out; self-switch (U-turn / Volt Switch / Flip
            // Turn / Parting Shot / Baton Pass) swaps the user out.
            // KO path already returned above.
            if move_data.force_switch || move_data.self_switch.is_some() {
                for w in working.iter_mut() {
                    if move_data.force_switch
                        && source != target
                        && can_force_switch_target(battle, target)
                    {
                        force_switch_one(battle, target, w);
                    }
                    if move_data.self_switch.is_some() && can_self_switch(battle, source) {
                        let (target_hp_after, _, target_fainted_after) =
                            simulate_hp_after(battle, w, target);
                        if source != target && (target_fainted_after || target_hp_after == 0) {
                            continue;
                        }
                        match self_switch_transfer_mode(&move_data.self_switch) {
                            SelfSwitchTransfer::BatonPass => {
                                force_switch_one_baton_pass(battle, source, w);
                            }
                            SelfSwitchTransfer::ShedTail => {
                                force_switch_one_shed_tail(battle, source, w);
                            }
                            SelfSwitchTransfer::None => {
                                force_switch_one(battle, source, w);
                            }
                        }
                    }
                }
            }

            // Remove the `charge` volatile from the attacker after any
            // Electric-type move (other than Charge itself).
            append_charge_consumption_to_branches_if_not_spread(
                battle,
                source,
                move_id,
                move_data,
                spread_modifier,
                &mut working,
            );

            for w in working {
                out.push(w);
            }
        }
    }
    // Prepend any pre-move cure (freeze thaw, sleep wake) to every
    // branch except the move-failed branches, which already represent
    // the mon staying statused / not moving.
    prepend_pre_move_updates(
        &mut out,
        &pre_move_cure,
        &defrost_move_cure,
        &pre_move_sleep_wake,
        &pre_move_destiny_bond_clear,
        &protean_instructions,
        0,
    );
    if !metronome_instructions.is_empty() {
        for branch in out.iter_mut() {
            prepend_instruction_slice(branch, &metronome_instructions);
        }
    }
    if !protean_instructions.is_empty() {
        for branch in out.iter_mut() {
            append_late_switch_out_cleanup(battle, branch, source);
        }
    }
    // onUpdate-style item triggers fire right after damage / status
    // is booked, before end-of-turn residuals — berry eat handlers
    // proc the moment HP crosses 50% or a status sets.
    for branch in out.iter_mut() {
        append_fling_item_effects(battle, branch, source, target, move_data);
        apply_damaging_hit_item_triggers(battle, branch, move_id, Some(move_data), source, target);
        apply_hp_threshold_items(battle, branch);
        append_synchronize_after_status(battle, branch, source, target);
        apply_status_based_item_triggers(battle, branch);
        // Stat-drop and volatile-driven item triggers. Runs after all
        // stat drops have been booked, including self-drops.
        apply_boost_and_volatile_item_triggers(battle, branch, Some(move_id));
        apply_unburden_item_trigger(battle, branch);
    }
    out
}

pub fn generate_end_of_turn_instructions(battle: &Battle, si: &mut StateInstructions) {
    flow::end_turn::generate_end_of_turn_instructions(battle, si);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avg_damage_matches_roll_mean() {
        // 0.925 × 100 = 92
        assert_eq!(avg_damage(100), 92);
        // Large values don't overflow
        assert_eq!(avg_damage(1000), 925);
    }

    #[test]
    fn partition_rolls_all_kill_when_min_above_hp() {
        // max=100 → rolls 85..100. hp=50 means every roll kills.
        let (_survive, kills) = partition_rolls(100, 50);
        assert_eq!(kills, 16);
    }

    #[test]
    fn partition_rolls_no_kill_when_max_below_hp() {
        let (survive, kills) = partition_rolls(100, 101);
        assert_eq!(kills, 0);
        assert!(survive > 0);
    }

    #[test]
    fn partition_rolls_partial_kill() {
        // max=100, hp=93 → rolls 93..100 kill (8 kills)
        let (_survive, kills) = partition_rolls(100, 93);
        assert_eq!(kills, 8);
    }

    #[test]
    fn compressed_guaranteed_ko_collapses_to_one_branch() {
        let out = compressed_outcomes(200, 300, 50, 1.0 / 24.0, false);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].probability, 1.0);
    }

    #[test]
    fn compressed_cant_ko_branches_on_crit() {
        let out = compressed_outcomes(50, 75, 200, 1.0 / 24.0, false);
        // Two branches: crit vs no-crit
        assert_eq!(out.len(), 2);
        // No-crit branch has higher probability
        let crit = out.iter().find(|o| o.was_crit).unwrap();
        let no_crit = out.iter().find(|o| !o.was_crit).unwrap();
        assert!(no_crit.probability > crit.probability);
        assert!(crit.amount > no_crit.amount);
    }

    #[test]
    fn compressed_spanning_ko_branches_on_kill() {
        // max=100, hp=90 → some rolls kill, some don't
        let out = compressed_outcomes(100, 150, 90, 1.0 / 24.0, false);
        assert_eq!(out.len(), 2);
        let ko = out.iter().find(|o| o.amount == 90).unwrap();
        let survive = out.iter().find(|o| o.amount < 90).unwrap();
        // KO probability includes crit-guarantee + survive-range kill-rolls
        assert!(ko.probability > 0.0);
        assert!(survive.probability > 0.0);
        assert!((ko.probability + survive.probability - 1.0).abs() < 1e-5);
    }

    #[test]
    fn deterministic_branch_picker_prefers_ko_over_longer_survive_branch() {
        let target = PokemonHandle::new(0, 0);
        let mut ko = branch_with_percentage(0.25);
        ko.push(Instruction::Damage {
            pokemon: target,
            amount: 54,
        });
        ko.push(Instruction::faint(target, Some(0), Default::default()));

        let mut survive = branch_with_percentage(0.75);
        survive.push(Instruction::Damage {
            pokemon: target,
            amount: 53,
        });
        survive.push(Instruction::Heal {
            pokemon: target,
            amount: 26,
        });
        survive.push(Instruction::Damage {
            pokemon: target,
            amount: 26,
        });

        let best = best_deterministic_branch(&[survive, ko]);

        assert_eq!(best.instruction_list.len(), 2);
        assert!(matches!(
            best.instruction_list.first(),
            Some(Instruction::Damage { amount: 54, .. })
        ));
        assert!(matches!(
            best.instruction_list.get(1),
            Some(Instruction::SetFainted {
                new_fainted: true,
                ..
            })
        ));
    }
}
