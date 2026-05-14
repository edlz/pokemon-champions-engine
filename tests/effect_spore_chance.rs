//! Effect Spore probability-branch tests.
//!
//! PS data/abilities.ts effectspore:
//!   if (contact && source.runStatusImmunity('powder')) {
//!     const r = this.random(100);
//!     if (r <  11) trySetStatus('slp');
//!     else if (r <  21) trySetStatus('par');
//!     else if (r <  30) trySetStatus('psn');
//!   }
//! Powder immunity (Grass type, Overcoat ability, Safety Goggles)
//! makes the source skip the proc entirely.
//!
//! In Rust the MCTS path branches into:
//!   * 11% sleep, 10% paralysis, 9% poison, 70% nothing.
//! force_max collapses to slp at 100%.

use champions_engine::battle::Battle;
use champions_engine::engine::{generate_hit_outcomes, BranchConfig};
use champions_engine::id::Id;
use champions_engine::instruction::{Instruction, StateInstructions};
use champions_engine::pokemon::PokemonHandle;
use champions_engine::pokemon_set::PokemonSet;
use champions_engine::prng::PrngSeed;
use champions_engine::stats::{Nature, StatsTable};
use champions_engine::types::{GameType, SideId, StatusCondition};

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

    for side in &mut battle.sides {
        for pokemon in &mut side.pokemon {
            pokemon.maxhp = 200;
            pokemon.hp = 200;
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

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

fn pct_with_status(branches: &[StateInstructions], attacker: PokemonHandle, status: StatusCondition) -> f32 {
    branches
        .iter()
        .filter(|br| {
            br.instruction_list.iter().any(|i| {
                matches!(i, Instruction::SetStatus { pokemon, new_status, .. }
                    if *pokemon == attacker && *new_status == status)
            })
        })
        .map(|br| br.percentage)
        .sum()
}

#[test]
fn effect_spore_branches_into_four_outcomes() {
    // Tackle is contact; attacker is Tauros (no powder immunity).
    let p1 = make_set("Tauros", "intimidate", "", &["tackle"]);
    let p2 = make_set("Vileplume", "effectspore", "", &["pound"]);
    let b = make_battle(p1, p2);
    let attacker = PokemonHandle::new(0, 0);
    let target = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &b,
        attacker,
        target,
        &Id::new("tackle"),
        &BranchConfig::compressed(),
    );

    // Total mass should sum to ~1.0.
    let total: f32 = branches.iter().map(|br| br.percentage).sum();
    assert!(close(total, 1.0), "branches must sum to 1.0 (got {total})");

    let slp = pct_with_status(&branches, attacker, StatusCondition::Slp);
    let par = pct_with_status(&branches, attacker, StatusCondition::Par);
    let psn = pct_with_status(&branches, attacker, StatusCondition::Psn);
    assert!(close(slp, 0.11), "expected ~11% slp, got {slp}");
    assert!(close(par, 0.10), "expected ~10% par, got {par}");
    assert!(close(psn, 0.09), "expected ~9% psn, got {psn}");
}

#[test]
fn effect_spore_skips_grass_attacker() {
    // Grass-type Bulbasaur is powder-immune.
    let p1 = make_set("Bulbasaur", "overgrow", "", &["tackle"]);
    let p2 = make_set("Vileplume", "effectspore", "", &["pound"]);
    let b = make_battle(p1, p2);
    let attacker = PokemonHandle::new(0, 0);
    let target = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &b,
        attacker,
        target,
        &Id::new("tackle"),
        &BranchConfig::compressed(),
    );

    let any_status = pct_with_status(&branches, attacker, StatusCondition::Slp)
        + pct_with_status(&branches, attacker, StatusCondition::Par)
        + pct_with_status(&branches, attacker, StatusCondition::Psn);
    assert!(
        any_status < 1e-4,
        "Grass-type attacker is powder-immune; no Effect Spore status should fire (got {any_status})"
    );
}

#[test]
fn effect_spore_skips_safety_goggles() {
    let p1 = make_set("Tauros", "intimidate", "safetygoggles", &["tackle"]);
    let p2 = make_set("Vileplume", "effectspore", "", &["pound"]);
    let b = make_battle(p1, p2);
    let attacker = PokemonHandle::new(0, 0);
    let target = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &b,
        attacker,
        target,
        &Id::new("tackle"),
        &BranchConfig::compressed(),
    );

    let any_status = pct_with_status(&branches, attacker, StatusCondition::Slp)
        + pct_with_status(&branches, attacker, StatusCondition::Par)
        + pct_with_status(&branches, attacker, StatusCondition::Psn);
    assert!(
        any_status < 1e-4,
        "Safety Goggles holder is powder-immune (got {any_status})"
    );
}

#[test]
fn effect_spore_skips_overcoat() {
    let p1 = make_set("Tauros", "overcoat", "", &["tackle"]);
    let p2 = make_set("Vileplume", "effectspore", "", &["pound"]);
    let b = make_battle(p1, p2);
    let attacker = PokemonHandle::new(0, 0);
    let target = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &b,
        attacker,
        target,
        &Id::new("tackle"),
        &BranchConfig::compressed(),
    );

    let any_status = pct_with_status(&branches, attacker, StatusCondition::Slp)
        + pct_with_status(&branches, attacker, StatusCondition::Par)
        + pct_with_status(&branches, attacker, StatusCondition::Psn);
    assert!(
        any_status < 1e-4,
        "Overcoat ability is powder-immune (got {any_status})"
    );
}
