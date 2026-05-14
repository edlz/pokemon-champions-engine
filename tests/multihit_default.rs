//! Multi-hit hit-count default tests.
//!
//! Multi-hit moves like Bullet Seed, Rock Blast, Icicle Spear, Tail
//! Slap, Scale Shot, and Pin Missile roll a count from `{2, 3, 4, 5}`
//! with mode 3. The engine collapses the roll to a single deterministic
//! 3-hit branch (the mode and integer floor of the expected count) so
//! MCTS doesn't fan out four outcomes per multi-hit move.
//!
//! Skill Link forces the max (5). Loaded Dice gives 4-5 (clamped).

use champions_engine::battle::Battle;
use champions_engine::engine::{generate_hit_outcomes, BranchConfig};
use champions_engine::id::Id;
use champions_engine::instruction::Instruction;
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

fn populate_active(battle: &mut Battle) {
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
    populate_active(&mut battle);
    battle
}

fn count_damage_instructions(branch: &champions_engine::instruction::StateInstructions) -> usize {
    branch
        .instruction_list
        .iter()
        .filter(|i| matches!(i, Instruction::Damage { .. }))
        .count()
}

#[test]
fn bullet_seed_defaults_to_three_hits() {
    let p1 = make_set("Breloom", "technician", "", &["bulletseed"]);
    let p2 = make_set("Blissey", "naturalcure", "", &["pound"]);
    let b = make_battle(p1, p2);
    let attacker = PokemonHandle::new(0, 0);
    let target = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &b,
        attacker,
        target,
        &Id::new("bulletseed"),
        &BranchConfig::compressed(),
    );
    let max_hits = branches
        .iter()
        .map(count_damage_instructions)
        .max()
        .unwrap_or(0);
    assert_eq!(
        max_hits, 3,
        "Bullet Seed (no Skill Link / Loaded Dice) should default to 3 hits, got {max_hits}"
    );
}

#[test]
fn rock_blast_defaults_to_three_hits() {
    let p1 = make_set("Rhyperior", "lightningrod", "", &["rockblast"]);
    let p2 = make_set("Blissey", "naturalcure", "", &["pound"]);
    let b = make_battle(p1, p2);
    let attacker = PokemonHandle::new(0, 0);
    let target = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &b,
        attacker,
        target,
        &Id::new("rockblast"),
        &BranchConfig::compressed(),
    );
    let max_hits = branches
        .iter()
        .map(count_damage_instructions)
        .max()
        .unwrap_or(0);
    assert_eq!(max_hits, 3, "Rock Blast should default to 3 hits, got {max_hits}");
}

#[test]
fn skill_link_forces_max_hits() {
    let p1 = make_set("Cinccino", "skilllink", "", &["bulletseed"]);
    let p2 = make_set("Blissey", "naturalcure", "", &["pound"]);
    let b = make_battle(p1, p2);
    let attacker = PokemonHandle::new(0, 0);
    let target = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &b,
        attacker,
        target,
        &Id::new("bulletseed"),
        &BranchConfig::compressed(),
    );
    let max_hits = branches
        .iter()
        .map(count_damage_instructions)
        .max()
        .unwrap_or(0);
    assert_eq!(max_hits, 5, "Skill Link should force 5 hits, got {max_hits}");
}

#[test]
fn loaded_dice_clamps_to_four_or_five() {
    let p1 = make_set("Cinccino", "technician", "loadeddice", &["bulletseed"]);
    let p2 = make_set("Blissey", "naturalcure", "", &["pound"]);
    let b = make_battle(p1, p2);
    let attacker = PokemonHandle::new(0, 0);
    let target = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &b,
        attacker,
        target,
        &Id::new("bulletseed"),
        &BranchConfig::compressed(),
    );
    let max_hits = branches
        .iter()
        .map(count_damage_instructions)
        .max()
        .unwrap_or(0);
    assert!(
        (4..=5).contains(&max_hits),
        "Loaded Dice should give 4-5 hits, got {max_hits}"
    );
}
