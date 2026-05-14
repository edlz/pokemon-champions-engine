//! Empirical verification that the doubles sampler actually fans out
//! across stochastic outcomes — the bug commit 6 was meant to fix.
//!
//! Setup: both sides use Body Slam, which has a 30% paralysis chance
//! per hit. Drawing N samples should produce multiple distinct
//! outcomes (some with paralysis, some without) and the empirical
//! frequency should track the engine's underlying probability
//! distribution.

use champions_engine::battle::Battle;
use champions_engine::engine::{
    generate_doubles_outcome_sampled, generate_instructions_from_doubles_choices, BranchConfig,
    DoublesSampler, SlotAction,
};
use champions_engine::id::Id;
use champions_engine::instruction::Instruction;
use champions_engine::pokemon::MoveSlot;
use champions_engine::pokemon_set::PokemonSet;
use champions_engine::prng::PrngSeed;
use champions_engine::stats::{default_ivs, Nature, StatsTable};
use champions_engine::types::{GameType, SideId, StatusCondition};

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

fn make_doubles_battle() -> Battle {
    let mut battle = champions_engine::battle::create_champions_battle(
        GameType::Doubles,
        Some(PrngSeed::Gen5([1, 2, 3, 4])),
    );
    let data_dir = champions_engine::data_loader::find_data_dir()
        .expect("data directory not found — run tests from repo root");
    champions_engine::data_loader::load_champions_data(&mut battle.dex, &data_dir);

    // P1 slot 1 is a Body Slam user; P2 slot 1 is a Grass/Poison
    // target that is paralysis-eligible (Normal types are immune to
    // Body Slam paralysis even when not Electric, so we deliberately
    // pick the attacker as Snorlax and the target as Venusaur). Bulky
    // both sides so a single hit doesn't KO. Filler slots use Pound
    // for deterministic resolution so the only stochastic source is
    // Body Slam's secondary.
    let p1 = vec![
        build_set("Snorlax", "thickfat", &["bodyslam"]),
        build_set("Blissey", "naturalcure", &["pound"]),
    ];
    let p2 = vec![
        build_set("Venusaur", "overgrow", &["pound"]),
        build_set("Blissey", "naturalcure", &["pound"]),
    ];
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
                .map(|mid| MoveSlot {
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
        side.pokemon[0].is_active = true;
        side.pokemon[1].is_active = true;
    }
    battle
}

fn p1_action_set() -> [SlotAction; 2] {
    [
        SlotAction::Move {
            move_id: Id::new("bodyslam"),
            target_loc: 1,
            mechanic: None,
        },
        SlotAction::Move {
            move_id: Id::new("pound"),
            target_loc: 2,
            mechanic: None,
        },
    ]
}

fn p2_action_set() -> [SlotAction; 2] {
    // P2 just lobs Pounds back so the only stochastic outcome on the
    // shared turn is P1 Snorlax's Body Slam paralysis on Venusaur.
    [
        SlotAction::Move {
            move_id: Id::new("pound"),
            target_loc: 1,
            mechanic: None,
        },
        SlotAction::Move {
            move_id: Id::new("pound"),
            target_loc: 2,
            mechanic: None,
        },
    ]
}

fn paralysis_count(insts: &[Instruction]) -> usize {
    insts
        .iter()
        .filter(|inst| {
            matches!(
                inst,
                Instruction::SetStatus {
                    new_status: StatusCondition::Par,
                    ..
                }
            )
        })
        .count()
}

#[test]
fn deterministic_doubles_path_picks_one_branch() {
    let mut battle = make_doubles_battle();
    let p1 = p1_action_set();
    let p2 = p2_action_set();
    let outcomes = generate_instructions_from_doubles_choices(
        &mut battle,
        [&p1[0], &p1[1]],
        [&p2[0], &p2[1]],
        &BranchConfig::compressed(),
    );
    assert_eq!(
        outcomes.len(),
        1,
        "deterministic generator should always return one branch"
    );
    assert!(outcomes[0].percentage > 0.0);
}

#[test]
fn sampler_produces_distinct_outcomes_across_seeds() {
    let p1 = p1_action_set();
    let p2 = p2_action_set();

    let mut signatures: std::collections::HashSet<String> = std::collections::HashSet::new();
    for seed in 1u64..=64u64 {
        let mut battle = make_doubles_battle();
        let mut sampler = DoublesSampler::new(seed);
        let outcome = generate_doubles_outcome_sampled(
            &mut battle,
            [&p1[0], &p1[1]],
            [&p2[0], &p2[1]],
            &BranchConfig::compressed(),
            &mut sampler,
        );
        let sig = format!("{:?}", outcome.instruction_list);
        signatures.insert(sig);
    }
    // Two Body Slam uses give branch states that differ in paralysis,
    // damage roll spread, and (sometimes) crit. With 64 seeds we should
    // see well more than 1 distinct outcome — assert >= 2 to keep the
    // test stable across compressed-mode tuning.
    assert!(
        signatures.len() >= 2,
        "expected the sampler to produce >1 distinct outcomes, got {}",
        signatures.len()
    );
}

#[test]
fn sampler_paralysis_frequency_matches_underlying_probability() {
    // P1 Snorlax → P2 Venusaur with Body Slam (30% paralysis,
    // Venusaur is Grass/Poison so paralysis-eligible). The other
    // three slots use Pound (deterministic), so the only stochastic
    // event the sampler can branch on is the body-slam secondary.
    //
    // With many independent samples the empirical paralysis rate
    // should track the engine's underlying P(par) closely.
    let p1 = p1_action_set();
    let p2 = p2_action_set();

    let trials: u32 = 1500;
    let mut paralyzed = 0u32;
    for seed in 1..=trials as u64 {
        let mut battle = make_doubles_battle();
        let mut sampler = DoublesSampler::new(seed.wrapping_mul(0x9E3779B97F4A7C15));
        let outcome = generate_doubles_outcome_sampled(
            &mut battle,
            [&p1[0], &p1[1]],
            [&p2[0], &p2[1]],
            &BranchConfig::compressed(),
            &mut sampler,
        );
        if paralysis_count(&outcome.instruction_list) >= 1 {
            paralyzed += 1;
        }
    }

    let empirical = paralyzed as f64 / trials as f64;
    // Body Slam: 30% paralysis. Allow ±0.07 absolute (binomial 95%
    // band at n=1500, p=0.3 is ±0.023, but compressed-mode collapse
    // and KO-vs-survive heuristics may shift the realized rate
    // slightly — keep the band loose enough to avoid flakiness).
    assert!(
        (0.23..=0.37).contains(&empirical),
        "expected paralysis frequency near 0.30, got {:.3} ({}/{})",
        empirical, paralyzed, trials
    );
}

#[test]
fn sampler_restores_battle_state_byte_for_byte() {
    let mut battle = make_doubles_battle();
    let before = {
        let mut s = champions_engine::state::BattleState::from_battle(&battle);
        s.normalize();
        s.to_json().expect("battle state should serialize")
    };
    let p1 = p1_action_set();
    let p2 = p2_action_set();
    let mut sampler = DoublesSampler::new(0xCAFEBABE);
    let _ = generate_doubles_outcome_sampled(
        &mut battle,
        [&p1[0], &p1[1]],
        [&p2[0], &p2[1]],
        &BranchConfig::compressed(),
        &mut sampler,
    );
    let after = {
        let mut s = champions_engine::state::BattleState::from_battle(&battle);
        s.normalize();
        s.to_json().expect("battle state should serialize")
    };
    assert_eq!(
        after, before,
        "doubles sampler should leave the battle state unchanged on return"
    );
}

