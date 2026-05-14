//! Spread-move per-target faint branching tests.
//!
//! Verifies that when a doubles spread move (Rock Slide, Earthquake,
//! Heat Wave, etc.) hits 2+ targets:
//!   1. Damage is applied per target with the 0.75× spread modifier.
//!   2. Per-target SetFainted instructions are emitted inside the
//!      per-target loop.
//!   3. The cross-product of per-target outcome branches is reachable —
//!      in particular, the joint state where MULTIPLE targets faint in
//!      the same branch must appear as an MCTS-visible state.
//!   4. Type-immune targets (Levitate vs Earthquake) take 0 damage and
//!      do not faint, while their alive partner still does.

use champions_engine::battle::Battle;
use champions_engine::engine::{generate_multi_target_hit_outcomes, BranchConfig};
use champions_engine::id::Id;
use champions_engine::instruction::{Instruction, StateInstructions};
use champions_engine::pokemon::PokemonHandle;
use champions_engine::pokemon_set::PokemonSet;
use champions_engine::prng::PrngSeed;
use champions_engine::stats::{default_ivs, Nature, StatsTable};
use champions_engine::types::{GameType, SideId};

fn build_set(species: &str, ability: &str, moves: &[&str]) -> PokemonSet {
    PokemonSet {
        name: species.to_string(),
        species: species.to_string(),
        ability: ability.to_string(),
        moves: moves.iter().map(|m| (*m).to_string()).collect(),
        level: 50,
        nature: Nature::Hardy,
        evs: StatsTable::default(),
        ivs: default_ivs(),
        ..Default::default()
    }
}

fn make_doubles_battle(p1: Vec<PokemonSet>, p2: Vec<PokemonSet>) -> Battle {
    let mut battle = champions_engine::battle::create_champions_battle(
        GameType::Doubles,
        Some(PrngSeed::Gen5([1, 2, 3, 4])),
    );
    let data_dir = champions_engine::data_loader::find_data_dir()
        .expect("data directory not found — run tests from repo root");
    champions_engine::data_loader::load_champions_data(&mut battle.dex, &data_dir);
    battle.set_player(SideId::P1, "P1".to_string(), p1);
    battle.set_player(SideId::P2, "P2".to_string(), p2);
    battle.start();
    for side in &mut battle.sides {
        side.set_active_slot(0, Some(0));
        side.set_active_slot(1, Some(1));
        for pokemon in &mut side.pokemon {
            let base = &pokemon.species.base_stats;
            let level = pokemon.level as u32;
            let hp_stat = ((2 * base.hp as u32 + 31) * level / 100) + level + 10;
            pokemon.maxhp = hp_stat;
            pokemon.hp = hp_stat;
            pokemon.stats.hp = hp_stat as u16;
            pokemon.stats.atk = (((2 * base.atk as u32 + 31) * level / 100) + 5) as u16;
            pokemon.stats.def = (((2 * base.def as u32 + 31) * level / 100) + 5) as u16;
            pokemon.stats.spa = (((2 * base.spa as u32 + 31) * level / 100) + 5) as u16;
            pokemon.stats.spd = (((2 * base.spd as u32 + 31) * level / 100) + 5) as u16;
            pokemon.stats.spe = (((2 * base.spe as u32 + 31) * level / 100) + 5) as u16;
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

fn faint_count_for(branch: &StateInstructions, target: PokemonHandle) -> usize {
    branch
        .instruction_list
        .iter()
        .filter(|inst| {
            matches!(
                inst,
                Instruction::SetFainted {
                    pokemon,
                    new_fainted: true,
                    ..
                } if *pokemon == target
            )
        })
        .count()
}

fn damage_to(branch: &StateInstructions, target: PokemonHandle) -> u32 {
    branch
        .instruction_list
        .iter()
        .map(|inst| match inst {
            Instruction::Damage { pokemon, amount } if *pokemon == target => *amount,
            _ => 0,
        })
        .sum()
}

#[test]
fn rock_slide_can_faint_both_doubles_targets_in_one_branch() {
    let p1 = vec![
        build_set("Tyranitar", "sandstream", &["rockslide"]),
        build_set("Blissey", "naturalcure", &["pound"]),
    ];
    let p2 = vec![
        build_set("Charizard", "blaze", &["pound"]),
        build_set("Gengar", "cursedbody", &["pound"]),
    ];
    let mut battle = make_doubles_battle(p1, p2);
    // Crank both targets down to 1 HP so any non-zero damage KOs.
    battle.sides[1].pokemon[0].hp = 1;
    battle.sides[1].pokemon[1].hp = 1;

    let source = PokemonHandle::new(0, 0);
    let t1 = PokemonHandle::new(1, 0);
    let t2 = PokemonHandle::new(1, 1);
    let targets = vec![t1, t2];

    let branches = generate_multi_target_hit_outcomes(
        &mut battle,
        source,
        &targets,
        &Id::new("rockslide"),
        &BranchConfig::compressed(),
    );

    // At least one branch must KO both targets simultaneously.
    let both_ko = branches.iter().any(|b| {
        faint_count_for(b, t1) == 1 && faint_count_for(b, t2) == 1 && b.percentage > 0.0
    });
    assert!(
        both_ko,
        "Rock Slide vs two 1-HP doubles targets must produce a 'both faint' branch \
         in the MCTS-visible state tree (got {} branches; faint counts: {:?})",
        branches.len(),
        branches
            .iter()
            .map(|b| (faint_count_for(b, t1), faint_count_for(b, t2), b.percentage))
            .collect::<Vec<_>>()
    );
}

#[test]
fn earthquake_emits_per_target_damage_in_doubles() {
    // Earthquake hits both opposing actives + the user's ally in
    // doubles. Each non-immune target should take damage.
    let p1 = vec![
        build_set("Garchomp", "roughskin", &["earthquake"]),
        build_set("Blissey", "naturalcure", &["pound"]),
    ];
    let p2 = vec![
        build_set("Tyranitar", "sandstream", &["pound"]),
        build_set("Snorlax", "thickfat", &["pound"]),
    ];
    let mut battle = make_doubles_battle(p1, p2);

    let source = PokemonHandle::new(0, 0);
    let ally = PokemonHandle::new(0, 1);
    let foe1 = PokemonHandle::new(1, 0);
    let foe2 = PokemonHandle::new(1, 1);
    let targets = vec![ally, foe1, foe2];

    let branches = generate_multi_target_hit_outcomes(
        &mut battle,
        source,
        &targets,
        &Id::new("earthquake"),
        &BranchConfig::deterministic(),
    );

    // The forced-max branch should damage every non-immune ground target.
    let primary = branches
        .iter()
        .find(|b| b.percentage > 0.0)
        .expect("at least one Earthquake branch");
    assert!(
        damage_to(primary, foe1) > 0,
        "Earthquake should damage foe slot 0"
    );
    assert!(
        damage_to(primary, foe2) > 0,
        "Earthquake should damage foe slot 1"
    );
    assert!(
        damage_to(primary, ally) > 0,
        "Earthquake should damage the user's ally in doubles"
    );
}

#[test]
fn heat_wave_skips_levitate_immune_target() {
    // Heat Wave hits both foes. Make slot-0 a Levitate user (no
    // immunity to Heat Wave because Heat Wave is Fire — Levitate is
    // for Ground). Use Discharge instead: hits both foes + ally; an
    // ally with Volt Absorb absorbs (no damage). To check immunity
    // skipping cleanly use Earthquake vs a Flying-type foe.
    let p1 = vec![
        build_set("Excadrill", "moldbreaker", &["earthquake"]),
        build_set("Blissey", "naturalcure", &["pound"]),
    ];
    let p2 = vec![
        // Charizard is Flying — immune to Earthquake.
        build_set("Charizard", "blaze", &["pound"]),
        build_set("Snorlax", "thickfat", &["pound"]),
    ];
    let mut battle = make_doubles_battle(p1, p2);
    // Excadrill has Mold Breaker but Charizard is Flying-TYPE, not via
    // Levitate — Mold Breaker does not bypass type immunity. Drop the
    // attacker's ability so we cleanly test type immunity.
    battle.sides[0].pokemon[0].ability = champions_engine::id::Id::new("sandforce");

    let source = PokemonHandle::new(0, 0);
    let ally = PokemonHandle::new(0, 1);
    let charizard = PokemonHandle::new(1, 0);
    let snorlax = PokemonHandle::new(1, 1);
    let targets = vec![ally, charizard, snorlax];

    let branches = generate_multi_target_hit_outcomes(
        &mut battle,
        source,
        &targets,
        &Id::new("earthquake"),
        &BranchConfig::deterministic(),
    );

    let primary = branches
        .iter()
        .find(|b| b.percentage > 0.0)
        .expect("at least one Earthquake branch");

    assert_eq!(
        damage_to(primary, charizard),
        0,
        "Charizard (Flying) must take 0 damage from Earthquake"
    );
    assert!(
        damage_to(primary, snorlax) > 0,
        "Snorlax must still take Earthquake damage"
    );
    assert_eq!(
        faint_count_for(primary, charizard),
        0,
        "Immune target must not faint from a 0-damage hit"
    );
}

#[test]
fn spread_modifier_applied_in_doubles() {
    // Compare Rock Slide damage when it hits 2 targets (spread modifier
    // active) vs only 1 target (spread modifier suppressed via the
    // `spread_hit_short_circuit` path: targets.len() == 1 takes the
    // plain single-target path). The 2-target case should be ~75% of
    // the 1-target case (within 4096-step rounding).
    let p1 = vec![
        build_set("Tyranitar", "sandstream", &["rockslide"]),
        build_set("Blissey", "naturalcure", &["pound"]),
    ];
    let p2 = vec![
        build_set("Snorlax", "thickfat", &["pound"]),
        build_set("Snorlax", "thickfat", &["pound"]),
    ];
    let mut battle = make_doubles_battle(p1, p2);

    let source = PokemonHandle::new(0, 0);
    let foe1 = PokemonHandle::new(1, 0);
    let foe2 = PokemonHandle::new(1, 1);

    // 1-target case: spread modifier short-circuits (no 0.75×).
    let single_branches = generate_multi_target_hit_outcomes(
        &mut battle,
        source,
        &[foe1],
        &Id::new("rockslide"),
        &BranchConfig::deterministic(),
    );
    let single_primary = single_branches
        .iter()
        .find(|b| b.percentage > 0.0)
        .expect("single-target branch");
    let single_dmg = damage_to(single_primary, foe1);

    // 2-target case: spread modifier active.
    let spread_branches = generate_multi_target_hit_outcomes(
        &mut battle,
        source,
        &[foe1, foe2],
        &Id::new("rockslide"),
        &BranchConfig::deterministic(),
    );
    let spread_primary = spread_branches
        .iter()
        .find(|b| b.percentage > 0.0)
        .expect("spread branch");
    let spread_dmg = damage_to(spread_primary, foe1);

    assert!(single_dmg > 0 && spread_dmg > 0, "both cases should deal damage");
    let ratio = spread_dmg as f64 / single_dmg as f64;
    // PS spread modifier is 3072/4096 = 0.75. Allow ±0.03 for
    // 4096-step rounding within the damage chain.
    assert!(
        (0.72..=0.78).contains(&ratio),
        "Spread Rock Slide / single-target Rock Slide ratio expected ≈0.75 \
         (got {ratio:.3}; spread={spread_dmg}, single={single_dmg})"
    );
}
