//! Cursed Body 30% disable-on-damaging-hit tests.
//!
//! PS data/abilities.ts cursedbody:
//!   onDamagingHit(damage, target, source, move) {
//!     if (source.volatiles['disable']) return;
//!     if (!move.isMax && !move.flags['futuremove'] && move.id !== 'struggle') {
//!       if (this.randomChance(3, 10)) {
//!         source.addVolatile('disable', this.effectState.target);
//!       }
//!     }
//!   }
//!
//! Engine fix: in MCTS mode, branch into 30% Disable / 70% nothing.
//! The Disable volatile is stored on the *source* (attacker) and
//! disables the move that just hit (4-turn duration).

use champions_engine::battle::Battle;
use champions_engine::engine::{generate_hit_outcomes, BranchConfig};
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
            pokemon.maxhp = 300;
            pokemon.hp = 300;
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

fn applies_disable(branch: &StateInstructions, who: PokemonHandle) -> bool {
    branch.instruction_list.iter().any(|inst| {
        matches!(inst, Instruction::AddVolatile { pokemon, id, .. }
            if *pokemon == who && id.as_str() == "disable")
    })
}

#[test]
fn cursed_body_branches_thirty_seventy_on_damaging_contact() {
    let p1 = make_set("Salamence", "intimidate", "", &["earthquake"]);
    let p2 = make_set("Jellicent", "cursedbody", "", &["pound"]);
    let b = make_battle(p1, p2);
    let attacker = PokemonHandle::new(0, 0);
    let target = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &b,
        attacker,
        target,
        &Id::new("earthquake"),
        &BranchConfig::compressed(),
    );

    let total: f32 = branches.iter().map(|br| br.percentage).sum();
    assert!(close(total, 1.0), "branches must sum to 1.0 (got {total})");

    let disable_pct: f32 = branches
        .iter()
        .filter(|br| applies_disable(br, attacker))
        .map(|br| br.percentage)
        .sum();
    assert!(
        close(disable_pct, 0.3),
        "Cursed Body should disable on 30% of branches (got {disable_pct})"
    );
}

#[test]
fn cursed_body_disables_with_correct_move_id_and_duration() {
    let p1 = make_set("Salamence", "intimidate", "", &["earthquake"]);
    let p2 = make_set("Jellicent", "cursedbody", "", &["pound"]);
    let b = make_battle(p1, p2);
    let attacker = PokemonHandle::new(0, 0);
    let target = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &b,
        attacker,
        target,
        &Id::new("earthquake"),
        &BranchConfig::compressed(),
    );

    let fire = branches
        .iter()
        .find(|br| applies_disable(br, attacker))
        .expect("expected a disable branch");
    let correct = fire.instruction_list.iter().any(|inst| {
        matches!(inst, Instruction::AddVolatile { pokemon, id, state }
            if *pokemon == attacker
                && id.as_str() == "disable"
                && state.duration == Some(4)
                && state.get("move").and_then(|v| v.as_str()) == Some("earthquake"))
    });
    assert!(
        correct,
        "Cursed Body Disable must target the just-used move with 4-turn duration"
    );
}

#[test]
fn cursed_body_skipped_if_attacker_already_disabled() {
    let mut p1 = make_set("Tauros", "intimidate", "", &["tackle"]);
    p1.moves.push("rest".to_string());
    let p2 = make_set("Jellicent", "cursedbody", "", &["pound"]);
    let mut b = make_battle(p1, p2);
    let attacker = PokemonHandle::new(0, 0);
    let target = PokemonHandle::new(1, 0);

    // Pre-seed Disable on the attacker.
    let mut state = champions_engine::effect::EffectState::new(Id::new("disable"));
    state.duration = Some(4);
    state.data_mut().insert(
        "move".to_string(),
        champions_engine::effect::EffectValue::Str("rest".to_string()),
    );
    b.get_pokemon_mut(attacker)
        .volatiles
        .insert(Id::new("disable"), state);

    let branches = generate_hit_outcomes(
        &b,
        attacker,
        target,
        &Id::new("earthquake"),
        &BranchConfig::compressed(),
    );

    // No branch should *add* a new disable volatile (it's already there).
    let disable_pct: f32 = branches
        .iter()
        .filter(|br| applies_disable(br, attacker))
        .map(|br| br.percentage)
        .sum();
    assert!(
        disable_pct < 1e-4,
        "Cursed Body must not re-disable an already-disabled attacker (got {disable_pct})"
    );
}

#[test]
fn cursed_body_skipped_for_struggle() {
    let p1 = make_set("Tauros", "intimidate", "", &["struggle"]);
    let p2 = make_set("Jellicent", "cursedbody", "", &["pound"]);
    let b = make_battle(p1, p2);
    let attacker = PokemonHandle::new(0, 0);
    let target = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &b,
        attacker,
        target,
        &Id::new("struggle"),
        &BranchConfig::compressed(),
    );
    let disable_pct: f32 = branches
        .iter()
        .filter(|br| applies_disable(br, attacker))
        .map(|br| br.percentage)
        .sum();
    assert!(
        disable_pct < 1e-4,
        "Cursed Body must skip Struggle (got {disable_pct})"
    );
}
