use super::*;
use super::targeting::redirect_target_with_effect;
use crate::engine::core::branching::pick_branch_by_unit;

/// PRNG-driven per-move branch sampler. Identical seeds produce
/// identical instruction lists, so MCTS can dedupe chance-node outcomes.
pub struct DoublesSampler {
    state: u64,
}

impl DoublesSampler {
    pub fn new(seed: u64) -> Self {
        let s = if seed == 0 { 0x9E3779B97F4A7C15 } else { seed };
        Self { state: s }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self
            .state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.state
    }

    pub(crate) fn unit_f32(&mut self) -> f32 {
        let bits = (self.next_u64() >> 40) as u32;
        bits as f32 / (1u32 << 24) as f32
    }
}

fn pick_outcome(
    outcomes: &[StateInstructions],
    sampler: Option<&mut DoublesSampler>,
) -> StateInstructions {
    match sampler {
        None => best_deterministic_branch(outcomes),
        Some(rng) => pick_branch_by_unit(outcomes, rng.unit_f32()),
    }
}

type PerTurnDamageBookkeepingRestore = (
    PokemonHandle,
    u32,
    u32,
    u32,
    u32,
    Option<PokemonHandle>,
    Option<PokemonHandle>,
    Vec<PokemonHandle>,
);
type PerTurnMoveBookkeepingRestore = (PokemonHandle, Option<Id>, Option<i8>, Option<bool>);

fn remember_damage_bookkeeping_restore_once(
    restore: &mut Vec<PerTurnDamageBookkeepingRestore>,
    battle: &Battle,
    handle: PokemonHandle,
) {
    if restore
        .iter()
        .any(|(stored_handle, ..)| *stored_handle == handle)
    {
        return;
    }

    let pokemon = battle.get_pokemon(handle);
    restore.push((
        handle,
        pokemon.last_damage,
        pokemon.hurt_this_turn,
        pokemon.physical_damage_this_turn,
        pokemon.special_damage_this_turn,
        pokemon.last_physical_attacker,
        pokemon.last_special_attacker,
        pokemon.hurt_by_this_turn.clone(),
    ));
}

fn remember_move_bookkeeping_restore_once(
    restore: &mut Vec<PerTurnMoveBookkeepingRestore>,
    battle: &Battle,
    handle: PokemonHandle,
) {
    if restore
        .iter()
        .any(|(stored_handle, ..)| *stored_handle == handle)
    {
        return;
    }

    let pokemon = battle.get_pokemon(handle);
    restore.push((
        handle,
        pokemon.last_move.clone(),
        pokemon.last_move_target_loc,
        pokemon.move_this_turn_result,
    ));
}

fn remember_and_mark_move_executed(
    restore: &mut Vec<PerTurnMoveBookkeepingRestore>,
    battle: &mut Battle,
    handle: PokemonHandle,
    move_id: &Id,
    target_loc: i8,
) {
    remember_move_bookkeeping_restore_once(restore, battle, handle);
    let pokemon = battle.get_pokemon_mut(handle);
    pokemon.last_move = Some(move_id.clone());
    pokemon.last_move_target_loc = Some(target_loc);
    pokemon.move_this_turn_result = Some(true);
}

fn append_and_apply_branch(
    battle: &mut Battle,
    composed: &mut StateInstructions,
    branch: &StateInstructions,
) {
    composed
        .instruction_list
        .extend(branch.instruction_list.iter().cloned());
    battle.apply_instructions(&branch.instruction_list);
}

fn append_and_apply_broken_link_cleanup(battle: &mut Battle, composed: &mut StateInstructions) {
    let mut cleanup = StateInstructions::new();
    cleanup_broken_trapped_trapper_links(battle, &mut cleanup);
    cleanup_broken_attract_links(battle, &mut cleanup);
    if cleanup.instruction_list.is_empty() {
        return;
    }
    append_and_apply_branch(battle, composed, &cleanup);
}

fn append_and_apply_picked_branch(
    battle: &mut Battle,
    composed: &mut StateInstructions,
    outcomes: &[StateInstructions],
    sampler: Option<&mut DoublesSampler>,
) -> StateInstructions {
    let picked = pick_outcome(outcomes, sampler);
    append_and_apply_branch(battle, composed, &picked);
    picked
}

fn side_or_field_status_move(move_data: &MoveData) -> bool {
    move_data.category == Category::Status
        && matches!(
            move_data.target,
            MoveTarget::FoeSide
                | MoveTarget::AllySide
                | MoveTarget::AllyTeam
                | MoveTarget::All
                | MoveTarget::Scripted
        )
}

fn canonical_side_or_field_status_target(
    battle: &Battle,
    source: PokemonHandle,
    targets: &[PokemonHandle],
    move_target: MoveTarget,
) -> PokemonHandle {
    match move_target {
        MoveTarget::FoeSide => targets.first().copied().unwrap_or_else(|| {
            let foe_side = 1 - source.side;
            let foe_idx = battle.sides[foe_side]
                .active
                .iter()
                .flatten()
                .copied()
                .next()
                .unwrap_or(0);
            PokemonHandle::new(foe_side, foe_idx)
        }),
        _ => source,
    }
}

fn generate_doubles_move_execution_outcomes(
    battle: &Battle,
    source: PokemonHandle,
    targets: &[PokemonHandle],
    move_target: MoveTarget,
    move_data: &MoveData,
    sleep_talk_called_move: Option<&Id>,
    move_fails_before_targeting: bool,
    config: &BranchConfig,
) -> Option<Vec<StateInstructions>> {
    let context = MoveExecutionContext::new(source, move_data, 0, config);
    if move_fails_before_targeting {
        Some(generate_before_move_only_outcomes(battle, context, true))
    } else if side_or_field_status_move(move_data) {
        let canonical_target =
            canonical_side_or_field_status_target(battle, source, targets, move_target);
        Some(generate_selected_or_called_move_outcomes(
            battle,
            context,
            canonical_target,
            sleep_talk_called_move,
        ))
    } else if matches!(move_target, MoveTarget::Self_) || targets.is_empty() {
        Some(generate_selected_or_called_move_outcomes(
            battle,
            context,
            source,
            sleep_talk_called_move,
        ))
    } else if targets.len() == 1 {
        Some(generate_selected_or_called_move_outcomes(
            battle,
            context,
            targets[0],
            sleep_talk_called_move,
        ))
    } else { sleep_talk_called_move.map(|called_move_id| generate_sleep_talk_called_move_outcomes(
            battle,
            source,
            targets[0],
            called_move_id,
            config,
        )) }
}

fn damage_bookkeeping_handles_for_branch(
    targets: &[PokemonHandle],
    instructions: &[Instruction],
) -> Vec<PokemonHandle> {
    let mut handles = targets.to_vec();
    for instruction in instructions {
        if let Instruction::Damage { pokemon, amount } = instruction {
            if *amount > 0 && !handles.contains(pokemon) {
                handles.push(*pokemon);
            }
        }
    }
    handles
}

// Entries bind to the Pokemon, not the slot: Ally Switch can move
// Pokemon between slots mid-turn and the queued move must follow.
#[derive(Clone, Debug)]
struct MoveActionEntry {
    side: usize,
    pokemon_idx: usize,
    move_id: Id,
    target_loc: i8,
    forced_move_active_at_enqueue: bool,
    forced_move_disabled_at_enqueue: bool,
    priority: i8,
    fractional_priority: f32,
    speed: u32,
    after_you_boosted: bool,
    round_boosted: bool,
    quashed: bool,
}

fn current_slot(battle: &Battle, side: usize, pokemon_idx: usize) -> Option<usize> {
    battle.sides[side].current_slot(pokemon_idx)
}

fn apply_doubles_pre_switch_phase(
    battle: &mut Battle,
    p1_actions: [&SlotAction; 2],
    p2_actions: [&SlotAction; 2],
) -> StateInstructions {
    let mut pre_switch = branch_with_percentage(1.0);

    let mut switch_queue: Vec<(
        usize, /* side */
        usize, /* slot */
        usize, /* new idx */
        u32,   /* speed */
    )> = Vec::with_capacity(4);
    for (slot, action) in p1_actions.iter().enumerate() {
        if let SlotAction::Switch(new_idx) = action {
            if let Some(cur) = battle.sides[0].active[slot] {
                let spe = effective_speed_with_field(battle, &battle.sides[0].pokemon[cur], 0);
                switch_queue.push((0, slot, *new_idx, spe));
            }
        }
    }
    for (slot, action) in p2_actions.iter().enumerate() {
        if let SlotAction::Switch(new_idx) = action {
            if let Some(cur) = battle.sides[1].active[slot] {
                let spe = effective_speed_with_field(battle, &battle.sides[1].pokemon[cur], 1);
                switch_queue.push((1, slot, *new_idx, spe));
            }
        }
    }
    switch_queue.sort_by(|a, b| b.3.cmp(&a.3)); // faster first
    for (side, slot, new_idx, _spe) in &switch_queue {
        let split = pre_switch.instruction_list.len();
        generate_switch_instructions(battle, *side, *slot, *new_idx, &mut pre_switch);
        let new_insts: Vec<Instruction> = pre_switch.instruction_list[split..].to_vec();
        battle.apply_instructions(&new_insts);
    }

    pre_switch
}

fn collect_side_move_actions(
    battle: &Battle,
    side_idx: usize,
    actions: &[&SlotAction],
    config: &BranchConfig,
    move_queue: &mut Vec<MoveActionEntry>,
) {
    for (slot, action) in actions.iter().enumerate() {
        if let Some(cur) = battle.sides[side_idx].active[slot] {
            let pkmn = &battle.sides[side_idx].pokemon[cur];
            let handle = PokemonHandle::new(side_idx, cur);
            let queued = match action {
                SlotAction::Move {
                    move_id,
                    target_loc,
                    ..
                } => Some((move_id.clone(), *target_loc)),
                SlotAction::Pass if pkmn.has_volatile(&ID_MUSTRECHARGE) => {
                    Some((ID_RECHARGE.clone(), 0))
                }
                _ => None,
            };
            if let Some((move_id, target_loc)) = queued {
                let forced_move_at_enqueue = forced_move_id(battle, handle);
                let forced_move_active_at_enqueue = forced_move_at_enqueue.is_some();
                let forced_move_disabled_at_enqueue = forced_move_at_enqueue
                    .as_ref()
                    .is_some_and(|forced| move_blocked_by_disable(battle, handle, forced));
                let redirected_move = redirect_forced_move_choice(battle, handle, &move_id);
                let priority = effective_priority(battle, &redirected_move, pkmn);
                let fractional_priority =
                    force_max_fractional_priority(battle, handle, &redirected_move, config);
                let speed = effective_speed_with_field(battle, pkmn, side_idx);
                move_queue.push(MoveActionEntry {
                    side: side_idx,
                    pokemon_idx: cur,
                    move_id: redirected_move,
                    target_loc,
                    forced_move_active_at_enqueue,
                    forced_move_disabled_at_enqueue,
                    priority,
                    fractional_priority,
                    speed,
                    after_you_boosted: false,
                    round_boosted: false,
                    quashed: false,
                });
            }
        }
    }
}

fn move_queue_cmp(
    trick_room: bool,
    a: &MoveActionEntry,
    b: &MoveActionEntry,
) -> std::cmp::Ordering {
    a.quashed
        .cmp(&b.quashed)
        .then_with(|| b.after_you_boosted.cmp(&a.after_you_boosted))
        .then_with(|| b.round_boosted.cmp(&a.round_boosted))
        .then_with(|| b.priority.cmp(&a.priority))
        .then_with(|| {
            b.fractional_priority
                .total_cmp(&a.fractional_priority)
                .then_with(|| {
                    if trick_room {
                        a.speed.cmp(&b.speed)
                    } else {
                        b.speed.cmp(&a.speed)
                    }
                })
        })
}

fn reorder_tied_actions_to_match_forced_order(
    battle: &Battle,
    pending: &mut [MoveActionEntry],
    config: &BranchConfig,
) {
    let Some(desired) = config.forced_tie_order.as_ref() else {
        return;
    };
    if desired.is_empty() || pending.len() < 2 {
        return;
    }

    let mut desired_rank = std::collections::HashMap::<(usize, String), usize>::new();
    for (rank, (side, species)) in desired.iter().enumerate() {
        desired_rank
            .entry((*side, species.to_lowercase()))
            .or_insert(rank);
    }

    let rank_for_entry = |entry: &MoveActionEntry| {
        let species = battle.sides[entry.side].pokemon[entry.pokemon_idx]
            .base_species
            .base_species_name()
            .to_lowercase();
        desired_rank
            .get(&(entry.side, species))
            .copied()
            .unwrap_or(usize::MAX)
    };

    let mut start = 0;
    while start < pending.len() {
        let mut end = start + 1;
        while end < pending.len()
            && pending[start].priority == pending[end].priority
            && pending[start].fractional_priority == pending[end].fractional_priority
            && pending[start].speed == pending[end].speed
        {
            end += 1;
        }
        if end - start > 1 {
            pending[start..end].sort_by_key(rank_for_entry);
        }
        start = end;
    }
}

fn sort_move_queue(battle: &Battle, pending: &mut [MoveActionEntry], config: &BranchConfig) {
    pending.sort_by(|a, b| move_queue_cmp(trick_room_applies_for_order(battle), a, b));
    reorder_tied_actions_to_match_forced_order(battle, pending, config);
}

fn collect_doubles_move_queue(
    battle: &Battle,
    p1_actions: [&SlotAction; 2],
    p2_actions: [&SlotAction; 2],
    config: &BranchConfig,
) -> Vec<MoveActionEntry> {
    let mut move_queue: Vec<MoveActionEntry> = Vec::with_capacity(4);
    if config.force_max_damage {
        collect_side_move_actions(battle, 1, &p2_actions, config, &mut move_queue);
        collect_side_move_actions(battle, 0, &p1_actions, config, &mut move_queue);
    } else {
        collect_side_move_actions(battle, 0, &p1_actions, config, &mut move_queue);
        collect_side_move_actions(battle, 1, &p2_actions, config, &mut move_queue);
    }
    sort_move_queue(battle, &mut move_queue, config);
    move_queue
}

fn refresh_pending_move_queue(
    battle: &Battle,
    pending: &mut [MoveActionEntry],
    config: &BranchConfig,
) {
    for entry in pending.iter_mut() {
        let handle = PokemonHandle::new(entry.side, entry.pokemon_idx);
        let forced_move = forced_move_id(battle, handle);
        let forced_rewrite = forced_move.is_some();
        let newly_forced_this_turn = forced_rewrite && !entry.forced_move_active_at_enqueue;
        let forced_disabled = forced_move
            .as_ref()
            .is_some_and(|forced| move_blocked_by_disable(battle, handle, forced));
        let forced_unusable = forced_move
            .as_ref()
            .is_some_and(|forced| forced_move_slot_unusable(battle, handle, forced));
        let forced_newly_disabled = forced_disabled && !entry.forced_move_disabled_at_enqueue;
        let redirected_move = if forced_newly_disabled
            || (newly_forced_this_turn && (forced_disabled || forced_unusable))
        {
            forced_move.clone().unwrap_or_else(|| entry.move_id.clone())
        } else {
            redirect_forced_move_choice(battle, handle, &entry.move_id)
        };
        let pkmn = &battle.sides[entry.side].pokemon[entry.pokemon_idx];
        entry.priority = effective_priority(battle, &redirected_move, pkmn);
        entry.fractional_priority =
            force_max_fractional_priority(battle, handle, &redirected_move, config);
        entry.speed = effective_speed_with_field(battle, pkmn, entry.side);
        if newly_forced_this_turn || redirected_move != entry.move_id {
            entry.target_loc = default_target_loc_for_forced_move(
                battle,
                handle,
                &redirected_move,
                entry.target_loc,
            );
            entry.round_boosted = false;
        }
        entry.move_id = redirected_move;
    }
    sort_move_queue(battle, pending, config);
}

fn prioritize_pending_round_actions(move_queue: &mut [MoveActionEntry], start: usize) {
    for pending in move_queue.iter_mut().skip(start) {
        if pending.move_id.as_str() == "round" {
            pending.round_boosted = true;
        }
    }
}

fn copycat_eligible_move_id(battle: &Battle, move_id: &Id) -> Option<Id> {
    let move_data = battle.dex.get_move(move_id)?;
    (!move_data.flags.failcopycat && !move_data.is_z.is_truthy() && !move_data.is_max.is_truthy())
        .then(|| move_id.clone())
}

fn priority_counter_move_fails(
    battle: &Battle,
    queue: &[MoveActionEntry],
    current_idx: usize,
    target: PokemonHandle,
) -> bool {
    let move_id = &queue[current_idx].move_id;
    let requires_target_attack = matches!(move_id.as_str(), "suckerpunch" | "thunderclap");
    let is_upper_hand = move_id.as_str() == "upperhand";
    if !requires_target_attack && !is_upper_hand {
        return false;
    }

    let target_side = &battle.sides[target.side];
    let Some(target_slot) = target_side.current_slot(target.index) else {
        return true;
    };

    let pending_target_move = queue
        .iter()
        .skip(current_idx + 1)
        .find(|entry| entry.side == target.side && entry.pokemon_idx == target.index);
    let _ = target_slot;
    let Some(pending) = pending_target_move else {
        return true;
    };

    let target_pkmn = battle.get_pokemon(target);
    if requires_target_attack && target_pkmn.has_volatile(&ID_MUSTRECHARGE) {
        return true;
    }

    let Some(target_move) = battle.dex.get_move(&pending.move_id) else {
        return true;
    };
    if requires_target_attack {
        target_move.category == Category::Status && target_move.id.as_str() != "mefirst"
    } else {
        target_move.priority <= 0 || target_move.category == Category::Status
    }
}

fn initialize_doubles_composed_branch(
    battle: &mut Battle,
    pre_switch: &StateInstructions,
    move_queue: &[MoveActionEntry],
) -> StateInstructions {
    let mut composed = branch_with_percentage(1.0);
    composed
        .instruction_list
        .extend(pre_switch.instruction_list.iter().cloned());
    for entry in move_queue {
        append_focus_punch_charge_if_selected(
            battle,
            &mut composed,
            PokemonHandle::new(entry.side, entry.pokemon_idx),
            &entry.move_id,
        );
    }
    let focus_punch_prefix_len = composed.instruction_list.len();
    if focus_punch_prefix_len > pre_switch.instruction_list.len() {
        battle.apply_instructions(&composed.instruction_list[pre_switch.instruction_list.len()..]);
    }
    composed
}

fn execute_doubles_move_phase(
    battle: &mut Battle,
    composed: &mut StateInstructions,
    move_queue: &mut [MoveActionEntry],
    config: &BranchConfig,
    per_turn_damage_bookkeeping_restore: &mut Vec<PerTurnDamageBookkeepingRestore>,
    per_turn_move_bookkeeping_restore: &mut Vec<PerTurnMoveBookkeepingRestore>,
    mut sampler: Option<&mut DoublesSampler>,
) {
    // Apply-as-you-go on a single mutable battle: per-move outcomes are
    // collapsed by `pick_outcome` because the full cross-product blows up.
    let mut copycat_last_move: Option<Id> = config.initial_copycat_last_move.clone();
    let mut entry_idx = 0;
    while entry_idx < move_queue.len() {
        refresh_pending_move_queue(battle, &mut move_queue[entry_idx..], config);
        let entry = move_queue[entry_idx].clone();
        let current_idx = entry_idx;
        entry_idx += 1;
        // The move follows the Pokemon (across Ally Switch / redirection),
        // not the slot it was queued from.
        if current_slot(battle, entry.side, entry.pokemon_idx).is_none() {
            continue;
        }
        let source = PokemonHandle::new(entry.side, entry.pokemon_idx);
        if battle.get_pokemon(source).fainted {
            continue;
        }
        let custap_prefix = custap_berry_activation_instructions(battle, source, config);
        if !custap_prefix.instruction_list.is_empty() {
            append_and_apply_branch(battle, composed, &custap_prefix);
        }

        if move_blocked_by_disable(battle, source, &entry.move_id) {
            let Some(move_data) = battle.dex.get_move(&entry.move_id) else {
                continue;
            };
            remember_move_bookkeeping_restore_once(
                per_turn_move_bookkeeping_restore,
                battle,
                source,
            );
            let outcomes = generate_disabled_move_fail_outcomes(
                battle,
                MoveExecutionContext::new(source, move_data, 0, config),
            );
            append_and_apply_picked_branch(battle, composed, &outcomes, sampler.as_deref_mut());
            continue;
        }

        if entry.move_id.as_str() == "recharge" {
            if let Some(outcome) = generate_mustrecharge_outcome(battle, source) {
                append_and_apply_branch(battle, composed, &outcome);
            }
            continue;
        }

        let sleep_talk_called_move = if entry.move_id.as_str() == "sleeptalk" {
            sleep_talk_called_move_id(battle, source)
        } else {
            None
        };
        let copycat_called_move = if entry.move_id.as_str() == "copycat" {
            copycat_last_move
                .as_ref()
                .and_then(|move_id| copycat_eligible_move_id(battle, move_id))
        } else {
            None
        };
        let execution_move_id = sleep_talk_called_move
            .as_ref()
            .or(copycat_called_move.as_ref())
            .unwrap_or(&entry.move_id);
        let bookkeeping_move_id = if copycat_called_move.is_some() {
            execution_move_id
        } else {
            &entry.move_id
        };

        // `get_move_arc` is a refcount bump so the owned move data can
        // be kept alive across the rest of the loop without fighting the
        // borrow checker on `&mut battle.sides`.
        let Some(move_data) = battle.dex.get_move_arc(execution_move_id) else {
            continue;
        };
        let mt = move_data.target;
        let later_actions_exist = move_queue.iter().skip(entry_idx).any(|pending| {
            if current_slot(battle, pending.side, pending.pokemon_idx).is_none() {
                return false;
            }
            let pkmn = &battle.sides[pending.side].pokemon[pending.pokemon_idx];
            !pkmn.fainted && pkmn.hp > 0
        });
        if move_requires_later_action(move_data.id.as_str()) && !later_actions_exist {
            let outcomes = if sleep_talk_called_move.is_some() {
                generate_sleep_talk_called_before_move_fail_outcomes(battle, source, config)
            } else {
                generate_before_move_only_outcomes(
                    battle,
                    MoveExecutionContext::new(source, &move_data, 0, config),
                    true,
                )
            };
            append_and_apply_picked_branch(battle, composed, &outcomes, sampler.as_deref_mut());
            continue;
        }
        let target_loc =
            stored_charge_target_loc(battle, source, &entry.move_id).unwrap_or(entry.target_loc);
        if let Some(outcomes) = generate_selected_target_charge_turn_outcomes(
            battle,
            source,
            execution_move_id,
            target_loc,
            config,
        ) {
            append_and_apply_picked_branch(battle, composed, &outcomes, sampler.as_deref_mut());
            remember_and_mark_move_executed(
                per_turn_move_bookkeeping_restore,
                battle,
                source,
                bookkeeping_move_id,
                target_loc,
            );
            // Charge turns update `lastMove`, so Copycat called later in
            // the same turn copies the charged move.
            copycat_last_move = Some(bookkeeping_move_id.clone());
            continue;
        }
        let expanding_force_spread = execution_move_id.as_str() == "expandingforce"
            && battle.field.terrain == Terrain::PsychicTerrain
            && is_grounded(battle.get_pokemon(source));
        let mut targets = if expanding_force_spread {
            resolve_targets(battle, source, MoveTarget::AllAdjacentFoes, target_loc)
        } else if move_targets_self_for_source(battle, source, execution_move_id) {
            vec![source]
        } else {
            resolve_scripted_targets_for_move(battle, source, execution_move_id, target_loc)
                .unwrap_or_else(|| resolve_targets(battle, source, mt, target_loc))
        };

        let mut was_redirected = false;
        if targets.len() == 1 {
            let move_type = move_data.move_type;
            let (redirected, redirected_by_effect) =
                redirect_target_with_effect(battle, source, targets[0], move_type, &move_data);
            was_redirected = redirected_by_effect;
            targets[0] = redirected;
        }
        let future_move_slot = move_data
            .flags
            .futuremove
            .then_some((1 - source.side, target_loc.abs().saturating_sub(1) as usize));
        let future_move_target = move_data
            .flags
            .futuremove
            .then(|| targets.first().copied())
            .flatten();

        targets.retain(|t| {
            let p = battle.get_pokemon(*t);
            !p.fainted && p.hp > 0
        });
        if targets.is_empty() {
            if let Some(target) = future_move_target {
                targets.push(target);
            }
        }
        if execution_move_id.as_str() == "dragondarts" && !was_redirected {
            let foe_side = 1 - source.side;
            let attacker = battle.get_pokemon(source);
            let (ability_move_type, _) = override_move_type(attacker, &move_data);
            let move_type = move_specific_type_override(
                execution_move_id.as_str(),
                ability_move_type,
                battle,
                attacker,
            );
            let dart_targets: Vec<PokemonHandle> = battle.sides[foe_side]
                .active
                .iter()
                .filter_map(|idx| *idx)
                .map(|idx| PokemonHandle::new(foe_side, idx))
                .filter(|handle| {
                    let pokemon = battle.get_pokemon(*handle);
                    !pokemon.fainted
                        && pokemon.hp > 0
                        && move_hits_semi_invulnerable_target(
                            battle,
                            source,
                            *handle,
                            execution_move_id,
                        )
                        && !(move_data.flags.protect
                            && !active_protective_volatiles(pokemon).is_empty())
                        && type_effectiveness_for_attack(
                            battle,
                            attacker,
                            pokemon,
                            execution_move_id,
                            move_type,
                            &pokemon.get_effective_types(),
                        ) != 0.0
                })
                .collect();
            if !dart_targets.is_empty() {
                targets = dart_targets;
            }
        }
        // Side/field status moves still resolve with no live individual
        // targets — the move attaches to a side condition, not a Pokemon.
        if targets.is_empty() && side_or_field_status_move(&move_data) {
        } else if targets.is_empty() && !matches!(mt, MoveTarget::Self_ | MoveTarget::AllySide) {
            if let Some((future_target_side, future_target_slot)) = future_move_slot {
                let mut future_branch = StateInstructions::new();
                let stance_change_instrs =
                    stance_change_instructions_for_move_use(battle, source, &move_data);
                future_branch
                    .instruction_list
                    .extend(stance_change_instrs.iter().cloned());
                append_future_move_slot_condition_for_slot(
                    battle,
                    source,
                    future_target_side,
                    future_target_slot,
                    execution_move_id,
                    &mut future_branch,
                );
                append_and_apply_branch(battle, composed, &future_branch);
                remember_move_bookkeeping_restore_once(
                    per_turn_move_bookkeeping_restore,
                    battle,
                    source,
                );
                let pokemon = battle.get_pokemon(source);
                let move_bookkeeping = move_bookkeeping_instructions(
                    &[],
                    pokemon,
                    source,
                    bookkeeping_move_id,
                    target_loc,
                    Some(true),
                );
                composed
                    .instruction_list
                    .extend(move_bookkeeping.iter().cloned());
                battle.apply_instructions(&move_bookkeeping);
                copycat_last_move = Some(bookkeeping_move_id.clone());
                if battle_ended_after(battle, &StateInstructions::new()) {
                    break;
                }
                continue;
            }
            let context = MoveExecutionContext::new(source, &move_data, target_loc, config);
            if let Some(outcomes) = generate_no_target_charge_release_outcomes(battle, context) {
                append_and_apply_picked_branch(battle, composed, &outcomes, sampler.as_deref_mut());
                continue;
            }
            if let Some(outcomes) =
                generate_no_target_charge_turn_outcomes(battle, source, execution_move_id, config)
            {
                append_and_apply_picked_branch(battle, composed, &outcomes, sampler.as_deref_mut());
                remember_and_mark_move_executed(
                    per_turn_move_bookkeeping_restore,
                    battle,
                    source,
                    &entry.move_id,
                    target_loc,
                );
                // Charge turns update `lastMove`, so Copycat called later
                // in the same turn copies the charged move.
                copycat_last_move = Some(entry.move_id.clone());
                continue;
            }
            remember_move_bookkeeping_restore_once(
                per_turn_move_bookkeeping_restore,
                battle,
                source,
            );
            let outcomes = generate_no_target_or_before_move_outcomes(battle, context);
            append_and_apply_picked_branch(battle, composed, &outcomes, sampler.as_deref_mut());
            continue;
        }

        let move_category = move_data.category;

        let counter_move_forced_fail = targets.len() == 1
            && priority_counter_move_fails(battle, move_queue, current_idx, targets[0]);
        let after_you_target_pending = execution_move_id.as_str() == "afteryou"
            && targets.len() == 1
            && move_queue.iter().skip(entry_idx).any(|pending| {
                pending.side == targets[0].side && pending.pokemon_idx == targets[0].index
            });
        let after_you_forced_fail =
            execution_move_id.as_str() == "afteryou" && !after_you_target_pending;
        let quash_target_pending = execution_move_id.as_str() == "quash"
            && targets.len() == 1
            && move_queue.iter().skip(entry_idx).any(|pending| {
                pending.side == targets[0].side
                    && pending.pokemon_idx == targets[0].index
                    && !pending.quashed
            });
        let quash_forced_fail =
            execution_move_id.as_str() == "quash" && !quash_target_pending;
        let imprisoned_move_fails = move_blocked_by_imprison(battle, source, execution_move_id);
        let move_fails_before_targeting = counter_move_forced_fail
            || after_you_forced_fail
            || quash_forced_fail
            || imprisoned_move_fails;
        let round_source_effect = entry.round_boosted && execution_move_id.as_str() == "round";
        let previous_round_state = if round_source_effect {
            battle.get_pokemon_mut(source).volatiles.insert(
                ID_ROUND.clone(),
                crate::effect::EffectState::new(ID_ROUND.clone()),
            )
        } else {
            None
        };
        let outcomes = generate_doubles_move_execution_outcomes(
            battle,
            source,
            &targets,
            mt,
            &move_data,
            sleep_talk_called_move.as_ref(),
            move_fails_before_targeting,
            config,
        )
        .unwrap_or_else(|| {
            generate_multi_target_hit_outcomes(battle, source, &targets, execution_move_id, config)
        });
        if round_source_effect {
            let pokemon = battle.get_pokemon_mut(source);
            match previous_round_state {
                Some(state) => {
                    pokemon.volatiles.insert(ID_ROUND.clone(), state);
                }
                None => {
                    pokemon.volatiles.remove(&*ID_ROUND);
                }
            }
        }

        let best = pick_outcome(&outcomes, sampler.as_deref_mut());
        let source_flinched_before_execution = battle.get_pokemon(source).has_volatile(&ID_FLINCH);
        let move_failed_before_execution = source_flinched_before_execution
            || instruction_list_marks_pre_execution_failure_lazy(
                &best.instruction_list,
                source,
                || {
                    targets.len() == 1
                        && move_failed_against_damage_immunity(
                            battle,
                            source,
                            targets[0],
                            execution_move_id,
                            move_category,
                        )
                },
            );

        append_and_apply_branch(battle, composed, &best);
        append_and_apply_broken_link_cleanup(battle, composed);
        if entry.move_id.as_str() == "struggle" && !move_failed_before_execution {
            let pokemon = battle.get_pokemon(source);
            composed
                .instruction_list
                .extend(move_bookkeeping_instructions(
                    &[],
                    pokemon,
                    source,
                    bookkeeping_move_id,
                    target_loc,
                    None,
                ));
        }
        for target in damage_bookkeeping_handles_for_branch(&targets, &best.instruction_list) {
            remember_damage_bookkeeping_restore_once(
                per_turn_damage_bookkeeping_restore,
                battle,
                target,
            );
        }
        apply_move_damage_bookkeeping(
            battle,
            &best.instruction_list,
            source,
            &targets,
            execution_move_id,
        );
        remember_move_bookkeeping_restore_once(per_turn_move_bookkeeping_restore, battle, source);
        let source_switched_out = instruction_list_switches_out(&best.instruction_list, source);
        if (counter_move_forced_fail || !move_failed_before_execution) && !source_switched_out {
            let pokemon = battle.get_pokemon(source);
            // `moveResultThisTurn = false` when a damaging move failed
            // to land on every resolved target; Stomping Tantrum and
            // Temper Flare read this next turn.
            let any_target_damaged = !targets.is_empty()
                && move_category != Category::Status
                && targets.iter().any(|t| {
                    best.instruction_list.iter().any(|inst| {
                        matches!(
                            inst,
                            Instruction::Damage { pokemon, amount } if pokemon == t && *amount > 0
                        )
                    })
                });
            let result = if counter_move_forced_fail {
                Some(false)
            } else if move_category != Category::Status
                && !targets.is_empty()
                && !any_target_damaged
            {
                Some(false)
            } else {
                Some(true)
            };
            let move_bookkeeping = move_bookkeeping_instructions(
                &[],
                pokemon,
                source,
                bookkeeping_move_id,
                target_loc,
                result,
            );
            composed
                .instruction_list
                .extend(move_bookkeeping.iter().cloned());
            battle.apply_instructions(&move_bookkeeping);
            copycat_last_move = Some(bookkeeping_move_id.clone());
        }

        if execution_move_id.as_str() == "round" && !move_failed_before_execution {
            prioritize_pending_round_actions(move_queue, entry_idx);
        }

        if after_you_target_pending && !move_failed_before_execution {
            let boosted_target = targets[0];
            for pending in move_queue.iter_mut().skip(entry_idx) {
                pending.after_you_boosted = pending.side == boosted_target.side
                    && pending.pokemon_idx == boosted_target.index;
            }
        }

        if quash_target_pending && !move_failed_before_execution {
            let quashed_target = targets[0];
            for pending in move_queue.iter_mut().skip(entry_idx) {
                if pending.side == quashed_target.side
                    && pending.pokemon_idx == quashed_target.index
                {
                    pending.quashed = true;
                }
            }
        }

        if battle_ended_after(battle, &StateInstructions::new()) {
            break;
        }
    }
}

fn finalize_doubles_turn_and_restore(
    battle: &mut Battle,
    composed: &mut StateInstructions,
    per_turn_damage_bookkeeping_restore: Vec<PerTurnDamageBookkeepingRestore>,
    per_turn_move_bookkeeping_restore: Vec<PerTurnMoveBookkeepingRestore>,
) {
    let mut eot = StateInstructions::new();
    generate_end_of_turn_instructions(battle, &mut eot);
    composed
        .instruction_list
        .extend(eot.instruction_list.iter().cloned());
    battle.apply_instructions(&eot.instruction_list);

    battle.reverse_instructions(&composed.instruction_list);
    for (
        handle,
        last_damage,
        hurt_this_turn,
        physical_damage_this_turn,
        special_damage_this_turn,
        last_physical_attacker,
        last_special_attacker,
        hurt_by_this_turn,
    ) in per_turn_damage_bookkeeping_restore
    {
        let pokemon = battle.get_pokemon_mut(handle);
        pokemon.last_damage = last_damage;
        pokemon.hurt_this_turn = hurt_this_turn;
        pokemon.physical_damage_this_turn = physical_damage_this_turn;
        pokemon.special_damage_this_turn = special_damage_this_turn;
        pokemon.last_physical_attacker = last_physical_attacker;
        pokemon.last_special_attacker = last_special_attacker;
        pokemon.hurt_by_this_turn = hurt_by_this_turn;
    }
    for (handle, last_move, last_move_target_loc, move_this_turn_result) in
        per_turn_move_bookkeeping_restore
    {
        let pokemon = battle.get_pokemon_mut(handle);
        pokemon.last_move = last_move;
        pokemon.last_move_target_loc = last_move_target_loc;
        pokemon.move_this_turn_result = move_this_turn_result;
    }

    composed.end_of_turn_triggered = true;
}

/// Doubles full-turn generator. Each per-move stochastic outcome is
/// collapsed via `best_deterministic_branch`; MCTS callers should use
/// [`generate_doubles_outcome_sampled`] instead.
pub fn generate_instructions_from_doubles_choices(
    battle: &mut Battle,
    p1_actions: [&SlotAction; 2],
    p2_actions: [&SlotAction; 2],
    config: &BranchConfig,
) -> Vec<StateInstructions> {
    vec![run_doubles_turn(battle, p1_actions, p2_actions, config, None)]
}

/// Doubles full-turn generator with PRNG-driven per-move sampling.
pub fn generate_doubles_outcome_sampled(
    battle: &mut Battle,
    p1_actions: [&SlotAction; 2],
    p2_actions: [&SlotAction; 2],
    config: &BranchConfig,
    sampler: &mut DoublesSampler,
) -> StateInstructions {
    run_doubles_turn(battle, p1_actions, p2_actions, config, Some(sampler))
}

fn run_doubles_turn(
    battle: &mut Battle,
    p1_actions: [&SlotAction; 2],
    p2_actions: [&SlotAction; 2],
    config: &BranchConfig,
    sampler: Option<&mut DoublesSampler>,
) -> StateInstructions {
    let pre_switch = apply_doubles_pre_switch_phase(battle, p1_actions, p2_actions);
    let mut move_queue = collect_doubles_move_queue(battle, p1_actions, p2_actions, config);
    let mut composed = initialize_doubles_composed_branch(battle, &pre_switch, &move_queue);
    let mut per_turn_damage_bookkeeping_restore: Vec<PerTurnDamageBookkeepingRestore> =
        Vec::with_capacity(4);
    let mut per_turn_move_bookkeeping_restore: Vec<PerTurnMoveBookkeepingRestore> =
        Vec::with_capacity(4);

    execute_doubles_move_phase(
        battle,
        &mut composed,
        &mut move_queue,
        config,
        &mut per_turn_damage_bookkeeping_restore,
        &mut per_turn_move_bookkeeping_restore,
        sampler,
    );
    finalize_doubles_turn_and_restore(
        battle,
        &mut composed,
        per_turn_damage_bookkeeping_restore,
        per_turn_move_bookkeeping_restore,
    );

    composed
}
