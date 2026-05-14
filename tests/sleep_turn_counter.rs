//! Sleep wake-up turn counter tests.
//!
//! PS data/conditions.ts slp:
//!   onStart: this.effectState.time = this.random(2, 5);  // 2|3|4 uniform
//!   onBeforeMove:
//!     pokemon.statusState.time--;
//!     if (pokemon.statusState.time <= 0) cureStatus();
//!     else block move (`return false;`)
//!
//! Engine fix: at move-attempt time the wake probability is
//! `1 / time` (the posterior wake-on-this-attempt probability given
//! `time` remaining attempts), with a `time--` instruction emitted on
//! the stay-asleep branch.
//!
//! With initial `time = 2`: attempt 1 → 50% wake / 50% stay (time→1),
//! attempt 2 (given stay) → 100% wake. With initial `time = 3`:
//! attempt 1 → 33% wake / 67% stay (time→2). force_max collapses to
//! the deterministic decrement-and-wake path.

use champions_engine::battle::Battle;
use champions_engine::effect::EffectValue;
use champions_engine::engine::{generate_instructions_from_choices, BranchConfig, ChoiceKind};
use champions_engine::id::Id;
use champions_engine::instruction::{Instruction, StateInstructions};
use champions_engine::pokemon::PokemonHandle;
use champions_engine::pokemon_set::PokemonSet;
use champions_engine::prng::PrngSeed;
use champions_engine::stats::{Nature, StatsTable};
use champions_engine::types::{GameType, SideId, StatusCondition};

fn make_set(species: &str, ability: &str, moves: &[&str]) -> PokemonSet {
    PokemonSet {
        name: species.to_string(),
        species: species.to_string(),
        ability: ability.to_string(),
        moves: moves.iter().map(|s| s.to_string()).collect(),
        level: 50,
        nature: Nature::Hardy,
        evs: StatsTable::default(),
        ivs: champions_engine::stats::default_ivs(),
        ..Default::default()
    }
}

fn make_battle() -> Battle {
    let mut battle = champions_engine::battle::create_champions_battle(
        GameType::Singles,
        Some(PrngSeed::Gen5([1, 2, 3, 4])),
    );
    let data_dir = champions_engine::data_loader::find_data_dir()
        .expect("data directory not found — run tests from repo root");
    champions_engine::data_loader::load_champions_data(&mut battle.dex, &data_dir);
    let p1 = make_set("Snorlax", "thickfat", &["tackle"]);
    let p2 = make_set("Blissey", "naturalcure", &["pound"]);
    battle.set_player(SideId::P1, "P1".to_string(), vec![p1.clone(), p1]);
    battle.set_player(SideId::P2, "P2".to_string(), vec![p2.clone(), p2]);
    battle.start();

    battle.sides[0].active = vec![Some(0)];
    battle.sides[1].active = vec![Some(0)];
    battle.sides[0].pokemon[0].is_active = true;
    battle.sides[1].pokemon[0].is_active = true;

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
    battle
}

fn put_to_sleep(battle: &mut Battle, handle: PokemonHandle, time: i64) {
    let pkmn = battle.get_pokemon_mut(handle);
    pkmn.status = StatusCondition::Slp;
    let mut state = champions_engine::effect::EffectState::new(Id::new("slp"));
    state.data_mut().insert("time".to_string(), EffectValue::Int(time));
    pkmn.status_state = state;
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

fn stayed_asleep(branch: &StateInstructions, who: PokemonHandle) -> bool {
    // Stayed asleep = a SetStatus emitting Slp→Slp (the time-counter
    // decrement) AND a `MoveThisTurnResult false` for the same mon.
    let saw_dec = branch.instruction_list.iter().any(|inst| {
        matches!(inst,
            Instruction::SetStatus {
                pokemon,
                old_status: StatusCondition::Slp,
                new_status: StatusCondition::Slp,
                ..
            } if *pokemon == who)
    });
    let move_failed = branch.instruction_list.iter().any(|inst| {
        matches!(inst, Instruction::SetMoveThisTurnResult { pokemon, new: Some(false), .. }
            if *pokemon == who)
    });
    saw_dec && move_failed
}

fn woke_up(branch: &StateInstructions, who: PokemonHandle) -> bool {
    // The MCTS wake path doesn't emit an explicit Slp→None SetStatus
    // (matching the freeze/thaw convention) and may not emit a
    // MoveThisTurnResult for the sleeper either if the action ran from
    // a non-prepare-only path. Detect wake by absence of the
    // stay-asleep decrement marker for `who`.
    !branch.instruction_list.iter().any(|inst| {
        matches!(inst,
            Instruction::SetStatus {
                pokemon,
                old_status: StatusCondition::Slp,
                new_status: StatusCondition::Slp,
                ..
            } if *pokemon == who)
    })
}

/// time = 1: 100% wake on this attempt (deterministic).
#[test]
fn sleep_time_one_wakes_deterministically() {
    let mut b = make_battle();
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);
    put_to_sleep(&mut b, p1, 1);

    let branches = generate_instructions_from_choices(
        &mut b,
        p1,
        &ChoiceKind::move_simple(Id::new("tackle")),
        p2,
        &ChoiceKind::move_simple(Id::new("pound")),
        &BranchConfig::compressed(),
    );

    let wake_pct: f32 = branches.iter().filter(|br| woke_up(br, p1)).map(|br| br.percentage).sum();
    assert!(close(wake_pct, 1.0), "time=1 must wake at 100% (got {wake_pct})");
}

/// time = 2: 50% wake / 50% stay on first attempt.
#[test]
fn sleep_time_two_splits_fifty_fifty() {
    let mut b = make_battle();
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);
    put_to_sleep(&mut b, p1, 2);

    let branches = generate_instructions_from_choices(
        &mut b,
        p1,
        &ChoiceKind::move_simple(Id::new("tackle")),
        p2,
        &ChoiceKind::move_simple(Id::new("pound")),
        &BranchConfig::compressed(),
    );

    let wake_pct: f32 = branches.iter().filter(|br| woke_up(br, p1)).map(|br| br.percentage).sum();
    let stay_pct: f32 = branches.iter().filter(|br| stayed_asleep(br, p1)).map(|br| br.percentage).sum();
    let denom = wake_pct + stay_pct;
    assert!(denom > 0.0, "expected positive total wake/stay mass (got {denom})");
    let ratio = wake_pct / denom;
    assert!(
        close(ratio, 0.5),
        "time=2 wake-vs-stay ratio should be 0.5 (got {ratio}; wake={wake_pct}, stay={stay_pct})"
    );
}

/// time = 3: 33% wake / 67% stay on first attempt (PS marginal).
#[test]
fn sleep_time_three_splits_one_third_two_thirds() {
    let mut b = make_battle();
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);
    put_to_sleep(&mut b, p1, 3);

    let branches = generate_instructions_from_choices(
        &mut b,
        p1,
        &ChoiceKind::move_simple(Id::new("tackle")),
        p2,
        &ChoiceKind::move_simple(Id::new("pound")),
        &BranchConfig::compressed(),
    );

    let wake_pct: f32 = branches.iter().filter(|br| woke_up(br, p1)).map(|br| br.percentage).sum();
    let stay_pct: f32 = branches.iter().filter(|br| stayed_asleep(br, p1)).map(|br| br.percentage).sum();
    let denom = wake_pct + stay_pct;
    assert!(denom > 0.0, "expected positive total wake/stay mass");
    let ratio = wake_pct / denom;
    assert!(
        close(ratio, 1.0 / 3.0),
        "time=3 wake-vs-stay ratio should be 1/3 (got {ratio})"
    );
}

/// Stay-asleep branch must decrement `time` by 1 (i.e. SetStatus carrying
/// the new time value).
#[test]
fn stay_asleep_branch_decrements_time_counter() {
    let mut b = make_battle();
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);
    put_to_sleep(&mut b, p1, 3);

    let branches = generate_instructions_from_choices(
        &mut b,
        p1,
        &ChoiceKind::move_simple(Id::new("tackle")),
        p2,
        &ChoiceKind::move_simple(Id::new("pound")),
        &BranchConfig::compressed(),
    );

    let stay_branch = branches
        .iter()
        .find(|br| stayed_asleep(br, p1))
        .expect("expected a stay-asleep branch");
    let dec_seen = stay_branch.instruction_list.iter().any(|inst| {
        matches!(inst,
            Instruction::SetStatus { pokemon, new_status: StatusCondition::Slp, new_status_state, .. }
            if *pokemon == p1
                && new_status_state.get("time").and_then(|v| v.as_int()) == Some(2))
    });
    assert!(
        dec_seen,
        "stay-asleep branch should emit SetStatus with time decremented from 3 to 2"
    );
}
