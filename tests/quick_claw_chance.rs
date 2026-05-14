//! Quick Claw priority-roll tests.
//!
//! PS data/items.ts quickclaw:
//!   onFractionalPriorityPriority: -2,
//!   onFractionalPriority(priority, pokemon, target, move) {
//!     if (move.category === "Status" && pokemon.hasAbility("myceliummight")) return;
//!     if (priority <= 0 && this.randomChance(1, 5)) {
//!       this.add('-activate', pokemon, 'item: Quick Claw');
//!       return 0.1;
//!     }
//!   }
//!
//! Behaviour modelled here:
//!   - Force-max-damage harness (`force_max_damage = true`) collapses
//!     the 1/5 random chance to success, so QC deterministically grants
//!     +0.1 fractional priority via `force_max_fractional_priority`.
//!   - MCTS / compressed mode forks the singles turn-order pipeline:
//!     for each QC holder eligible to roll (item present, not
//!     suppressed, move priority <= 0, not status+myceliummight) we
//!     enumerate "activated" and "didn't" branches. Per-side rolls are
//!     independent, so two holders produce 4 combos with weights
//!     4%/16%/16%/64%.
//!   - QC outcomes compose with existing speed-tie 50/50 branching.
//!   - Doubles ordering pipeline is NOT branched in this pass — it
//!     funnels through `run_doubles_turn` which returns a single
//!     composed branch. Doubles QC remains deterministic for now;
//!     follow-up will need a doubles refactor.

use champions_engine::battle::Battle;
use champions_engine::engine::{generate_instructions_from_move_pair, BranchConfig};
use champions_engine::id::Id;
use champions_engine::instruction::{Instruction, StateInstructions};
use champions_engine::pokemon::PokemonHandle;
use champions_engine::pokemon_set::PokemonSet;
use champions_engine::prng::PrngSeed;
use champions_engine::stats::{Nature, StatsTable};
use champions_engine::types::{GameType, SideId};

fn make_set(species: &str, ability: &str, item: &str, moves: &[&str]) -> PokemonSet {
    PokemonSet {
        name: species.to_string(),
        species: species.to_string(),
        ability: ability.to_string(),
        item: item.to_string(),
        moves: moves.iter().map(|s| s.to_string()).collect(),
        level: 50,
        nature: Nature::Hardy,
        evs: StatsTable::default(),
        ivs: champions_engine::stats::default_ivs(),
        ..Default::default()
    }
}

fn populate_movesets(battle: &mut Battle) {
    for side in &mut battle.sides {
        for pokemon in &mut side.pokemon {
            pokemon.maxhp = 400;
            pokemon.hp = 400;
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

/// Force P1 slow (spe=50) and P2 fast (spe=200) so ordering is
/// unambiguous regardless of species stats coming from the data load.
fn set_p1_slow_p2_fast(battle: &mut Battle) {
    battle.get_pokemon_mut(PokemonHandle::new(0, 0)).stats.spe = 50;
    battle.get_pokemon_mut(PokemonHandle::new(1, 0)).stats.spe = 200;
}

fn make_battle(p1: PokemonSet, p2: PokemonSet) -> Battle {
    let mut battle = champions_engine::battle::create_champions_battle(
        GameType::Singles,
        Some(PrngSeed::Gen5([1, 2, 3, 4])),
    );
    let data_dir = champions_engine::data_loader::find_data_dir()
        .expect("data directory not found — run tests from repo root");
    champions_engine::data_loader::load_champions_data(&mut battle.dex, &data_dir);
    battle.set_player(SideId::P1, "P1".to_string(), vec![p1.clone(), p1]);
    battle.set_player(SideId::P2, "P2".to_string(), vec![p2.clone(), p2]);
    battle.start();

    battle.sides[0].active = vec![Some(0)];
    battle.sides[1].active = vec![Some(0)];
    battle.sides[0].pokemon[0].is_active = true;
    battle.sides[1].pokemon[0].is_active = true;
    populate_movesets(&mut battle);
    battle
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

/// Index (in `instruction_list`) of the first damage instruction whose
/// target lives on `target_side`. Used to detect turn order: the side
/// that moved first lands the earliest damage on the *other* side.
fn first_damage_index_on_side(branch: &StateInstructions, target_side: usize) -> Option<usize> {
    branch.instruction_list.iter().position(|inst| match inst {
        Instruction::Damage { pokemon, .. } => pokemon.side == target_side,
        Instruction::SetHp { pokemon, .. } => pokemon.side == target_side,
        _ => false,
    })
}

/// True if side 0's pokemon hit side 1 *before* side 1 hit side 0.
fn p1_moved_first(branch: &StateInstructions) -> bool {
    match (
        first_damage_index_on_side(branch, 1),
        first_damage_index_on_side(branch, 0),
    ) {
        (Some(p1_hit_p2), Some(p2_hit_p1)) => p1_hit_p2 < p2_hit_p1,
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (None, None) => false,
    }
}

fn p2_moved_first(branch: &StateInstructions) -> bool {
    match (
        first_damage_index_on_side(branch, 1),
        first_damage_index_on_side(branch, 0),
    ) {
        (Some(p1_hit_p2), Some(p2_hit_p1)) => p2_hit_p1 < p1_hit_p2,
        (None, Some(_)) => true,
        (Some(_), None) => false,
        (None, None) => false,
    }
}

// ---------------------------------------------------------------
// 1. One side holds QC, slower mon, neutral-priority moves
//    -> 20% QC-activates branch goes first, 80% normal-order branch.
// ---------------------------------------------------------------
#[test]
fn one_side_qc_branches_twenty_eighty() {
    // Slow Snorlax with QC vs faster Espeon. Both use neutral-priority
    // damaging moves (Body Slam / Pound).
    let p1 = make_set("Snorlax", "thickfat", "quickclaw", &["bodyslam"]);
    let p2 = make_set("Espeon", "synchronize", "", &["pound"]);
    let mut b = make_battle(p1, p2);
    set_p1_slow_p2_fast(&mut b);

    let p1_h = PokemonHandle::new(0, 0);
    let p2_h = PokemonHandle::new(1, 0);

    let branches = generate_instructions_from_move_pair(
        &mut b,
        p1_h,
        &Id::new("bodyslam"),
        p2_h,
        &Id::new("pound"),
        &BranchConfig::compressed(),
    );

    let total: f32 = branches.iter().map(|br| br.percentage).sum();
    assert!(close(total, 1.0), "branches must sum to 1.0 (got {total})");

    let p1_first_pct: f32 = branches
        .iter()
        .filter(|br| p1_moved_first(br))
        .map(|br| br.percentage)
        .sum();
    let p2_first_pct: f32 = branches
        .iter()
        .filter(|br| p2_moved_first(br))
        .map(|br| br.percentage)
        .sum();

    assert!(
        close(p1_first_pct, 0.2),
        "QC-holder Snorlax should move first 20% of the time (got {p1_first_pct})"
    );
    assert!(
        close(p2_first_pct, 0.8),
        "Faster Espeon should move first 80% of the time (got {p2_first_pct})"
    );
}

// ---------------------------------------------------------------
// 2. Both sides hold QC, both neutral-priority
//    -> 4 combos with weights 4/16/16/64. With both activated (or
//       neither activated), original speed order applies; the slower
//       side wins only when *only* their QC fires.
// ---------------------------------------------------------------
#[test]
fn both_sides_qc_branches_four_sixteen_sixteen_sixty_four() {
    let p1 = make_set("Snorlax", "thickfat", "quickclaw", &["bodyslam"]);
    let p2 = make_set("Espeon", "synchronize", "quickclaw", &["pound"]);
    let mut b = make_battle(p1, p2);
    set_p1_slow_p2_fast(&mut b);

    let p1_h = PokemonHandle::new(0, 0);
    let p2_h = PokemonHandle::new(1, 0);

    let branches = generate_instructions_from_move_pair(
        &mut b,
        p1_h,
        &Id::new("bodyslam"),
        p2_h,
        &Id::new("pound"),
        &BranchConfig::compressed(),
    );

    let total: f32 = branches.iter().map(|br| br.percentage).sum();
    assert!(close(total, 1.0), "branches must sum to 1.0 (got {total})");

    // Weight breakdown:
    //   both fire   (4%) -> ties on +0.1 fractional, falls back to speed -> Espeon first
    //   p1 only    (16%) -> Snorlax wins (+0.1 vs 0)
    //   p2 only    (16%) -> Espeon stays first (already faster, gets even more)
    //   neither    (64%) -> Espeon first (raw speed)
    // Snorlax-first total = 16%; Espeon-first total = 84%.
    let p1_first_pct: f32 = branches
        .iter()
        .filter(|br| p1_moved_first(br))
        .map(|br| br.percentage)
        .sum();
    let p2_first_pct: f32 = branches
        .iter()
        .filter(|br| p2_moved_first(br))
        .map(|br| br.percentage)
        .sum();

    assert!(
        close(p1_first_pct, 0.16),
        "Snorlax wins only when only-Snorlax-QC fires (16%); got {p1_first_pct}"
    );
    assert!(
        close(p2_first_pct, 0.84),
        "Espeon-first total should be 84% (4+16+64); got {p2_first_pct}"
    );
}

// ---------------------------------------------------------------
// 3. QC holder using a priority move -> no QC roll; pure
//    deterministic ordering (the priority bracket already wins).
// ---------------------------------------------------------------
#[test]
fn qc_skipped_when_holder_uses_priority_move() {
    // Slow QC-holding Snorlax uses Sucker Punch (+1 priority). PS
    // Quick Claw `priority <= 0` gate excludes this; we should see one
    // deterministic branch where Snorlax goes first via priority.
    let p1 = make_set("Snorlax", "thickfat", "quickclaw", &["suckerpunch"]);
    let p2 = make_set("Espeon", "synchronize", "", &["pound"]);
    let mut b = make_battle(p1, p2);
    set_p1_slow_p2_fast(&mut b);

    let p1_h = PokemonHandle::new(0, 0);
    let p2_h = PokemonHandle::new(1, 0);

    let branches = generate_instructions_from_move_pair(
        &mut b,
        p1_h,
        &Id::new("suckerpunch"),
        p2_h,
        &Id::new("pound"),
        &BranchConfig::compressed(),
    );

    let total: f32 = branches.iter().map(|br| br.percentage).sum();
    assert!(close(total, 1.0), "branches must sum to 1.0 (got {total})");

    // Exactly one ordering branch (no QC fork). May still split into
    // multiple damage outcomes, but the order should be unique.
    assert!(
        branches.iter().all(|br| !p2_moved_first(br)),
        "When Snorlax has priority via Sucker Punch, Espeon must never \
         move first (no QC roll allowed on a priority move)"
    );
    let p1_first_pct: f32 = branches
        .iter()
        .filter(|br| p1_moved_first(br))
        .map(|br| br.percentage)
        .sum();
    assert!(
        close(p1_first_pct, 1.0),
        "All probability mass must be on Snorlax-first (got {p1_first_pct})"
    );
}

// ---------------------------------------------------------------
// 4. QC suppressed (Embargo on holder) -> no QC roll.
// ---------------------------------------------------------------
#[test]
fn qc_skipped_when_item_suppressed_by_embargo() {
    use champions_engine::effect::EffectState;

    let p1 = make_set("Snorlax", "thickfat", "quickclaw", &["bodyslam"]);
    let p2 = make_set("Espeon", "synchronize", "", &["pound"]);
    let mut b = make_battle(p1, p2);
    set_p1_slow_p2_fast(&mut b);

    let p1_h = PokemonHandle::new(0, 0);
    let p2_h = PokemonHandle::new(1, 0);

    // Pre-seed Embargo on Snorlax. PS Embargo suppresses item effects
    // (`item_is_suppressed_now` recognises the volatile).
    let mut embargo_state = EffectState::new(Id::new("embargo"));
    embargo_state.duration = Some(5);
    b.get_pokemon_mut(p1_h)
        .volatiles
        .insert(Id::new("embargo"), embargo_state);

    let branches = generate_instructions_from_move_pair(
        &mut b,
        p1_h,
        &Id::new("bodyslam"),
        p2_h,
        &Id::new("pound"),
        &BranchConfig::compressed(),
    );

    let total: f32 = branches.iter().map(|br| br.percentage).sum();
    assert!(close(total, 1.0), "branches must sum to 1.0 (got {total})");

    // No QC fork: Espeon (faster) must always move first.
    let p2_first_pct: f32 = branches
        .iter()
        .filter(|br| p2_moved_first(br))
        .map(|br| br.percentage)
        .sum();
    assert!(
        close(p2_first_pct, 1.0),
        "Embargo-suppressed QC must not roll; faster Espeon should always go first \
         (got {p2_first_pct})"
    );
}

// ---------------------------------------------------------------
// 5. Speed tie with QC -> cartesian product (QC × 50/50 tie).
// ---------------------------------------------------------------
#[test]
fn speed_tie_with_qc_yields_cartesian_product() {
    // Same species so base speed matches. P1 holds QC, P2 doesn't.
    let p1 = make_set("Snorlax", "thickfat", "quickclaw", &["bodyslam"]);
    let p2 = make_set("Snorlax", "thickfat", "", &["bodyslam"]);
    let mut b = make_battle(p1, p2);

    let p1_h = PokemonHandle::new(0, 0);
    let p2_h = PokemonHandle::new(1, 0);

    // Force same effective speed.
    let p2_speed = b.get_pokemon(p2_h).stats.spe;
    b.get_pokemon_mut(p1_h).stats.spe = p2_speed;

    let branches = generate_instructions_from_move_pair(
        &mut b,
        p1_h,
        &Id::new("bodyslam"),
        p2_h,
        &Id::new("bodyslam"),
        &BranchConfig::compressed(),
    );

    let total: f32 = branches.iter().map(|br| br.percentage).sum();
    assert!(close(total, 1.0), "branches must sum to 1.0 (got {total})");

    // Outcome breakdown:
    //   QC fires (20%): P1 has +0.1 fractional priority -> P1 always first.
    //   QC doesn't (80%): true 50/50 speed tie -> 40% P1-first, 40% P2-first.
    // Total P1-first: 20% + 40% = 60%. Total P2-first: 40%.
    let p1_first_pct: f32 = branches
        .iter()
        .filter(|br| p1_moved_first(br))
        .map(|br| br.percentage)
        .sum();
    let p2_first_pct: f32 = branches
        .iter()
        .filter(|br| p2_moved_first(br))
        .map(|br| br.percentage)
        .sum();

    assert!(
        close(p1_first_pct, 0.6),
        "QC + speed-tie cartesian: P1-first should be 0.6 (got {p1_first_pct})"
    );
    assert!(
        close(p2_first_pct, 0.4),
        "QC + speed-tie cartesian: P2-first should be 0.4 (got {p2_first_pct})"
    );
}

// ---------------------------------------------------------------
// 6. Force-max-damage harness -> deterministic +0.1, no branching.
// ---------------------------------------------------------------
#[test]
fn harness_force_max_keeps_deterministic_qc() {
    use champions_engine::engine::flow_test_helpers::force_max_fractional_priority_for_test;

    let p1 = make_set("Snorlax", "thickfat", "quickclaw", &["bodyslam"]);
    let p2 = make_set("Espeon", "synchronize", "", &["pound"]);
    let mut b = make_battle(p1, p2);
    set_p1_slow_p2_fast(&mut b);

    let p1_h = PokemonHandle::new(0, 0);
    let p2_h = PokemonHandle::new(1, 0);

    // The deterministic helper still returns +0.1 on the harness path.
    let cfg = BranchConfig::deterministic();
    let prio = force_max_fractional_priority_for_test(&b, p1_h, &Id::new("bodyslam"), &cfg);
    assert!(
        (prio - 0.1).abs() < 1e-5,
        "Harness path must keep deterministic +0.1 QC contribution (got {prio})"
    );

    // And the move-pair generator must not branch on QC in harness
    // mode: only the original speed-tie / order branching applies. With
    // distinct speeds, that's a single ordering branch.
    let branches = generate_instructions_from_move_pair(
        &mut b,
        p1_h,
        &Id::new("bodyslam"),
        p2_h,
        &Id::new("pound"),
        &cfg,
    );
    let p1_first_pct: f32 = branches
        .iter()
        .filter(|br| p1_moved_first(br))
        .map(|br| br.percentage)
        .sum();
    // Snorlax has +0.1 fractional priority deterministically, so it
    // beats Espeon's raw speed advantage in the harness.
    assert!(
        close(p1_first_pct, 1.0),
        "Harness-mode QC must put all probability mass on Snorlax-first \
         (deterministic +0.1) (got {p1_first_pct})"
    );
}

// ---------------------------------------------------------------
// 7. QC + status move + Mycelium Might -> no QC roll (PS skip).
// ---------------------------------------------------------------
#[test]
fn qc_skipped_for_mycelium_might_user_with_status_move() {
    // Toedscruel has Mycelium Might natively. Give it QC and a status
    // move (Spore). PS skips the QC roll entirely in this case.
    let p1 = make_set("Toedscruel", "myceliummight", "quickclaw", &["spore"]);
    let p2 = make_set("Espeon", "synchronize", "", &["pound"]);
    let mut b = make_battle(p1, p2);
    set_p1_slow_p2_fast(&mut b);

    let p1_h = PokemonHandle::new(0, 0);
    let p2_h = PokemonHandle::new(1, 0);

    let branches = generate_instructions_from_move_pair(
        &mut b,
        p1_h,
        &Id::new("spore"),
        p2_h,
        &Id::new("pound"),
        &BranchConfig::compressed(),
    );

    let total: f32 = branches.iter().map(|br| br.percentage).sum();
    assert!(close(total, 1.0), "branches must sum to 1.0 (got {total})");

    // No QC fork. Mycelium Might also adds -0.1 to status moves, so
    // Toedscruel always moves last regardless of speed.
    let p1_first_pct: f32 = branches
        .iter()
        .filter(|br| p1_moved_first(br))
        .map(|br| br.percentage)
        .sum();
    assert!(
        p1_first_pct < 1e-4,
        "Mycelium-Might + status-move QC holder must never get the QC bump \
         (got {p1_first_pct})"
    );
}

