//! Consecutive-Protect probability gate tests.
//!
//! The `stall` volatile drives the per-move success rate:
//!   - Turn 1: no `stall` volatile → always succeeds, then sets counter=3.
//!   - Turn 2: counter=3 → 1/3 success, 2/3 fail. On fail the volatile is
//!     deleted; on success counter multiplies to 9.
//!   - Turn 3 after success: counter=9 → 1/9 / 8/9.
//!   - Any fail deletes the volatile, so the next Protect auto-succeeds.
//!   - Switching out clears volatiles, so the next Protect after a switch
//!     auto-succeeds.
//!   - Wide Guard / Quick Guard aren't themselves gated, but their
//!     side-hit handler bumps the source's `stall` counter for the next
//!     Protect / Detect.
//!   - Ally Switch follows the same pattern on its own `allyswitch`
//!     volatile.

use champions_engine::battle::Battle;
use champions_engine::effect::EffectValue;
use champions_engine::engine::{
    generate_hit_outcomes, generate_instructions_from_choices, BranchConfig, ChoiceKind,
};
use champions_engine::id::Id;
use champions_engine::instruction::Instruction;
use champions_engine::pokemon::PokemonHandle;
use champions_engine::pokemon_set::PokemonSet;
use champions_engine::prng::PrngSeed;
use champions_engine::stats::{Nature, StatsTable};
use champions_engine::types::{GameType, SideId};

fn make_set(moves: &[&str]) -> PokemonSet {
    PokemonSet {
        name: "Pikachu".to_string(),
        species: "Pikachu".to_string(),
        ability: "static".to_string(),
        moves: moves.iter().map(|s| s.to_string()).collect(),
        level: 50,
        nature: Nature::Hardy,
        evs: StatsTable::default(),
        ivs: champions_engine::stats::default_ivs(),
        ..Default::default()
    }
}

fn populate_active(battle: &mut Battle, doubles: bool) {
    if doubles {
        battle.sides[0].active = vec![Some(0), Some(1)];
        battle.sides[1].active = vec![Some(0), Some(1)];
        battle.sides[0].pokemon[0].is_active = true;
        battle.sides[0].pokemon[1].is_active = true;
        battle.sides[1].pokemon[0].is_active = true;
        battle.sides[1].pokemon[1].is_active = true;
    } else {
        battle.sides[0].active = vec![Some(0)];
        battle.sides[1].active = vec![Some(0)];
        battle.sides[0].pokemon[0].is_active = true;
        battle.sides[1].pokemon[0].is_active = true;
    }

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

fn make_battle(moves: &[&str]) -> Battle {
    let mut battle = champions_engine::battle::create_champions_battle(
        GameType::Singles,
        Some(PrngSeed::Gen5([1, 2, 3, 4])),
    );
    let data_dir = champions_engine::data_loader::find_data_dir()
        .expect("data directory not found — run tests from repo root");
    champions_engine::data_loader::load_champions_data(&mut battle.dex, &data_dir);
    battle.set_player(SideId::P1, "P1".to_string(), vec![make_set(moves), make_set(moves)]);
    battle.set_player(SideId::P2, "P2".to_string(), vec![make_set(moves), make_set(moves)]);
    battle.start();
    populate_active(&mut battle, false);
    battle
}

fn make_doubles_battle(p1_moves: &[&str], p2_moves: &[&str]) -> Battle {
    let mut battle = champions_engine::battle::create_champions_battle(
        GameType::Doubles,
        Some(PrngSeed::Gen5([1, 2, 3, 4])),
    );
    let data_dir = champions_engine::data_loader::find_data_dir()
        .expect("data directory not found — run tests from repo root");
    champions_engine::data_loader::load_champions_data(&mut battle.dex, &data_dir);
    battle.set_player(
        SideId::P1,
        "P1".to_string(),
        vec![make_set(p1_moves), make_set(p1_moves)],
    );
    battle.set_player(
        SideId::P2,
        "P2".to_string(),
        vec![make_set(p2_moves), make_set(p2_moves)],
    );
    battle.start();
    populate_active(&mut battle, true);
    battle
}

fn applies_protect_volatile(branch: &champions_engine::instruction::StateInstructions, who: PokemonHandle) -> bool {
    branch.instruction_list.iter().any(|inst| {
        matches!(
            inst,
            Instruction::AddVolatile { pokemon, id, .. }
                if *pokemon == who && id.as_str() == "protect"
        )
    })
}

fn removes_stall_volatile(
    branch: &champions_engine::instruction::StateInstructions,
    who: PokemonHandle,
) -> bool {
    branch.instruction_list.iter().any(|inst| {
        matches!(
            inst,
            Instruction::RemoveVolatile { pokemon, id, .. }
                if *pokemon == who && id.as_str() == "stall"
        )
    })
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

/// 1. First Protect always succeeds (no `stall` volatile exists yet ->
///    counter divisor of 1 -> probability 1/1).
#[test]
fn first_protect_always_succeeds() {
    let b = make_battle(&["protect"]);
    let p1 = PokemonHandle::new(0, 0);

    let branches = generate_hit_outcomes(&b, p1, p1, &Id::new("protect"), &BranchConfig::compressed());
    let success: Vec<_> = branches
        .iter()
        .filter(|br| applies_protect_volatile(br, p1))
        .collect();

    assert_eq!(success.len(), 1, "expected exactly one success branch");
    assert!(
        close(success[0].percentage, 1.0),
        "first Protect should be 100% success (got {})",
        success[0].percentage
    );

    // No fail branch exists for first Protect.
    let fail: Vec<_> = branches
        .iter()
        .filter(|br| {
            !applies_protect_volatile(br, p1) && removes_stall_volatile(br, p1)
        })
        .collect();
    assert!(fail.is_empty(), "first Protect must not produce a stall-fail branch");
}

/// 2. Second consecutive Protect: stall counter=3 -> 1/3 + 2/3 split.
#[test]
fn second_protect_splits_one_third_two_thirds() {
    let mut b = make_battle(&["protect"]);
    let p1 = PokemonHandle::new(0, 0);

    // Pre-seed the stall volatile as if a prior Protect succeeded.
    let mut state = champions_engine::effect::EffectState::new(Id::new("stall"));
    state.set("counter", EffectValue::Int(3));
    state.duration = Some(2);
    b.get_pokemon_mut(p1).volatiles.insert(Id::new("stall"), state);

    let branches = generate_hit_outcomes(&b, p1, p1, &Id::new("protect"), &BranchConfig::compressed());

    let success_pct: f32 = branches
        .iter()
        .filter(|br| applies_protect_volatile(br, p1))
        .map(|br| br.percentage)
        .sum();
    let fail_pct: f32 = branches
        .iter()
        .filter(|br| !applies_protect_volatile(br, p1) && removes_stall_volatile(br, p1))
        .map(|br| br.percentage)
        .sum();

    assert!(
        close(success_pct, 1.0 / 3.0),
        "expected 1/3 success on second Protect, got {success_pct}"
    );
    assert!(
        close(fail_pct, 2.0 / 3.0),
        "expected 2/3 fail on second Protect, got {fail_pct}"
    );
}

/// 3. Third consecutive Protect: counter=9 -> 1/9 + 8/9 split.
#[test]
fn third_protect_splits_one_ninth_eight_ninths() {
    let mut b = make_battle(&["protect"]);
    let p1 = PokemonHandle::new(0, 0);

    let mut state = champions_engine::effect::EffectState::new(Id::new("stall"));
    state.set("counter", EffectValue::Int(9));
    state.duration = Some(2);
    b.get_pokemon_mut(p1).volatiles.insert(Id::new("stall"), state);

    let branches = generate_hit_outcomes(&b, p1, p1, &Id::new("protect"), &BranchConfig::compressed());

    let success_pct: f32 = branches
        .iter()
        .filter(|br| applies_protect_volatile(br, p1))
        .map(|br| br.percentage)
        .sum();
    let fail_pct: f32 = branches
        .iter()
        .filter(|br| !applies_protect_volatile(br, p1) && removes_stall_volatile(br, p1))
        .map(|br| br.percentage)
        .sum();

    assert!(
        close(success_pct, 1.0 / 9.0),
        "expected 1/9 success on third Protect, got {success_pct}"
    );
    assert!(
        close(fail_pct, 8.0 / 9.0),
        "expected 8/9 fail on third Protect, got {fail_pct}"
    );
}

/// 4. Failed Protect deletes the stall volatile -> next Protect is
///    back to auto-success. We simulate by applying the fail branch
///    and then re-running.
#[test]
fn failed_protect_resets_counter_for_next_protect() {
    let mut b = make_battle(&["protect"]);
    let p1 = PokemonHandle::new(0, 0);

    let mut state = champions_engine::effect::EffectState::new(Id::new("stall"));
    state.set("counter", EffectValue::Int(3));
    state.duration = Some(2);
    b.get_pokemon_mut(p1).volatiles.insert(Id::new("stall"), state);

    let branches = generate_hit_outcomes(&b, p1, p1, &Id::new("protect"), &BranchConfig::compressed());
    let fail = branches
        .iter()
        .find(|br| !applies_protect_volatile(br, p1) && removes_stall_volatile(br, p1))
        .expect("expected fail branch");

    b.apply_instructions(&fail.instruction_list);
    assert!(
        !b.get_pokemon(p1).has_volatile(&Id::new("stall")),
        "fail branch must delete the stall volatile (PS conditions.ts onStallMove)"
    );

    // Next Protect: no volatile -> 100% success again.
    let branches2 = generate_hit_outcomes(&b, p1, p1, &Id::new("protect"), &BranchConfig::compressed());
    let success_pct: f32 = branches2
        .iter()
        .filter(|br| applies_protect_volatile(br, p1))
        .map(|br| br.percentage)
        .sum();
    assert!(
        close(success_pct, 1.0),
        "after fail-deletes-stall, next Protect should be auto-success (got {success_pct})"
    );
}

/// 5. Switch-out clears volatiles (PS `Pokemon.clearVolatile()`), so a
///    Pokemon that was at counter=9 returns to auto-success after a
///    switch cycle. We model this directly via `clear_volatiles()`,
///    which is the same wipe `SwitchOut` instructions trigger.
#[test]
fn switch_out_resets_stall_counter() {
    let mut b = make_battle(&["protect"]);
    let p1 = PokemonHandle::new(0, 0);

    let mut state = champions_engine::effect::EffectState::new(Id::new("stall"));
    state.set("counter", EffectValue::Int(9));
    state.duration = Some(2);
    b.get_pokemon_mut(p1).volatiles.insert(Id::new("stall"), state);

    // Simulate switch-out + switch-in.
    b.get_pokemon_mut(p1).clear_volatiles();
    assert!(!b.get_pokemon(p1).has_volatile(&Id::new("stall")));

    let branches = generate_hit_outcomes(&b, p1, p1, &Id::new("protect"), &BranchConfig::compressed());
    let success_pct: f32 = branches
        .iter()
        .filter(|br| applies_protect_volatile(br, p1))
        .map(|br| br.percentage)
        .sum();
    assert!(
        close(success_pct, 1.0),
        "post-switch Protect should be auto-success (got {success_pct})"
    );
}

/// 6a. Wide Guard / Quick Guard are NOT themselves stall-gated (per PS
///     they lack `stallingMove: true`), but they MUST bump the user's
///     stall counter so the user's *next* Protect / Detect is harder.
#[test]
fn wide_guard_bumps_stall_counter_but_is_not_gated() {
    let b = make_doubles_battle(&["wideguard"], &["pound"]);
    let p1 = PokemonHandle::new(0, 0);

    let branches = generate_hit_outcomes(
        &b,
        p1,
        p1,
        &Id::new("wideguard"),
        &BranchConfig::compressed(),
    );

    // Wide Guard itself isn't gated -> there should be no stall-fail
    // branch that omits the side condition.
    let total: f32 = branches.iter().map(|br| br.percentage).sum();
    assert!(
        close(total, 1.0),
        "Wide Guard should produce branches summing to 1.0 (got {total})"
    );

    // The success branch (which sets the side condition) should also
    // refresh the stall volatile to counter=3.
    let bumps_stall = branches.iter().any(|br| {
        br.instruction_list.iter().any(|inst| matches!(
            inst,
            Instruction::AddVolatile { pokemon, id, state }
                if *pokemon == p1
                    && id.as_str() == "stall"
                    && state.get_int("counter") == Some(3)
        ))
    });
    assert!(
        bumps_stall,
        "Wide Guard success path must add the stall volatile (counter=3) per PS onHitSide"
    );
}

/// 6b. Quick Guard mirrors Wide Guard: not gated itself, but bumps the
///     user's stall counter.
#[test]
fn quick_guard_bumps_stall_counter() {
    let b = make_doubles_battle(&["quickguard"], &["pound"]);
    let p1 = PokemonHandle::new(0, 0);

    let branches = generate_hit_outcomes(
        &b,
        p1,
        p1,
        &Id::new("quickguard"),
        &BranchConfig::compressed(),
    );

    let bumps_stall = branches.iter().any(|br| {
        br.instruction_list.iter().any(|inst| matches!(
            inst,
            Instruction::AddVolatile { pokemon, id, state }
                if *pokemon == p1
                    && id.as_str() == "stall"
                    && state.get_int("counter") == Some(3)
        ))
    });
    assert!(
        bumps_stall,
        "Quick Guard success path must add the stall volatile per PS onHitSide"
    );
}

/// 6c. Ally Switch is gated on its own `allyswitch` volatile counter
///     (PS data/moves.ts allyswitch.condition.onRestart). Pre-seeding
///     counter=3 should produce 1/3 success + 2/3 fail.
#[test]
fn ally_switch_repeated_is_gated_on_its_own_counter() {
    let mut b = make_doubles_battle(&["allyswitch"], &["pound"]);
    let p1 = PokemonHandle::new(0, 0);

    let mut state = champions_engine::effect::EffectState::new(Id::new("allyswitch"));
    state.set("counter", EffectValue::Int(3));
    state.duration = Some(2);
    b.get_pokemon_mut(p1).volatiles.insert(Id::new("allyswitch"), state);

    let branches = generate_hit_outcomes(
        &b,
        p1,
        p1,
        &Id::new("allyswitch"),
        &BranchConfig::compressed(),
    );

    let total: f32 = branches.iter().map(|br| br.percentage).sum();
    assert!(close(total, 1.0), "branches must sum to 1.0 (got {total})");

    // Find the fail branch: removes the allyswitch volatile and does
    // not perform a position swap (no SetActiveSlot for the source).
    let fail_pct: f32 = branches
        .iter()
        .filter(|br| {
            br.instruction_list.iter().any(|inst| matches!(
                inst,
                Instruction::RemoveVolatile { pokemon, id, .. }
                    if *pokemon == p1 && id.as_str() == "allyswitch"
            )) && !br.instruction_list.iter().any(|inst| matches!(
                inst,
                Instruction::SetActiveSlot { side, .. } if *side == p1.side
            ))
        })
        .map(|br| br.percentage)
        .sum();

    assert!(
        close(fail_pct, 2.0 / 3.0),
        "expected 2/3 Ally Switch fail when counter=3 (got {fail_pct})"
    );
}

/// 7. End-to-end through the singles full-turn `generate_instructions_from_choices`
///    path (the one MCTS actually walks): a Pokemon at counter=3 picking
///    Protect against an opponent attack should produce branches whose
///    success/fail mass reflects the 1/3 stall gate.
///
///    Protect's `onPrepareHit` needs `queue.willAct()` to pass — pairing
///    Protect against the opponent's Pound satisfies that check.
#[test]
fn singles_consecutive_protect_split_via_choices_path() {
    let mut b = make_battle(&["protect", "pound"]);
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let mut state = champions_engine::effect::EffectState::new(Id::new("stall"));
    state.set("counter", EffectValue::Int(3));
    state.duration = Some(2);
    b.get_pokemon_mut(p1).volatiles.insert(Id::new("stall"), state);

    let branches = generate_instructions_from_choices(
        &mut b,
        p1,
        &ChoiceKind::move_simple(Id::new("protect")),
        p2,
        &ChoiceKind::move_simple(Id::new("pound")),
        &BranchConfig::compressed(),
    );

    let total: f32 = branches.iter().map(|br| br.percentage).sum();
    assert!(close(total, 1.0), "branches must sum to 1.0 (got {total})");

    let success_pct: f32 = branches
        .iter()
        .filter(|br| applies_protect_volatile(br, p1))
        .map(|br| br.percentage)
        .sum();
    let fail_pct: f32 = branches
        .iter()
        .filter(|br| !applies_protect_volatile(br, p1) && removes_stall_volatile(br, p1))
        .map(|br| br.percentage)
        .sum();

    let denom = success_pct + fail_pct;
    assert!(denom > 0.0, "expected positive success+fail mass (got {denom})");
    let ratio = success_pct / denom;
    assert!(
        close(ratio, 1.0 / 3.0),
        "singles-choices second Protect success/(success+fail) ratio should be 1/3 (got {ratio}; success={success_pct}, fail={fail_pct})"
    );
}
