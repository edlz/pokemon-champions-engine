//! Apply/reverse stress tests that exercise full instruction lists,
//! not just per-variant round-trips.
//!
//! The flat MCTS pattern is "single mutable Battle, walk down with
//! `apply_instructions`, walk back up with `reverse_instructions`". If
//! a multi-instruction sequence doesn't restore exact prior state, MCTS
//! corrupts itself silently during selection. These tests use the full
//! `BattleState::normalize().to_json()` as the equality oracle, so every
//! observable field must round-trip.

use champions_engine::battle::Battle;
use champions_engine::engine::{
    generate_end_of_turn_instructions, generate_instructions_from_choices, BranchConfig,
    ChoiceKind,
};
use champions_engine::id::Id;
use champions_engine::pokemon::PokemonHandle;
use champions_engine::pokemon_set::PokemonSet;
use champions_engine::prng::PrngSeed;
use champions_engine::state::BattleState;
use champions_engine::stats::{Nature, StatsTable};
use champions_engine::types::{GameType, SideId};

/// Reusable Pikachu set with a damaging move and a status move so the
/// emitted instruction lists hit both Damage and SetBoosts paths.
fn make_set() -> PokemonSet {
    PokemonSet {
        name: "Pikachu".to_string(),
        species: "Pikachu".to_string(),
        ability: "static".to_string(),
        moves: vec![
            "pound".to_string(),
            "thunderbolt".to_string(),
            "babydolleyes".to_string(),
            "nobleroar".to_string(),
            "breakingswipe".to_string(),
        ],
        level: 50,
        nature: Nature::Hardy,
        evs: StatsTable::default(),
        ivs: champions_engine::stats::default_ivs(),
        ..Default::default()
    }
}

fn populate_pokemon(battle: &mut Battle) {
    for side in &mut battle.sides {
        for pokemon in &mut side.pokemon {
            pokemon.maxhp = 200;
            pokemon.hp = 150;
            pokemon.move_slots = pokemon
                .base_moves
                .iter()
                .map(|mid| champions_engine::pokemon::MoveSlot {
                    id: mid.clone(),
                    move_index: None,
                    move_name: mid.as_str().to_string(),
                    pp: 32,
                    maxpp: 32,
                    target: None,
                    disabled: false,
                    disabled_source: None,
                    used: false,
                })
                .collect();
        }
    }
}

fn make_battle(seed: PrngSeed) -> Battle {
    let mut battle = champions_engine::battle::create_champions_battle(GameType::Singles, Some(seed));
    let data_dir = champions_engine::data_loader::find_data_dir()
        .expect("data directory not found — run tests from repo root");
    champions_engine::data_loader::load_champions_data(&mut battle.dex, &data_dir);

    battle.set_player(SideId::P1, "P1".to_string(), vec![make_set(), make_set()]);
    battle.set_player(SideId::P2, "P2".to_string(), vec![make_set(), make_set()]);
    battle.start();
    battle.sides[0].active = vec![Some(0)];
    battle.sides[1].active = vec![Some(0)];
    battle.sides[0].pokemon[0].is_active = true;
    battle.sides[1].pokemon[0].is_active = true;
    populate_pokemon(&mut battle);
    battle
}

fn snapshot(battle: &Battle) -> String {
    let mut state = BattleState::from_battle(battle);
    state.normalize();
    state
        .to_json()
        .expect("normalized BattleState should serialize")
}

fn p1_handle() -> PokemonHandle {
    PokemonHandle::new(0, 0)
}

fn p2_handle() -> PokemonHandle {
    PokemonHandle::new(1, 0)
}

fn deterministic_branch_config() -> BranchConfig {
    BranchConfig::compressed()
}

/// Generate the move-pair instruction list once; pick the most-likely
/// branch as the canonical "applied" sequence for round-trip testing.
fn move_pair_branch_or_panic(
    battle: &mut Battle,
    p1_choice: &ChoiceKind,
    p2_choice: &ChoiceKind,
) -> Vec<champions_engine::instruction::Instruction> {
    let config = deterministic_branch_config();
    let branches = generate_instructions_from_choices(
        battle,
        p1_handle(),
        p1_choice,
        p2_handle(),
        p2_choice,
        &config,
    );
    let best = branches
        .into_iter()
        .filter(|b| b.percentage > 0.0)
        .max_by(|a, b| {
            a.percentage
                .partial_cmp(&b.percentage)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .expect("expected at least one non-empty branch");
    best.instruction_list
}

/// Apply a single move pair, reverse it, and confirm the full normalized
/// BattleState is byte-identical to the pre-apply snapshot.
fn assert_round_trip_pair(battle: &mut Battle, p1: &ChoiceKind, p2: &ChoiceKind, label: &str) {
    let before = snapshot(battle);
    let insts = move_pair_branch_or_panic(battle, p1, p2);
    battle.apply_instructions(&insts);
    let mid = snapshot(battle);
    battle.reverse_instructions(&insts);
    let after = snapshot(battle);
    assert_ne!(
        before, mid,
        "{label}: applying instructions had no effect — branch was empty?"
    );
    assert_eq!(
        before, after,
        "{label}: state diverged after apply+reverse round trip"
    );
}

#[test]
fn full_turn_pound_vs_pound_round_trips() {
    let mut battle = make_battle(PrngSeed::Gen5([1, 2, 3, 4]));
    let p1 = ChoiceKind::move_simple(Id::new("pound"));
    let p2 = ChoiceKind::move_simple(Id::new("pound"));
    assert_round_trip_pair(&mut battle, &p1, &p2, "pound v pound");
}

#[test]
fn full_turn_thunderbolt_vs_pound_round_trips() {
    let mut battle = make_battle(PrngSeed::Gen5([2, 3, 4, 5]));
    let p1 = ChoiceKind::move_simple(Id::new("thunderbolt"));
    let p2 = ChoiceKind::move_simple(Id::new("pound"));
    assert_round_trip_pair(&mut battle, &p1, &p2, "thunderbolt v pound");
}

#[test]
fn full_turn_status_drop_round_trips() {
    let mut battle = make_battle(PrngSeed::Gen5([3, 4, 5, 6]));
    let p1 = ChoiceKind::move_simple(Id::new("babydolleyes"));
    let p2 = ChoiceKind::move_simple(Id::new("pound"));
    assert_round_trip_pair(&mut battle, &p1, &p2, "babydolleyes v pound");
}

#[test]
fn full_turn_spread_drop_round_trips() {
    let mut battle = make_battle(PrngSeed::Gen5([4, 5, 6, 7]));
    let p1 = ChoiceKind::move_simple(Id::new("breakingswipe"));
    let p2 = ChoiceKind::move_simple(Id::new("nobleroar"));
    assert_round_trip_pair(&mut battle, &p1, &p2, "breakingswipe v nobleroar");
}

#[test]
fn full_turn_switch_round_trips() {
    let mut battle = make_battle(PrngSeed::Gen5([5, 6, 7, 8]));
    let p1 = ChoiceKind::Switch(1);
    let p2 = ChoiceKind::move_simple(Id::new("pound"));
    assert_round_trip_pair(&mut battle, &p1, &p2, "switch p1 v pound p2");
}

#[test]
fn full_turn_with_end_of_turn_round_trips() {
    let mut battle = make_battle(PrngSeed::Gen5([6, 7, 8, 9]));
    let before = snapshot(&battle);

    let p1 = ChoiceKind::move_simple(Id::new("thunderbolt"));
    let p2 = ChoiceKind::move_simple(Id::new("pound"));
    let move_insts = move_pair_branch_or_panic(&mut battle, &p1, &p2);
    battle.apply_instructions(&move_insts);

    let mut eot = champions_engine::instruction::StateInstructions::new();
    generate_end_of_turn_instructions(&battle, &mut eot);
    battle.apply_instructions(&eot.instruction_list);

    let mid = snapshot(&battle);
    assert_ne!(
        before, mid,
        "full-turn + end-of-turn produced zero observable change"
    );

    // Reverse in LIFO order: end-of-turn first, then move pair.
    battle.reverse_instructions(&eot.instruction_list);
    battle.reverse_instructions(&move_insts);
    let after = snapshot(&battle);
    assert_eq!(
        before, after,
        "full-turn + end-of-turn round trip diverged"
    );
}

#[test]
fn multi_turn_sequence_round_trips() {
    let mut battle = make_battle(PrngSeed::Gen5([7, 8, 9, 10]));
    let pairs = [
        (
            ChoiceKind::move_simple(Id::new("pound")),
            ChoiceKind::move_simple(Id::new("babydolleyes")),
        ),
        (
            ChoiceKind::move_simple(Id::new("breakingswipe")),
            ChoiceKind::move_simple(Id::new("pound")),
        ),
        (
            ChoiceKind::move_simple(Id::new("thunderbolt")),
            ChoiceKind::move_simple(Id::new("nobleroar")),
        ),
    ];

    let baseline = snapshot(&battle);
    // Stack of applied instruction layers in apply-order. LIFO pop gives
    // reverse-order: end-of-turn-3, move-pair-3, end-of-turn-2, ... .
    let mut applied: Vec<Vec<champions_engine::instruction::Instruction>> = Vec::new();

    for (p1, p2) in &pairs {
        let move_insts = move_pair_branch_or_panic(&mut battle, p1, p2);
        battle.apply_instructions(&move_insts);
        applied.push(move_insts);
        let mut eot = champions_engine::instruction::StateInstructions::new();
        generate_end_of_turn_instructions(&battle, &mut eot);
        battle.apply_instructions(&eot.instruction_list);
        applied.push(eot.instruction_list);
        if battle.ended {
            break;
        }
    }

    let mid = snapshot(&battle);
    assert_ne!(
        baseline, mid,
        "multi-turn forward sequence produced zero observable change"
    );

    while let Some(layer) = applied.pop() {
        battle.reverse_instructions(&layer);
    }
    assert_eq!(
        baseline,
        snapshot(&battle),
        "multi-turn full unwind didn't return to baseline"
    );
}

/// Deterministic LCG so a failure can be reproduced from the seed.
struct LcgRng {
    state: u64,
}

impl LcgRng {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }
    fn next(&mut self) -> u64 {
        self.state = self
            .state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.state
    }
}

fn random_choice(rng: &mut LcgRng, side: usize, can_switch: bool) -> ChoiceKind {
    let move_pool: [&str; 5] = [
        "pound",
        "thunderbolt",
        "babydolleyes",
        "nobleroar",
        "breakingswipe",
    ];
    let _ = side;
    if can_switch && rng.next().is_multiple_of(8) {
        // Occasionally switch to slot 1 (we have 2 mons per side).
        ChoiceKind::Switch(1)
    } else {
        let n = rng.next() as usize;
        ChoiceKind::move_simple(Id::new(move_pool[n % move_pool.len()]))
    }
}

#[test]
fn random_full_turn_fuzz_round_trips() {
    // 50 randomly-selected move pairs; each must round-trip.
    let mut rng = LcgRng::new(0xC0FFEE);
    for iter in 0u16..50 {
        // Reset battle every iteration so we don't accumulate fainted /
        // switched state that would invalidate fixed slot-0 handles.
        let mut battle = make_battle(PrngSeed::Gen5([iter, iter * 2 + 1, iter * 3 + 2, 1]));
        let p1 = random_choice(&mut rng, 0, false);
        let p2 = random_choice(&mut rng, 1, false);
        let before = snapshot(&battle);
        let insts = move_pair_branch_or_panic(&mut battle, &p1, &p2);
        battle.apply_instructions(&insts);
        battle.reverse_instructions(&insts);
        let after = snapshot(&battle);
        assert_eq!(
            before, after,
            "fuzz iter {iter}: round trip diverged for ({:?}, {:?})",
            p1, p2
        );
    }
}

#[test]
fn random_chained_turns_fuzz_round_trips() {
    // 10 trials × 4-turn chains. Each trial must fully unwind to baseline.
    for trial in 0u16..10 {
        let mut rng = LcgRng::new(0xBABE_0000u64 ^ (trial as u64));
        let mut battle = make_battle(PrngSeed::Gen5([trial + 1, trial * 7 + 3, 5, 9]));
        let baseline = snapshot(&battle);
        let mut layers: Vec<Vec<champions_engine::instruction::Instruction>> = Vec::new();

        for _ in 0..4 {
            if battle.ended {
                break;
            }
            let p1 = random_choice(&mut rng, 0, false);
            let p2 = random_choice(&mut rng, 1, false);
            let move_insts = move_pair_branch_or_panic(&mut battle, &p1, &p2);
            battle.apply_instructions(&move_insts);
            let mut eot = champions_engine::instruction::StateInstructions::new();
            generate_end_of_turn_instructions(&battle, &mut eot);
            battle.apply_instructions(&eot.instruction_list);
            layers.push(move_insts);
            layers.push(eot.instruction_list);
        }

        while let Some(layer) = layers.pop() {
            battle.reverse_instructions(&layer);
        }
        let after = snapshot(&battle);
        assert_eq!(
            baseline, after,
            "chained-turns trial {trial}: state did not unwind to baseline"
        );
    }
}
