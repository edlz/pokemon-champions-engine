//! Team-preview commit with revert for MCTS.
//!
//! Singles bring 3 (1 lead + 2 reserves); doubles bring 4 (2 leads + 2
//! reserves). 2v2 doubles slots are symmetric and bench order doesn't
//! matter, so the action is canonicalized as ascending `leads` +
//! ascending `reserves`. Unbrought pokemon stay in `side.pokemon` with
//! `brought = false` so `PokemonHandle` indices are stable across commit.

use super::*;
use crate::types::{GameType, RequestState};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamPreviewAction {
    /// Roster indices in active slots, sorted ascending.
    pub leads: Vec<usize>,
    /// Roster indices on the bench, sorted ascending.
    pub reserves: Vec<usize>,
}

impl TeamPreviewAction {
    pub fn brought_indices(&self) -> Vec<usize> {
        let mut all: Vec<usize> = self.leads.iter().chain(self.reserves.iter()).copied().collect();
        all.sort_unstable();
        all
    }
}

pub fn bring_n(game_type: GameType) -> usize {
    match game_type {
        GameType::Singles => 3,
        GameType::Doubles => 4,
    }
}

/// Byte-exact restoration snapshot for `revert_team_orders`.
pub struct TeamPreviewSnapshot {
    sides_active: [SideActiveSnapshot; 2],
    sides_pokemon_flags: [Vec<PokemonFlagSnapshot>; 2],
    request_state: RequestState,
}

#[derive(Clone)]
struct SideActiveSnapshot {
    active: Vec<Option<usize>>,
    active_slot_by_roster: Vec<Option<usize>>,
}

#[derive(Clone, Copy)]
struct PokemonFlagSnapshot {
    brought: bool,
    is_active: bool,
}

/// Validation: each action selects `bring_n(battle.game_type)` distinct
/// indices in range with `leads.len() == active_slots`. On error the
/// battle is untouched.
pub fn apply_team_orders(
    battle: &mut Battle,
    p1: &TeamPreviewAction,
    p2: &TeamPreviewAction,
) -> Result<TeamPreviewSnapshot, String> {
    validate_action(battle, 0, p1)?;
    validate_action(battle, 1, p2)?;

    let snapshot = TeamPreviewSnapshot {
        sides_active: [
            SideActiveSnapshot {
                active: battle.sides[0].active.clone(),
                active_slot_by_roster: battle.sides[0].active_slot_by_roster.clone(),
            },
            SideActiveSnapshot {
                active: battle.sides[1].active.clone(),
                active_slot_by_roster: battle.sides[1].active_slot_by_roster.clone(),
            },
        ],
        sides_pokemon_flags: [
            snapshot_flags(&battle.sides[0]),
            snapshot_flags(&battle.sides[1]),
        ],
        request_state: battle.request_state,
    };

    apply_to_side(&mut battle.sides[0], p1);
    apply_to_side(&mut battle.sides[1], p2);

    battle.request_state = RequestState::Move;

    Ok(snapshot)
}

/// Restore `battle` to its pre-`apply_team_orders` state.
pub fn revert_team_orders(battle: &mut Battle, snapshot: TeamPreviewSnapshot) {
    let TeamPreviewSnapshot {
        sides_active,
        sides_pokemon_flags,
        request_state,
    } = snapshot;

    let [snap0, snap1] = sides_active;
    battle.sides[0].active = snap0.active;
    battle.sides[0].active_slot_by_roster = snap0.active_slot_by_roster;
    battle.sides[1].active = snap1.active;
    battle.sides[1].active_slot_by_roster = snap1.active_slot_by_roster;

    let [flags0, flags1] = sides_pokemon_flags;
    restore_flags(&mut battle.sides[0], &flags0);
    restore_flags(&mut battle.sides[1], &flags1);

    battle.request_state = request_state;
}

fn snapshot_flags(side: &crate::side::Side) -> Vec<PokemonFlagSnapshot> {
    side.pokemon
        .iter()
        .map(|p| PokemonFlagSnapshot {
            brought: p.brought,
            is_active: p.is_active,
        })
        .collect()
}

fn restore_flags(side: &mut crate::side::Side, flags: &[PokemonFlagSnapshot]) {
    for (p, snap) in side.pokemon.iter_mut().zip(flags.iter()) {
        p.brought = snap.brought;
        p.is_active = snap.is_active;
    }
}

fn validate_action(
    battle: &Battle,
    side_idx: usize,
    action: &TeamPreviewAction,
) -> Result<(), String> {
    let side = &battle.sides[side_idx];
    let expected_brought = bring_n(battle.game_type);
    let expected_leads = side.active_slots;

    if action.leads.len() != expected_leads {
        return Err(format!(
            "side {} action.leads.len()={} but active_slots={}",
            side_idx,
            action.leads.len(),
            expected_leads
        ));
    }
    let total_brought = action.leads.len() + action.reserves.len();
    if total_brought != expected_brought {
        return Err(format!(
            "side {} brings {} pokemon but format expects {}",
            side_idx, total_brought, expected_brought
        ));
    }

    let roster_len = side.pokemon.len();
    let mut seen = vec![false; roster_len];
    for &idx in action.leads.iter().chain(action.reserves.iter()) {
        if idx >= roster_len {
            return Err(format!(
                "side {} action references out-of-range roster index {}",
                side_idx, idx
            ));
        }
        if seen[idx] {
            return Err(format!(
                "side {} action references duplicate roster index {}",
                side_idx, idx
            ));
        }
        seen[idx] = true;
    }

    if !is_sorted(&action.leads) {
        return Err(format!("side {} action.leads must be sorted", side_idx));
    }
    if !is_sorted(&action.reserves) {
        return Err(format!("side {} action.reserves must be sorted", side_idx));
    }

    Ok(())
}

fn is_sorted(slice: &[usize]) -> bool {
    slice.windows(2).all(|w| w[0] < w[1])
}

fn apply_to_side(side: &mut crate::side::Side, action: &TeamPreviewAction) {
    // Set `brought` defensively on every Pokemon (apply may be called
    // after a revert).
    for (i, pkmn) in side.pokemon.iter_mut().enumerate() {
        let in_brought =
            action.leads.iter().chain(action.reserves.iter()).any(|&b| b == i);
        pkmn.brought = in_brought;
        pkmn.is_active = false;
    }

    for slot in side.active.iter_mut() {
        *slot = None;
    }
    for entry in side.active_slot_by_roster.iter_mut() {
        *entry = None;
    }
    for (slot, &lead_idx) in action.leads.iter().enumerate() {
        side.set_active_slot(slot, Some(lead_idx));
        side.pokemon[lead_idx].is_active = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_helpers::{build_doubles_battle, build_singles_battle, default_pikachu_team};
    use crate::state::BattleState;

    fn pikachu_six() -> Vec<crate::pokemon_set::PokemonSet> {
        // The default-pikachu helper only ships 2 mons; team-preview
        // needs at least 6 to exercise bring-3/bring-4. Pad with
        // copies of the same set.
        let mut team = default_pikachu_team();
        while team.len() < 6 {
            team.push(team[0].clone());
        }
        team
    }

    fn assert_byte_equal(before: &BattleState, after: &BattleState) {
        let a = serde_json::to_value(before).unwrap();
        let b = serde_json::to_value(after).unwrap();
        assert_eq!(a, b, "battle state diverged after apply/revert");
    }

    #[test]
    fn singles_apply_revert_roundtrip() {
        let mut battle = build_singles_battle(pikachu_six(), pikachu_six(), 1);
        battle.request_state = RequestState::TeamPreview;
        // build_singles_battle's `finalize_battle_stats` sets pokemon[0]
        // active. Reset to a clean pre-team-preview shape for this test.
        for side in &mut battle.sides {
            side.active.iter_mut().for_each(|s| *s = None);
            side.active_slot_by_roster.iter_mut().for_each(|s| *s = None);
            for p in &mut side.pokemon {
                p.is_active = false;
            }
        }

        let before = BattleState::from_battle(&battle);

        let p1 = TeamPreviewAction {
            leads: vec![3],
            reserves: vec![1, 5],
        };
        let p2 = TeamPreviewAction {
            leads: vec![0],
            reserves: vec![2, 4],
        };
        let snap = apply_team_orders(&mut battle, &p1, &p2).expect("apply succeeds");

        // Sanity-check the post-apply state before reverting.
        assert_eq!(battle.request_state, RequestState::Move);
        assert_eq!(battle.sides[0].active[0], Some(3));
        assert!(battle.sides[0].pokemon[3].is_active);
        assert!(!battle.sides[0].pokemon[0].is_active);
        assert!(battle.sides[0].pokemon[3].brought);
        assert!(battle.sides[0].pokemon[1].brought);
        assert!(battle.sides[0].pokemon[5].brought);
        assert!(!battle.sides[0].pokemon[0].brought);
        assert!(!battle.sides[0].pokemon[2].brought);
        assert!(!battle.sides[0].pokemon[4].brought);

        revert_team_orders(&mut battle, snap);
        let after = BattleState::from_battle(&battle);
        assert_byte_equal(&before, &after);
    }

    #[test]
    fn doubles_apply_revert_roundtrip() {
        let mut battle = build_doubles_battle(pikachu_six(), pikachu_six(), 2);
        battle.request_state = RequestState::TeamPreview;
        for side in &mut battle.sides {
            side.active.iter_mut().for_each(|s| *s = None);
            side.active_slot_by_roster.iter_mut().for_each(|s| *s = None);
            for p in &mut side.pokemon {
                p.is_active = false;
            }
        }

        let before = BattleState::from_battle(&battle);

        let p1 = TeamPreviewAction {
            leads: vec![0, 2],
            reserves: vec![3, 5],
        };
        let p2 = TeamPreviewAction {
            leads: vec![1, 4],
            reserves: vec![0, 5],
        };
        let snap = apply_team_orders(&mut battle, &p1, &p2).expect("apply succeeds");

        assert_eq!(battle.sides[0].active.len(), 2);
        assert_eq!(battle.sides[0].active[0], Some(0));
        assert_eq!(battle.sides[0].active[1], Some(2));
        assert!(battle.sides[0].pokemon[0].is_active);
        assert!(battle.sides[0].pokemon[2].is_active);
        assert!(!battle.sides[0].pokemon[3].is_active);
        // brought: 0,2,3,5 ; not brought: 1,4
        assert!(battle.sides[0].pokemon[0].brought);
        assert!(battle.sides[0].pokemon[2].brought);
        assert!(battle.sides[0].pokemon[3].brought);
        assert!(battle.sides[0].pokemon[5].brought);
        assert!(!battle.sides[0].pokemon[1].brought);
        assert!(!battle.sides[0].pokemon[4].brought);

        revert_team_orders(&mut battle, snap);
        let after = BattleState::from_battle(&battle);
        assert_byte_equal(&before, &after);
    }

    #[test]
    fn validation_rejects_wrong_size() {
        let mut battle = build_singles_battle(pikachu_six(), pikachu_six(), 3);
        battle.request_state = RequestState::TeamPreview;
        let bad = TeamPreviewAction {
            leads: vec![0],
            reserves: vec![1, 2, 3], // 1+3 = 4, but singles brings 3
        };
        let good = TeamPreviewAction {
            leads: vec![0],
            reserves: vec![1, 2],
        };
        assert!(apply_team_orders(&mut battle, &bad, &good).is_err());
    }

    #[test]
    fn validation_rejects_duplicate_indices() {
        let mut battle = build_singles_battle(pikachu_six(), pikachu_six(), 4);
        battle.request_state = RequestState::TeamPreview;
        let dup = TeamPreviewAction {
            leads: vec![0],
            reserves: vec![0, 1], // 0 appears twice
        };
        let good = TeamPreviewAction {
            leads: vec![0],
            reserves: vec![1, 2],
        };
        assert!(apply_team_orders(&mut battle, &dup, &good).is_err());
    }

    #[test]
    fn validation_rejects_unsorted() {
        let mut battle = build_singles_battle(pikachu_six(), pikachu_six(), 5);
        battle.request_state = RequestState::TeamPreview;
        let unsorted = TeamPreviewAction {
            leads: vec![0],
            reserves: vec![5, 1], // out of order
        };
        let good = TeamPreviewAction {
            leads: vec![0],
            reserves: vec![1, 2],
        };
        assert!(apply_team_orders(&mut battle, &unsorted, &good).is_err());
    }
}
