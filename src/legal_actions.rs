use crate::battle::Battle;
use crate::effect::EffectValue;
use crate::engine::core::ids::{
    ID_COMMANDING, ID_DISABLE, ID_ENCORE, ID_GRAVITY, ID_HEALBLOCK, ID_IMPRISON, ID_LOCKEDMOVE,
    ID_MAGNETRISE, ID_MUSTRECHARGE, ID_PARTIALLYTRAPPED, ID_STRUGGLE, ID_STUFFCHEEKS, ID_TAUNT,
    ID_THROATCHOP, ID_TORMENT, ID_TWOTURNMOVE,
};
use crate::engine::{bring_n, ChoiceKind, MechanicKind, SlotAction, TeamPreviewAction};
use crate::id::Id;
use crate::pokemon::{MoveSlot, Pokemon, PokemonHandle};
use crate::side::Side;
use crate::types::{Category, GameType, MoveTarget, PokemonType};

/// Per-format legal-action shape:
/// - `Singles`: one `ChoiceKind` per side.
/// - `Doubles`: one `[SlotAction; 2]` per side.
/// - `ForceSwitch`: every legal switch-target assignment for currently-empty slots.
/// - `TeamPreview`: every legal `(leads, reserves)` under the bring-N rule.
#[derive(Clone, Debug)]
pub enum LegalActions {
    Singles(Vec<ChoiceKind>),
    Doubles(Vec<[SlotAction; 2]>),
    ForceSwitch(Vec<Vec<usize>>),
    TeamPreview(Vec<TeamPreviewAction>),
}

pub fn enumerate_legal_actions(battle: &Battle, side_idx: usize) -> LegalActions {
    let side = &battle.sides[side_idx];

    let force_switch: Vec<usize> = side
        .active
        .iter()
        .enumerate()
        .filter_map(|(slot, maybe_idx)| {
            let idx = (*maybe_idx)?;
            let pkmn = &side.pokemon[idx];
            if pkmn.fainted && !pkmn.fainted_this_turn {
                Some(slot)
            } else {
                None
            }
        })
        .collect();

    if !force_switch.is_empty() {
        return enumerate_force_switch(battle, side_idx, &force_switch);
    }

    match battle.game_type {
        GameType::Singles => {
            let choices = enumerate_singles_choices(battle, side_idx);
            LegalActions::Singles(choices)
        }
        GameType::Doubles => {
            let combos = enumerate_doubles_choices(battle, side_idx);
            LegalActions::Doubles(combos)
        }
    }
}

/// Every legal `(leads, reserves)` partition for a side during team preview, in
/// sorted-ascending canonical form. Singles bring-3-of-6: 60. Doubles bring-4-of-6: 90.
pub fn enumerate_team_preview_actions(battle: &Battle, side_idx: usize) -> Vec<TeamPreviewAction> {
    let side = &battle.sides[side_idx];
    let roster_len = side.pokemon.len();
    let lead_count = side.active_slots;
    let total_brought = bring_n(battle.game_type);
    if total_brought > roster_len || lead_count > total_brought {
        return Vec::new();
    }
    let reserve_count = total_brought - lead_count;

    let mut out = Vec::new();
    for leads in combinations(roster_len, lead_count) {
        let remaining: Vec<usize> = (0..roster_len).filter(|i| !leads.contains(i)).collect();
        for reserve_idxs in combinations(remaining.len(), reserve_count) {
            let reserves: Vec<usize> = reserve_idxs.into_iter().map(|i| remaining[i]).collect();
            out.push(TeamPreviewAction {
                leads: leads.clone(),
                reserves,
            });
        }
    }
    out
}

/// Every k-element strictly-ascending subsequence of `0..n`.
fn combinations(n: usize, k: usize) -> Vec<Vec<usize>> {
    let mut out = Vec::new();
    if k > n {
        return out;
    }
    if k == 0 {
        out.push(Vec::new());
        return out;
    }
    let mut indices: Vec<usize> = (0..k).collect();
    loop {
        out.push(indices.clone());
        let mut i = k;
        while i > 0 {
            i -= 1;
            if indices[i] != i + n - k {
                indices[i] += 1;
                for j in (i + 1)..k {
                    indices[j] = indices[j - 1] + 1;
                }
                break;
            }
            if i == 0 {
                return out;
            }
        }
    }
}

fn enumerate_force_switch(
    battle: &Battle,
    side_idx: usize,
    force_slots: &[usize],
) -> LegalActions {
    let switches = get_available_switches(battle, side_idx);

    match battle.game_type {
        GameType::Singles => LegalActions::ForceSwitch(vec![switches]),
        GameType::Doubles => {
            // Build per-slot options and cross-product. A forced slot with no live bench
            // emits `Pass` so the live slot can still act.
            let slot_options = |slot: usize| -> Vec<SlotAction> {
                if force_slots.contains(&slot) {
                    let opts: Vec<SlotAction> =
                        switches.iter().copied().map(SlotAction::Switch).collect();
                    if opts.is_empty() {
                        return vec![SlotAction::Pass];
                    }
                    return opts;
                }
                {
                    // Mid-turn force-switch: a slot that already moved this turn must Pass —
                    // its action was resolved before the faint.
                    let already_moved = battle.sides[side_idx]
                        .active
                        .get(slot)
                        .and_then(|o| *o)
                        .map(|idx| battle.sides[side_idx].pokemon[idx].moved_this_turn)
                        .unwrap_or(false);
                    if already_moved {
                        return vec![SlotAction::Pass];
                    }
                    let actions = enumerate_slot_actions(battle, side_idx, slot);
                    if actions.is_empty() {
                        vec![SlotAction::Pass]
                    } else {
                        actions
                    }
                }
            };
            let slot0 = slot_options(0);
            let slot1 = slot_options(1);

            let mut combos = Vec::with_capacity(slot0.len() * slot1.len());
            for a0 in &slot0 {
                for a1 in &slot1 {
                    if let (SlotAction::Switch(s0), SlotAction::Switch(s1)) = (a0, a1) {
                        if s0 == s1 {
                            continue;
                        }
                    }
                    combos.push([a0.clone(), a1.clone()]);
                }
            }
            // Both slots forced but at most one bench mon alive: emit (Switch X, Pass)
            // and (Pass, Switch X) so MCTS picks the live one.
            if combos.is_empty() && force_slots.contains(&0) && force_slots.contains(&1) {
                for s in &switches {
                    combos.push([SlotAction::Switch(*s), SlotAction::Pass]);
                    combos.push([SlotAction::Pass, SlotAction::Switch(*s)]);
                }
            }
            if combos.is_empty() {
                combos.push([SlotAction::Pass, SlotAction::Pass]);
            }
            LegalActions::Doubles(combos)
        }
    }
}

fn enumerate_singles_choices(battle: &Battle, side_idx: usize) -> Vec<ChoiceKind> {
    let side = &battle.sides[side_idx];
    let Some(pkmn_idx) = side.active[0] else {
        return vec![ChoiceKind::Pass];
    };
    let pkmn = &side.pokemon[pkmn_idx];
    if pkmn.fainted {
        return vec![ChoiceKind::Pass];
    }

    let handle = PokemonHandle::new(side_idx, pkmn_idx);

    if pkmn.has_volatile(&ID_COMMANDING) {
        return vec![ChoiceKind::Pass];
    }

    if pkmn.has_volatile(&ID_MUSTRECHARGE) {
        return vec![ChoiceKind::Pass];
    }

    if let Some(forced_id) = get_forced_move(battle, handle) {
        // Forced moves (Encore, locked moves, two-turn release) never carry a mechanic.
        return vec![ChoiceKind::move_simple(forced_id)];
    }

    let mut choices = Vec::with_capacity(10);

    // Mechanic-carrying variants are emitted before plain moves so UCB1's untried-arms
    // walk surfaces them first.
    let mechanics = enabled_pokemon_mechanics(battle, side, pkmn);

    let usable = get_usable_move_ids(battle, side_idx, pkmn);
    if usable.is_empty() {
        for &m in &mechanics {
            if move_compatible_with_mechanic(battle, pkmn, &ID_STRUGGLE, m) {
                choices.push(ChoiceKind::move_with_mechanic(ID_STRUGGLE.clone(), m));
            }
        }
        choices.push(ChoiceKind::move_simple(ID_STRUGGLE.clone()));
    } else {
        let mut mech_choices: Vec<ChoiceKind> = Vec::new();
        for id in &usable {
            for &m in &mechanics {
                if move_compatible_with_mechanic(battle, pkmn, id, m) {
                    mech_choices.push(ChoiceKind::move_with_mechanic(id.clone(), m));
                }
            }
            choices.push(ChoiceKind::move_simple(id.clone()));
        }
        if !mech_choices.is_empty() {
            mech_choices.append(&mut choices);
            choices = mech_choices;
        }
    }

    if !is_trapped(battle, side_idx, 0) {
        for bench_idx in get_available_switches(battle, side_idx) {
            choices.push(ChoiceKind::Switch(bench_idx));
        }
    }

    choices
}

/// Mechanics this pokemon can activate now. Empty once the side has consumed its
/// once-per-battle mechanic. Order matters: Mega first, then `MechanicGates` field order —
/// UCB1 walks untried arms in this order at the root.
fn enabled_pokemon_mechanics(
    battle: &Battle,
    side: &Side,
    pkmn: &Pokemon,
) -> Vec<MechanicKind> {
    if side.mechanic_used {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(4);
    let gates = battle.mechanic_gates;
    if pkmn.can_mega_evo.is_some() {
        out.push(MechanicKind::Mega);
    }
    if gates.tera && pkmn.can_terastallize.is_some() && pkmn.terastallized.is_none() {
        out.push(MechanicKind::Tera);
    }
    if gates.zmove && pokemon_holds_z_crystal(battle, pkmn) {
        out.push(MechanicKind::ZMove);
    }
    if gates.dynamax {
        out.push(MechanicKind::Dynamax);
    }
    out
}

fn pokemon_holds_z_crystal(battle: &Battle, pkmn: &Pokemon) -> bool {
    battle
        .dex
        .get_item(&pkmn.item)
        .is_some_and(|item| item.z_move.is_some())
}

/// Mega/Tera/Dynamax are move-agnostic at legal-action enumeration. Z-Move pairs only
/// with damaging moves here; per-crystal compatibility is enforced at execution time.
fn move_compatible_with_mechanic(
    battle: &Battle,
    _pkmn: &Pokemon,
    move_id: &Id,
    mechanic: MechanicKind,
) -> bool {
    match mechanic {
        MechanicKind::Mega | MechanicKind::Tera | MechanicKind::Dynamax => true,
        MechanicKind::ZMove => battle
            .dex
            .get_move(move_id)
            .is_some_and(|m| m.category != Category::Status),
    }
}

fn enumerate_doubles_choices(battle: &Battle, side_idx: usize) -> Vec<[SlotAction; 2]> {
    let slot0_actions = enumerate_slot_actions(battle, side_idx, 0);
    let slot1_actions = enumerate_slot_actions(battle, side_idx, 1);

    if slot0_actions.is_empty() && slot1_actions.is_empty() {
        return vec![[SlotAction::Pass, SlotAction::Pass]];
    }
    if slot0_actions.is_empty() {
        return slot1_actions
            .into_iter()
            .map(|a1| [SlotAction::Pass, a1])
            .collect();
    }
    if slot1_actions.is_empty() {
        return slot0_actions
            .into_iter()
            .map(|a0| [a0, SlotAction::Pass])
            .collect();
    }

    let mut combos = Vec::with_capacity(slot0_actions.len() * slot1_actions.len());
    for a0 in &slot0_actions {
        for a1 in &slot1_actions {
            if let (SlotAction::Switch(s0), SlotAction::Switch(s1)) = (a0, a1) {
                if s0 == s1 {
                    continue;
                }
            }
            // At most one mechanic activation per side per turn, across mechanic types.
            // Per-slot enumeration emits them independently so the cross product would
            // otherwise pair them.
            if uses_mechanic(a0) && uses_mechanic(a1) {
                continue;
            }
            combos.push([a0.clone(), a1.clone()]);
        }
    }
    combos
}

#[inline]
fn uses_mechanic(a: &SlotAction) -> bool {
    matches!(
        a,
        SlotAction::Move {
            mechanic: Some(_),
            ..
        }
    )
}

fn enumerate_slot_actions(battle: &Battle, side_idx: usize, slot: usize) -> Vec<SlotAction> {
    let side = &battle.sides[side_idx];
    let Some(pkmn_idx) = side.active.get(slot).and_then(|o| *o) else {
        return vec![];
    };
    let pkmn = &side.pokemon[pkmn_idx];
    if pkmn.fainted {
        return vec![];
    }

    let handle = PokemonHandle::new(side_idx, pkmn_idx);

    if pkmn.has_volatile(&ID_COMMANDING) {
        return vec![SlotAction::Pass];
    }

    if pkmn.has_volatile(&ID_MUSTRECHARGE) {
        return vec![SlotAction::Pass];
    }

    if let Some(forced_id) = get_forced_move(battle, handle) {
        let targets = get_move_target_locs(battle, &forced_id, slot, side_idx);
        return targets
            .into_iter()
            .map(|t| SlotAction::move_simple(forced_id.clone(), t))
            .collect();
    }

    let mut actions = Vec::with_capacity(16);

    // Mechanic variants emit before plain (UCB1 untried-arms ordering hint).
    let mechanics = enabled_pokemon_mechanics(battle, side, pkmn);

    let usable = get_usable_move_ids(battle, side_idx, pkmn);
    if usable.is_empty() {
        for &m in &mechanics {
            if move_compatible_with_mechanic(battle, pkmn, &ID_STRUGGLE, m) {
                actions.push(SlotAction::move_with_mechanic(ID_STRUGGLE.clone(), 0, m));
            }
        }
        actions.push(SlotAction::move_simple(ID_STRUGGLE.clone(), 0));
    } else {
        // Mechanic variants accumulate in a sidecar so they emit before plain moves.
        let mut mech_actions: Vec<SlotAction> = Vec::new();
        let mut any_move_added = false;
        for id in &usable {
            let targets = get_move_target_locs(battle, id, slot, side_idx);
            for t in targets {
                for &m in &mechanics {
                    if move_compatible_with_mechanic(battle, pkmn, id, m) {
                        mech_actions.push(SlotAction::move_with_mechanic(id.clone(), t, m));
                    }
                }
                actions.push(SlotAction::move_simple(id.clone(), t));
                any_move_added = true;
            }
        }
        if !any_move_added {
            actions.push(SlotAction::move_simple(ID_STRUGGLE.clone(), 0));
        }
        if !mech_actions.is_empty() {
            mech_actions.append(&mut actions);
            actions = mech_actions;
        }
    }

    if !is_trapped(battle, side_idx, slot) {
        for bench_idx in get_available_switches(battle, side_idx) {
            actions.push(SlotAction::Switch(bench_idx));
        }
    }

    actions
}

fn get_forced_move(battle: &Battle, handle: PokemonHandle) -> Option<Id> {
    let pkmn = battle.get_pokemon(handle);

    if let Some(state) = pkmn.get_volatile(&ID_TWOTURNMOVE) {
        if let Some(EffectValue::Str(move_id)) = state.get("move") {
            return Some(Id::new(move_id));
        }
    }

    for vol_id in [&*ID_LOCKEDMOVE, &*ID_ENCORE] {
        let Some(state) = pkmn.get_volatile(vol_id) else {
            continue;
        };
        if let Some(EffectValue::Str(forced)) = state.get("move") {
            let forced_id = Id::new(forced);
            if move_slot_unusable(battle, pkmn, &forced_id) {
                return Some(ID_STRUGGLE.clone());
            }
            return Some(forced_id);
        }
    }

    None
}

fn move_slot_unusable(battle: &Battle, pkmn: &Pokemon, move_id: &Id) -> bool {
    let disabled_by_volatile = pkmn
        .volatiles
        .get(&*ID_DISABLE)
        .and_then(|state| state.get("move"))
        .and_then(|value| value.as_str())
        .is_some_and(|disabled_move| disabled_move == move_id.as_str());

    let slot_bad = pkmn.move_slots.iter().any(|slot| {
        slot.id == *move_id
            && (slot.disabled
                || slot.pp == 0
                || move_data_for_slot(battle, slot).is_some_and(|m| {
                    m.flags.cantusetwice
                        && pkmn.last_move.as_ref().is_some_and(|last| last == &slot.id)
                }))
    });

    disabled_by_volatile || slot_bad
}

fn move_data_for_slot<'a>(
    battle: &'a Battle,
    slot: &MoveSlot,
) -> Option<&'a crate::dex::moves::MoveData> {
    slot.move_index
        .and_then(|index| battle.dex.get_move_by_index(index))
        .or_else(|| battle.dex.get_move(&slot.id))
}

fn move_data_for_active_slot_move<'a>(
    battle: &'a Battle,
    move_id: &Id,
    active_slot: usize,
    side_idx: usize,
) -> Option<&'a crate::dex::moves::MoveData> {
    battle
        .sides
        .get(side_idx)
        .and_then(|side| side.active.get(active_slot))
        .and_then(|active| *active)
        .and_then(|pokemon_idx| battle.sides[side_idx].pokemon.get(pokemon_idx))
        .and_then(|pokemon| pokemon.move_slots.iter().find(|slot| slot.id == *move_id))
        .and_then(|slot| move_data_for_slot(battle, slot))
        .or_else(|| battle.dex.get_move(move_id))
}

fn get_usable_move_ids(battle: &Battle, side_idx: usize, pkmn: &Pokemon) -> Vec<Id> {
    let is_taunted = pkmn.has_volatile(&ID_TAUNT);
    let has_assault_vest = pkmn.item.as_str() == "assaultvest";
    let torment_active = pkmn.has_volatile(&ID_TORMENT);
    let throat_chopped = pkmn.has_volatile(&ID_THROATCHOP);
    let heal_blocked = pkmn.has_volatile(&ID_HEALBLOCK);
    let gravity_active = battle.field.has_pseudo_weather(&ID_GRAVITY);
    let choice_locked = get_choice_lock(pkmn);
    let opp_side = &battle.sides[1 - side_idx];
    let mut imprison_moves = Vec::new();
    for opp_active in &opp_side.active {
        let Some(opp_pi) = opp_active else { continue };
        let opp = &opp_side.pokemon[*opp_pi];
        if !opp.fainted && opp.has_volatile(&ID_IMPRISON) {
            imprison_moves.extend(opp.base_moves.iter());
        }
    }

    let has_berry = battle
        .dex
        .get_item(&pkmn.item)
        .is_some_and(|item| item.is_berry);

    let disabled_move_id: Option<&str> = pkmn
        .volatiles
        .get(&*ID_DISABLE)
        .and_then(|state| state.get("move"))
        .and_then(|value| value.as_str());

    let mut usable = Vec::with_capacity(4);

    for slot in &pkmn.move_slots {
        if slot.pp == 0 || slot.disabled {
            continue;
        }

        if let Some(locked_id) = &choice_locked {
            if slot.id != **locked_id {
                continue;
            }
        }

        if imprison_moves.iter().any(|move_id| **move_id == slot.id) {
            continue;
        }

        if disabled_move_id.is_some_and(|d| d == slot.id.as_str()) {
            continue;
        }

        let move_data = move_data_for_slot(battle, slot);
        if let Some(move_data) = move_data {
            if (is_taunted || has_assault_vest) && move_data.category == Category::Status {
                continue;
            }
            if throat_chopped && move_data.flags.sound {
                continue;
            }
            if heal_blocked && move_data.flags.heal {
                continue;
            }
            if gravity_active && move_data.flags.gravity {
                continue;
            }
        }

        if slot.id == *ID_STUFFCHEEKS && !has_berry {
            continue;
        }

        if torment_active && pkmn.last_move.as_ref().is_some_and(|last| last == &slot.id) {
            continue;
        }

        if move_data.is_some_and(|m| {
            m.flags.cantusetwice && pkmn.last_move.as_ref().is_some_and(|last| last == &slot.id)
        }) {
            continue;
        }

        usable.push(slot.id.clone());
    }

    usable
}

fn get_choice_lock(pkmn: &Pokemon) -> Option<&Id> {
    match pkmn.item.as_str() {
        "choiceband" | "choicescarf" | "choicespecs" => return pkmn.last_move.as_ref(),
        _ => {}
    }

    match pkmn.ability.as_str() {
        "gorillatactics" => pkmn.last_move.as_ref(),
        _ => None,
    }
}

fn is_trapped(battle: &Battle, side_idx: usize, slot: usize) -> bool {
    let side = &battle.sides[side_idx];
    let Some(pkmn_idx) = side.active.get(slot).and_then(|o| *o) else {
        return false;
    };
    let pkmn = &side.pokemon[pkmn_idx];

    let is_ghost = pkmn.types.contains(&PokemonType::Ghost);

    if pkmn.trapped && !is_ghost {
        return true;
    }
    if pkmn.has_volatile(&ID_PARTIALLYTRAPPED) && !is_ghost {
        return true;
    }
    if pkmn.has_volatile(&ID_LOCKEDMOVE) {
        return true;
    }

    let opp_idx = 1 - side_idx;
    let opp_side = &battle.sides[opp_idx];
    for opp_active in &opp_side.active {
        let Some(opp_pi) = opp_active else { continue };
        let opp = &opp_side.pokemon[*opp_pi];
        if opp.fainted {
            continue;
        }

        match opp.ability.as_str() {
            "shadowtag" => {
                if pkmn.ability.as_str() != "shadowtag" && !pkmn.types.contains(&PokemonType::Ghost)
                {
                    return true;
                }
            }
            "arenatrap" => {
                if is_grounded(battle, pkmn) && !pkmn.types.contains(&PokemonType::Ghost) {
                    return true;
                }
            }
            "magnetpull" => {
                if pkmn.types.contains(&PokemonType::Steel) {
                    return true;
                }
            }
            _ => {}
        }
    }

    false
}

fn is_grounded(battle: &Battle, pkmn: &Pokemon) -> bool {
    if battle.field.has_pseudo_weather(&ID_GRAVITY) {
        return true;
    }
    if pkmn.types.contains(&PokemonType::Flying) {
        return false;
    }
    if pkmn.ability.as_str() == "levitate" {
        return false;
    }
    if pkmn.has_volatile(&ID_MAGNETRISE) {
        return false;
    }
    if pkmn.item.as_str() == "airballoon" {
        return false;
    }
    true
}

fn get_available_switches(battle: &Battle, side_idx: usize) -> Vec<usize> {
    let side = &battle.sides[side_idx];
    let mut switches = Vec::with_capacity(4);
    for (i, pkmn) in side.pokemon.iter().enumerate() {
        if pkmn.is_active || pkmn.fainted || !pkmn.brought {
            continue;
        }
        switches.push(i);
    }
    switches
}

fn get_move_target_locs(battle: &Battle, move_id: &Id, slot: usize, side_idx: usize) -> Vec<i8> {
    if battle.game_type == GameType::Singles {
        return vec![0];
    }

    let target = move_data_for_active_slot_move(battle, move_id, slot, side_idx)
        .map(|m| m.target)
        .unwrap_or(MoveTarget::Normal);

    match target {
        MoveTarget::Normal | MoveTarget::AdjacentFoe | MoveTarget::Any => {
            let opp_idx = 1 - side_idx;
            let opp_side = &battle.sides[opp_idx];
            let mut targets = Vec::with_capacity(2);
            for (opp_slot, maybe_active) in opp_side.active.iter().enumerate() {
                if let Some(pi) = maybe_active {
                    if !opp_side.pokemon[*pi].fainted {
                        targets.push((opp_slot as i8) + 1);
                    }
                }
            }
            if targets.is_empty() {
                vec![1]
            } else {
                targets
            }
        }
        MoveTarget::AdjacentAlly => {
            let ally_slot = slot ^ 1;
            let side = &battle.sides[side_idx];
            if ally_slot < side.active.len() {
                if let Some(pi) = side.active[ally_slot] {
                    if !side.pokemon[pi].fainted {
                        return vec![-((ally_slot as i8) + 1)];
                    }
                }
            }
            vec![]
        }
        MoveTarget::AdjacentAllyOrSelf => {
            let mut targets = vec![-((slot as i8) + 1)];
            let ally_slot = slot ^ 1;
            let side = &battle.sides[side_idx];
            if ally_slot < side.active.len() {
                if let Some(pi) = side.active[ally_slot] {
                    if !side.pokemon[pi].fainted {
                        targets.push(-((ally_slot as i8) + 1));
                    }
                }
            }
            targets
        }
        _ => vec![0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::apply_team_orders;
    use crate::test_helpers::{build_doubles_battle, build_singles_battle, default_pikachu_team};
    use crate::types::RequestState;

    fn pikachu_six() -> Vec<crate::pokemon_set::PokemonSet> {
        let mut team = default_pikachu_team();
        while team.len() < 6 {
            team.push(team[0].clone());
        }
        team
    }

    #[test]
    fn singles_team_preview_emits_60_actions() {
        let battle = build_singles_battle(pikachu_six(), pikachu_six(), 11);
        let actions = enumerate_team_preview_actions(&battle, 0);
        assert_eq!(
            actions.len(),
            60,
            "singles bring-3-of-6: 6 leads × C(5,2) reserves"
        );
        // All actions must have lead.len() == 1 and reserves.len() == 2,
        // sorted, distinct, in 0..6.
        for a in &actions {
            assert_eq!(a.leads.len(), 1);
            assert_eq!(a.reserves.len(), 2);
            assert!(a.reserves[0] < a.reserves[1]);
            assert!(!a.reserves.contains(&a.leads[0]));
            for &i in a.leads.iter().chain(a.reserves.iter()) {
                assert!(i < 6);
            }
        }
        // No duplicates across the 60.
        let mut seen: std::collections::HashSet<(Vec<usize>, Vec<usize>)> = Default::default();
        for a in &actions {
            assert!(seen.insert((a.leads.clone(), a.reserves.clone())));
        }
    }

    #[test]
    fn doubles_team_preview_emits_90_actions() {
        let battle = build_doubles_battle(pikachu_six(), pikachu_six(), 12);
        let actions = enumerate_team_preview_actions(&battle, 0);
        assert_eq!(
            actions.len(),
            90,
            "doubles bring-4-of-6: C(6,2) lead pairs × C(4,2) reserves"
        );
        for a in &actions {
            assert_eq!(a.leads.len(), 2);
            assert_eq!(a.reserves.len(), 2);
            assert!(a.leads[0] < a.leads[1]);
            assert!(a.reserves[0] < a.reserves[1]);
            for &i in a.leads.iter().chain(a.reserves.iter()) {
                assert!(i < 6);
            }
            // Leads and reserves must be disjoint.
            for l in &a.leads {
                assert!(!a.reserves.contains(l));
            }
        }
    }

    #[test]
    fn switch_enumeration_filters_unbrought() {
        // After a team-preview commit, only brought non-active pokemon
        // appear in get_available_switches output. Unbrought = invalid
        // switch target.
        let mut battle = build_singles_battle(pikachu_six(), pikachu_six(), 13);
        battle.request_state = RequestState::TeamPreview;
        for side in &mut battle.sides {
            side.active.iter_mut().for_each(|s| *s = None);
            for p in &mut side.pokemon {
                p.is_active = false;
            }
        }
        let p1 = TeamPreviewAction {
            leads: vec![0],
            reserves: vec![2, 4],
        };
        let p2 = TeamPreviewAction {
            leads: vec![0],
            reserves: vec![1, 3],
        };
        let _snap = apply_team_orders(&mut battle, &p1, &p2).expect("apply ok");
        // Side 0 brought {0, 2, 4}; lead is 0; expected reserves = {2, 4}.
        let switches = get_available_switches(&battle, 0);
        assert_eq!(switches, vec![2, 4]);
    }

    fn count_mechanic_variants(choices: &[ChoiceKind], mechanic: MechanicKind) -> usize {
        choices
            .iter()
            .filter(|c| {
                matches!(
                    c,
                    ChoiceKind::Move {
                        mechanic: Some(m),
                        ..
                    } if *m == mechanic
                )
            })
            .count()
    }

    fn count_doubles_mechanic_variants(
        combos: &[[SlotAction; 2]],
        mechanic: MechanicKind,
    ) -> usize {
        combos
            .iter()
            .map(|combo| {
                combo
                    .iter()
                    .filter(|a| {
                        matches!(
                            a,
                            SlotAction::Move {
                                mechanic: Some(m),
                                ..
                            } if *m == mechanic
                        )
                    })
                    .count()
            })
            .sum()
    }

    #[test]
    fn singles_emits_no_mechanic_variants_with_gates_off() {
        let battle = build_singles_battle(pikachu_six(), pikachu_six(), 17);
        let legal = enumerate_legal_actions(&battle, 0);
        let LegalActions::Singles(choices) = legal else {
            panic!("expected singles");
        };
        assert_eq!(count_mechanic_variants(&choices, MechanicKind::Tera), 0);
        assert_eq!(count_mechanic_variants(&choices, MechanicKind::ZMove), 0);
        assert_eq!(count_mechanic_variants(&choices, MechanicKind::Dynamax), 0);
    }

    #[test]
    fn singles_tera_gate_emits_one_variant_per_usable_move() {
        let mut battle = build_singles_battle(pikachu_six(), pikachu_six(), 19);
        battle.mechanic_gates.tera = true;
        // Tera requires can_terastallize set on the active pokemon.
        let active_idx = battle.sides[0].active[0].unwrap();
        battle.sides[0].pokemon[active_idx].can_terastallize = Some(PokemonType::Electric);

        let LegalActions::Singles(choices) = enumerate_legal_actions(&battle, 0) else {
            panic!("expected singles");
        };
        let plain_moves = choices
            .iter()
            .filter(|c| {
                matches!(
                    c,
                    ChoiceKind::Move {
                        mechanic: None,
                        ..
                    }
                )
            })
            .count();
        let tera_moves = count_mechanic_variants(&choices, MechanicKind::Tera);
        assert!(plain_moves > 0);
        assert_eq!(tera_moves, plain_moves, "one Tera variant per usable move");
    }

    #[test]
    fn singles_only_one_mechanic_per_battle_after_use() {
        let mut battle = build_singles_battle(pikachu_six(), pikachu_six(), 21);
        battle.mechanic_gates.tera = true;
        battle.mechanic_gates.dynamax = true;
        let active_idx = battle.sides[0].active[0].unwrap();
        battle.sides[0].pokemon[active_idx].can_terastallize = Some(PokemonType::Electric);

        // Simulate the side having already used a mechanic this battle.
        battle.sides[0].mechanic_used = true;

        let LegalActions::Singles(choices) = enumerate_legal_actions(&battle, 0) else {
            panic!("expected singles");
        };
        assert_eq!(count_mechanic_variants(&choices, MechanicKind::Mega), 0);
        assert_eq!(count_mechanic_variants(&choices, MechanicKind::Tera), 0);
        assert_eq!(count_mechanic_variants(&choices, MechanicKind::Dynamax), 0);
    }

    #[test]
    fn doubles_drops_paired_mechanic_combos() {
        let mut battle = build_doubles_battle(pikachu_six(), pikachu_six(), 23);
        battle.mechanic_gates.dynamax = true;
        let LegalActions::Doubles(combos) = enumerate_legal_actions(&battle, 0) else {
            panic!("expected doubles");
        };
        // Dynamax gate enabled with no per-pokemon eligibility filter
        // means both slots can carry it independently — but the joint
        // cross product must drop the (Dyna, Dyna) pair, so the total
        // dynamax-tagged actions across all combos must be at most
        // (combos.len()) since at most one slot in any combo carries one.
        for combo in &combos {
            let dynamax_in_combo = combo
                .iter()
                .filter(|a| {
                    matches!(
                        a,
                        SlotAction::Move {
                            mechanic: Some(MechanicKind::Dynamax),
                            ..
                        }
                    )
                })
                .count();
            assert!(
                dynamax_in_combo <= 1,
                "no joint action may have both slots dynamax"
            );
        }
        assert!(count_doubles_mechanic_variants(&combos, MechanicKind::Dynamax) > 0);
    }

    #[test]
    fn enumerate_legal_actions_unaffected_by_team_preview_state() {
        // After Phase 2, enumerate_legal_actions does NOT mode-switch on
        // request_state — team-preview enumeration is its own explicit
        // entry point (enumerate_team_preview_actions). This guards
        // against future regressions where someone might wire the
        // dispatch back in and break every test fixture that builds
        // post-`battle.start()` shapes.
        let mut battle = build_singles_battle(pikachu_six(), pikachu_six(), 15);
        battle.request_state = RequestState::TeamPreview;
        let legal = enumerate_legal_actions(&battle, 0);
        assert!(
            matches!(legal, LegalActions::Singles(_)),
            "enumerate_legal_actions should still dispatch on game_type, ignoring TeamPreview state"
        );
    }
}
