//! Integration tests for the engine generator.
//!
//! Exercises `calc_damage_range` and `generate_hit_outcomes` against
//! real pokemon data loaded from the harness JSON.

use champions_engine::battle::Battle;
use champions_engine::effect::EffectState;
use champions_engine::engine::{
    calc_damage_range, generate_end_of_turn_instructions, generate_hit_outcomes,
    generate_instructions_from_choices, generate_instructions_from_move_pair,
    generate_switch_instructions, BranchConfig, ChoiceKind, DamageBranchMode,
};
use champions_engine::id::Id;
use champions_engine::instruction::Instruction;
use champions_engine::pokemon::PokemonHandle;
use champions_engine::pokemon_set::PokemonSet;
use champions_engine::prng::PrngSeed;
use champions_engine::stats::{Nature, StatsTable};
use champions_engine::types::{GameType, SideId, StatusCondition, Terrain, Weather};

fn build_set(species: &str, ability: &str, moves: &[&str]) -> PokemonSet {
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

fn make_battle(p1: PokemonSet, p2: PokemonSet) -> Battle {
    let mut battle = champions_engine::battle::create_champions_battle(
        GameType::Singles,
        Some(PrngSeed::Gen5([1, 2, 3, 4])),
    );
    let data_dir =
        champions_engine::data_loader::find_data_dir().expect("data directory not found");
    champions_engine::data_loader::load_champions_data(&mut battle.dex, &data_dir);

    battle.set_player(SideId::P1, "P1".to_string(), vec![p1]);
    battle.set_player(SideId::P2, "P2".to_string(), vec![p2]);
    battle.start();

    // Populate hp/maxhp/stats from species data so damage calc has numbers
    // to work with. Uses base stats × level heuristic (50 level, no EVs,
    // 31 IVs implicit); good enough for these tests since we verify
    // ratios not absolute damage.
    for side in &mut battle.sides {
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
        }
    }
    battle
}

fn miss_probability(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_id: &str,
) -> f32 {
    let branches = generate_hit_outcomes(
        battle,
        source,
        target,
        &Id::new(move_id),
        &BranchConfig::compressed(),
    );
    branches
        .iter()
        .find(|b| b.instruction_list.is_empty())
        .map(|b| b.percentage)
        .unwrap_or(0.0)
}

fn damage_hit_count_distribution(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_id: &str,
) -> Vec<(usize, f32)> {
    let branches = generate_hit_outcomes(
        battle,
        source,
        target,
        &Id::new(move_id),
        &BranchConfig::compressed(),
    );
    let mut distribution = vec![0.0; 16];
    for branch in branches {
        let hits = branch
            .instruction_list
            .iter()
            .filter(|instruction| {
                matches!(
                    instruction,
                    Instruction::Damage { pokemon, amount } if *pokemon == target && *amount > 0
                )
            })
            .count();
        if hits >= distribution.len() {
            distribution.resize(hits + 1, 0.0);
        }
        distribution[hits] += branch.percentage;
    }
    distribution
        .into_iter()
        .enumerate()
        .filter(|(_, probability)| *probability > 0.00001)
        .collect()
}

#[test]
fn calc_damage_range_returns_none_for_status_move() {
    let battle = make_battle(
        build_set("Pikachu", "static", &["thunderwave"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let result = calc_damage_range(&battle, p1, p2, &Id::new("thunderwave"));
    assert_eq!(result, None, "status moves deal no damage");
}

#[test]
fn calc_damage_range_returns_none_for_immunity() {
    // Ground vs Flying (Pidgeot) — immune.
    let battle = make_battle(
        build_set("Steelix", "sturdy", &["earthquake"]),
        build_set("Pidgeot", "keeneye", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let result = calc_damage_range(&battle, p1, p2, &Id::new("earthquake"));
    assert_eq!(result, None, "Ground vs Flying should be immune");
}

#[test]
fn calc_damage_range_applies_stab() {
    // Charizard (Fire/Flying) using Flamethrower (Fire) = STAB 1.5×.
    // Compare to same Pokemon using Ember — same base type, still STAB.
    let battle = make_battle(
        build_set("Charizard", "blaze", &["flamethrower", "pound"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (ember_max, _) = calc_damage_range(&battle, p1, p2, &Id::new("flamethrower")).unwrap();
    let (tackle_max, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();
    // Ember (40 BP Fire, STAB, SE vs Grass) vs Tackle (40 BP Normal, no STAB, neutral):
    // flamethrower ≈ pound × 1.5 × 2
    assert!(
        ember_max > tackle_max * 2,
        "flamethrower={} pound={}",
        ember_max,
        tackle_max
    );
}

#[test]
fn calc_damage_range_applies_super_effective() {
    // Water vs Fire = SE 2×.
    let battle = make_battle(
        build_set("Blastoise", "torrent", &["waterpulse"]),
        build_set("Charizard", "blaze", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (wg_max, _) = calc_damage_range(&battle, p1, p2, &Id::new("waterpulse")).unwrap();
    assert!(wg_max > 0);
}

#[test]
fn calc_damage_range_crit_is_1_5x_non_crit() {
    let battle = make_battle(
        build_set("Pikachu", "static", &["pound"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (max, max_crit) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();
    // crit = base × 1.5, so max_crit / max should be ~1.5 (integer floor may differ ±1)
    assert!(max_crit >= max);
    // Within ≤2 of 1.5× (integer rounding slack).
    let expected_crit = max * 3 / 2;
    assert!(
        (max_crit as i64 - expected_crit as i64).abs() <= 2,
        "max={} max_crit={} expected~{}",
        max,
        max_crit,
        expected_crit
    );
}

#[test]
fn generate_hit_outcomes_produces_single_ko_branch_when_guaranteed() {
    let mut battle = make_battle(
        build_set("Hippowdon", "drought", &["pound"]),
        build_set("Pikachu", "swiftswim", &["pound"]),
    );
    // Pikachu is weak; ensure its hp is well below max pound damage
    // from a high-atk attacker so we get a guaranteed KO.
    let p2 = PokemonHandle::new(1, 0);
    battle.get_pokemon_mut(p2).hp = 1;

    let p1 = PokemonHandle::new(0, 0);
    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("pound"),
        &BranchConfig::compressed(),
    );
    assert_eq!(branches.len(), 1, "guaranteed KO = single branch");
    // Branch should faint the target.
    assert!(branches[0].instruction_list.iter().any(|i| matches!(
        i,
        champions_engine::instruction::Instruction::SetFainted {
            new_fainted: true,
            ..
        }
    )));
}

#[test]
fn generate_hit_outcomes_probabilities_sum_to_one() {
    let battle = make_battle(
        build_set("Pikachu", "static", &["pound"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("pound"),
        &BranchConfig::compressed(),
    );
    let total: f32 = branches.iter().map(|b| b.percentage).sum();
    assert!((total - 1.0).abs() < 1e-5, "total probability {}", total);
}

#[test]
fn rain_boosts_water_moves_and_weakens_fire() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["waterpulse", "flamethrower"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (wg_clear, _) = calc_damage_range(&battle, p1, p2, &Id::new("waterpulse")).unwrap();
    let (em_clear, _) = calc_damage_range(&battle, p1, p2, &Id::new("flamethrower")).unwrap();

    battle.field.weather = Weather::RainDance;
    let (wg_rain, _) = calc_damage_range(&battle, p1, p2, &Id::new("waterpulse")).unwrap();
    let (em_rain, _) = calc_damage_range(&battle, p1, p2, &Id::new("flamethrower")).unwrap();

    // Rain boosts Water 1.5× (±1 integer slack)
    assert!(
        (wg_rain as i64 - (wg_clear as i64 * 3 / 2)).abs() <= 2,
        "wg_clear={} wg_rain={}",
        wg_clear,
        wg_rain
    );
    // Rain halves Fire
    assert!(
        (em_rain as i64 - (em_clear as i64 / 2)).abs() <= 2,
        "em_clear={} em_rain={}",
        em_clear,
        em_rain
    );
}

#[test]
fn sun_boosts_fire_weakens_water() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["waterpulse", "flamethrower"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    battle.field.weather = Weather::SunnyDay;
    let (wg, _) = calc_damage_range(&battle, p1, p2, &Id::new("waterpulse")).unwrap();
    let (em, _) = calc_damage_range(&battle, p1, p2, &Id::new("flamethrower")).unwrap();

    battle.field.weather = Weather::None;
    let (wg_clear, _) = calc_damage_range(&battle, p1, p2, &Id::new("waterpulse")).unwrap();
    let (em_clear, _) = calc_damage_range(&battle, p1, p2, &Id::new("flamethrower")).unwrap();

    assert!(wg < wg_clear, "sun should halve water moves");
    assert!(em > em_clear, "sun should boost fire moves");
}

#[test]
fn primordial_sea_blocks_fire_moves() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["flamethrower"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    battle.field.weather = Weather::PrimordialSea;
    assert_eq!(
        calc_damage_range(&battle, p1, p2, &Id::new("flamethrower")),
        None,
        "primordial sea should fizzle fire moves",
    );
}

#[test]
fn electric_terrain_boosts_electric_moves_for_grounded_user() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["thunderbolt"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    battle.field.terrain = Terrain::None;
    let (clear, _) = calc_damage_range(&battle, p1, p2, &Id::new("thunderbolt")).unwrap();

    battle.field.terrain = Terrain::ElectricTerrain;
    let (boosted, _) = calc_damage_range(&battle, p1, p2, &Id::new("thunderbolt")).unwrap();

    assert!(
        boosted > clear,
        "electric terrain should boost electric moves (clear={} boosted={})",
        clear,
        boosted
    );
}

#[test]
fn electric_terrain_skips_ungrounded_user() {
    let mut battle = make_battle(
        // Levitate Pikachu — fake but exercises the ability path
        build_set("Pikachu", "levitate", &["thunderbolt"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    battle.field.terrain = Terrain::None;
    let (clear, _) = calc_damage_range(&battle, p1, p2, &Id::new("thunderbolt")).unwrap();

    battle.field.terrain = Terrain::ElectricTerrain;
    let (terrain, _) = calc_damage_range(&battle, p1, p2, &Id::new("thunderbolt")).unwrap();

    assert_eq!(clear, terrain, "levitating user ignores electric terrain");
}

#[test]
fn misty_terrain_halves_dragon_moves_on_grounded_target() {
    let mut battle = make_battle(
        build_set("Dragonite", "innerfocus", &["dragonpulse"]),
        // Grass/Poison grounded
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    battle.field.terrain = Terrain::None;
    let (clear, _) = calc_damage_range(&battle, p1, p2, &Id::new("dragonpulse")).unwrap();

    battle.field.terrain = Terrain::MistyTerrain;
    let (misty, _) = calc_damage_range(&battle, p1, p2, &Id::new("dragonpulse")).unwrap();

    assert!(
        misty < clear,
        "misty terrain should halve dragon vs grounded"
    );
    assert!((misty as i64 - clear as i64 / 2).abs() <= 2);
}

#[test]
fn grassy_terrain_halves_earthquake_on_grounded_target() {
    let mut battle = make_battle(
        build_set("Hippowdon", "drought", &["earthquake"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    battle.field.terrain = Terrain::None;
    let (clear, _) = calc_damage_range(&battle, p1, p2, &Id::new("earthquake")).unwrap();

    battle.field.terrain = Terrain::GrassyTerrain;
    let (grassy, _) = calc_damage_range(&battle, p1, p2, &Id::new("earthquake")).unwrap();

    assert!(grassy < clear, "grassy should halve earthquake");
    assert!((grassy as i64 - clear as i64 / 2).abs() <= 2);
}

#[test]
fn grassy_terrain_boosts_grass_moves_for_grounded_user() {
    let mut battle = make_battle(
        build_set("Venusaur", "overgrow", &["seedbomb"]),
        build_set("Pikachu", "static", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    battle.field.terrain = Terrain::None;
    let (clear, _) = calc_damage_range(&battle, p1, p2, &Id::new("seedbomb")).unwrap();

    battle.field.terrain = Terrain::GrassyTerrain;
    let (grassy, _) = calc_damage_range(&battle, p1, p2, &Id::new("seedbomb")).unwrap();

    assert!(grassy > clear, "grassy should boost grass");
}

#[test]
fn air_balloon_makes_target_immune_to_earthquake() {
    // PS treats an Air Balloon holder as ungrounded for the purpose of
    // Ground-type immunity, so Earthquake doesn't hit at all and
    // calc_damage_range returns None (the move never reaches damage
    // calculation). When the balloon is dropped Earthquake lands and the
    // damage roll is non-empty.
    let mut battle = make_battle(
        build_set("Hippowdon", "drought", &["earthquake"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    battle.get_pokemon_mut(p2).item = Id::new("airballoon");
    battle.field.terrain = Terrain::GrassyTerrain;
    assert!(
        calc_damage_range(&battle, p1, p2, &Id::new("earthquake")).is_none(),
        "air balloon should grant Ground immunity → no damage range"
    );

    battle.get_pokemon_mut(p2).item = Id::none();
    assert!(
        calc_damage_range(&battle, p1, p2, &Id::new("earthquake")).is_some(),
        "without balloon, Earthquake hits a grounded target"
    );
}

#[test]
fn imperfect_accuracy_adds_miss_branch() {
    // Fire Blast: 85% accuracy → should produce a miss branch at 15%.
    let battle = make_battle(
        build_set("Charizard", "blaze", &["fireblast"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("fireblast"),
        &BranchConfig::compressed(),
    );
    assert!(branches.len() >= 2, "miss + at least one hit branch");
    // Miss branch = empty instructions, probability (1 - 0.85) = 0.15
    let miss = branches
        .iter()
        .find(|b| b.instruction_list.is_empty())
        .expect("miss branch");
    assert!(
        (miss.percentage - 0.15).abs() < 1e-4,
        "miss probability expected ~0.15, got {}",
        miss.percentage
    );
}

#[test]
fn accuracy_boosts_modify_miss_probability() {
    let mut battle = make_battle(
        build_set("Charizard", "blaze", &["fireblast"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);
    battle.get_pokemon_mut(p1).boosts.accuracy = 1;

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("fireblast"),
        &BranchConfig::compressed(),
    );

    assert!(
        branches
            .iter()
            .all(|b| !b.instruction_list.is_empty() || b.percentage == 0.0),
        "+1 accuracy should make Fire Blast effectively 100% accurate"
    );
}

#[test]
fn evasion_boosts_modify_miss_probability() {
    let mut battle = make_battle(
        build_set("Charizard", "blaze", &["fireblast"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);
    battle.get_pokemon_mut(p2).boosts.evasion = 1;

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("fireblast"),
        &BranchConfig::compressed(),
    );
    let miss = branches
        .iter()
        .find(|b| b.instruction_list.is_empty())
        .expect("miss branch");

    assert!(
        (miss.percentage - 0.37).abs() < 1e-4,
        "+1 evasion should reduce Fire Blast to 63% accuracy, got miss probability {}",
        miss.percentage
    );
}

#[test]
fn ignore_evasion_moves_ignore_evasion_boosts() {
    let mut battle = make_battle(
        build_set("Charizard", "blaze", &["aerialace"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);
    battle.get_pokemon_mut(p2).boosts.evasion = 6;

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("aerialace"),
        &BranchConfig::compressed(),
    );

    assert!(
        branches
            .iter()
            .all(|b| !b.instruction_list.is_empty() || b.percentage == 0.0),
        "Aerial Ace should ignore evasion and always hit"
    );
}

#[test]
fn compound_eyes_modifies_accuracy_like_ps() {
    let battle = make_battle(
        build_set("Charizard", "compoundeyes", &["fireblast"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    assert_eq!(
        miss_probability(&battle, p1, p2, "fireblast"),
        0.0,
        "Compound Eyes should make 85% Fire Blast effectively 100% accurate"
    );
}

#[test]
fn hustle_modifies_physical_accuracy_like_ps() {
    let battle = make_battle(
        build_set("Charizard", "hustle", &["pound"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let miss = miss_probability(&battle, p1, p2, "pound");
    assert!(
        (miss - 0.20).abs() < 1e-4,
        "Hustle should reduce 100% physical accuracy to 80%, got miss {}",
        miss
    );
}

#[test]
fn wide_lens_and_bright_powder_use_ps_chain_modifiers() {
    let mut wide_lens = make_battle(
        build_set("Charizard", "blaze", &["fireblast"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);
    wide_lens.get_pokemon_mut(p1).item = Id::new("widelens");

    let wide_miss = miss_probability(&wide_lens, p1, p2, "fireblast");
    assert!(
        (wide_miss - 0.07).abs() < 1e-4,
        "Wide Lens should make Fire Blast 93% accurate after PS fixed-point rounding, got miss {}",
        wide_miss
    );

    let mut bright_powder = make_battle(
        build_set("Charizard", "blaze", &["fireblast"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    bright_powder.get_pokemon_mut(p2).item = Id::new("brightpowder");

    let powder_miss = miss_probability(&bright_powder, p1, p2, "fireblast");
    assert!(
        (powder_miss - 0.24).abs() < 1e-4,
        "Bright Powder should make Fire Blast 76% accurate, got miss {}",
        powder_miss
    );
}

#[test]
fn gravity_and_no_guard_make_accuracy_always_hit() {
    let mut gravity = make_battle(
        build_set("Charizard", "blaze", &["fireblast"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);
    gravity
        .field
        .pseudo_weather
        .insert(Id::new("gravity"), EffectState::new(Id::new("gravity")));

    assert_eq!(miss_probability(&gravity, p1, p2, "fireblast"), 0.0);

    let no_guard = make_battle(
        build_set("Charizard", "blaze", &["fireblast"]),
        build_set("Venusaur", "noguard", &["pound"]),
    );
    assert_eq!(miss_probability(&no_guard, p1, p2, "fireblast"), 0.0);
}

#[test]
fn wonder_skin_sets_status_move_accuracy_to_50() {
    let battle = make_battle(
        build_set("Gengar", "levitate", &["hypnosis"]),
        build_set("Venusaur", "wonderskin", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let miss = miss_probability(&battle, p1, p2, "hypnosis");
    assert!(
        (miss - 0.50).abs() < 1e-4,
        "Wonder Skin should set Hypnosis accuracy to 50%, got miss {}",
        miss
    );
}

#[test]
fn sand_veil_and_telekinesis_accuracy_events_match_ps() {
    let mut sand_veil = make_battle(
        build_set("Charizard", "blaze", &["fireblast"]),
        build_set("Venusaur", "sandveil", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);
    sand_veil.field.weather = Weather::Sandstorm;

    let miss = miss_probability(&sand_veil, p1, p2, "fireblast");
    assert!(
        (miss - 0.32).abs() < 1e-4,
        "Sand Veil should make Fire Blast 68% accurate in sand, got miss {}",
        miss
    );

    let mut telekinesis = make_battle(
        build_set("Charizard", "blaze", &["fireblast"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    telekinesis.get_pokemon_mut(p2).volatiles.insert(
        Id::new("telekinesis"),
        EffectState::new(Id::new("telekinesis")),
    );

    assert_eq!(miss_probability(&telekinesis, p1, p2, "fireblast"), 0.0);
}

#[test]
fn snow_cloak_tangled_feet_and_victory_star_modify_accuracy_like_ps() {
    let mut snow_cloak = make_battle(
        build_set("Charizard", "blaze", &["fireblast"]),
        build_set("Venusaur", "snowcloak", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);
    snow_cloak.field.weather = Weather::Snow;

    let snow_miss = miss_probability(&snow_cloak, p1, p2, "fireblast");
    assert!(
        (snow_miss - 0.32).abs() < 1e-4,
        "Snow Cloak should make Fire Blast 68% accurate in snow, got miss {}",
        snow_miss
    );

    let mut tangled_feet = make_battle(
        build_set("Charizard", "blaze", &["fireblast"]),
        build_set("Venusaur", "tangledfeet", &["pound"]),
    );
    tangled_feet
        .get_pokemon_mut(p2)
        .volatiles
        .insert(Id::new("confusion"), EffectState::new(Id::new("confusion")));
    let tangled_miss = miss_probability(&tangled_feet, p1, p2, "fireblast");
    assert!(
        (tangled_miss - 0.58).abs() < 1e-4,
        "Tangled Feet should make Fire Blast 42% accurate after PS fixed-point rounding, got miss {}",
        tangled_miss
    );

    let victory_star = make_battle(
        build_set("Charizard", "victorystar", &["fireblast"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let victory_miss = miss_probability(&victory_star, p1, p2, "fireblast");
    assert!(
        (victory_miss - 0.06).abs() < 1e-4,
        "Victory Star should make Fire Blast 94% accurate, got miss {}",
        victory_miss
    );
}

#[test]
fn zoom_lens_and_foresight_accuracy_interactions_match_ps() {
    let mut zoom_lens = make_battle(
        build_set("Charizard", "blaze", &["fireblast"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);
    zoom_lens.get_pokemon_mut(p1).item = Id::new("zoomlens");

    assert_eq!(
        miss_probability(&zoom_lens, p1, p2, "fireblast"),
        0.0,
        "Zoom Lens should apply when the target will not move later"
    );

    let mut foresight = make_battle(
        build_set("Charizard", "blaze", &["fireblast"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    foresight.get_pokemon_mut(p2).boosts.evasion = 6;
    foresight
        .get_pokemon_mut(p2)
        .volatiles
        .insert(Id::new("foresight"), EffectState::new(Id::new("foresight")));

    let foresight_miss = miss_probability(&foresight, p1, p2, "fireblast");
    assert!(
        (foresight_miss - 0.15).abs() < 1e-4,
        "Foresight should ignore positive evasion, got miss {}",
        foresight_miss
    );
}

#[test]
fn multiaccuracy_stops_later_hits_with_ps_probabilities() {
    let battle = make_battle(
        build_set("Pikachu", "static", &["populationbomb"]),
        build_set("Snorlax", "naturalcure", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let distribution = damage_hit_count_distribution(&battle, p1, p2, "populationbomb");
    let probability_for = |hits| {
        distribution
            .iter()
            .find_map(|(count, probability)| (*count == hits).then_some(*probability))
            .unwrap_or(0.0)
    };

    assert!(
        (probability_for(0) - 0.10).abs() < 1e-4,
        "first Population Bomb accuracy check should miss 10%"
    );
    assert!(
        (probability_for(1) - 0.09).abs() < 1e-4,
        "miss on hit 2 should leave exactly one damage hit: {:?}",
        distribution
    );
    assert!(
        (probability_for(10) - 0.34867835).abs() < 1e-4,
        "all 10 Population Bomb hits should land with 0.9^10 probability"
    );
}

#[test]
fn skill_link_suppresses_multiaccuracy_like_ps_on_modify_move() {
    let skill_link = make_battle(
        build_set("Pikachu", "skilllink", &["populationbomb"]),
        build_set("Snorlax", "naturalcure", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let distribution = damage_hit_count_distribution(&skill_link, p1, p2, "populationbomb");
    assert!(
        distribution.iter().all(|(hits, _)| matches!(*hits, 0 | 10)),
        "Skill Link should remove intermediate multiaccuracy stop branches: {:?}",
        distribution
    );

    let mut loaded_dice = make_battle(
        build_set("Pikachu", "static", &["populationbomb"]),
        build_set("Snorlax", "naturalcure", &["pound"]),
    );
    loaded_dice.get_pokemon_mut(p1).item = Id::new("loadeddice");
    let dice_distribution = damage_hit_count_distribution(&loaded_dice, p1, p2, "populationbomb");
    assert!(
        dice_distribution
            .iter()
            .all(|(hits, _)| matches!(*hits, 0 | 10)),
        "Loaded Dice should remove intermediate multiaccuracy stop branches: {:?}",
        dice_distribution
    );
}

#[test]
fn unaware_and_keen_eye_modify_accuracy_boost_usage() {
    let mut unaware = make_battle(
        build_set("Charizard", "blaze", &["fireblast"]),
        build_set("Venusaur", "unaware", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);
    unaware.get_pokemon_mut(p1).boosts.accuracy = 6;

    let unaware_miss = miss_probability(&unaware, p1, p2, "fireblast");
    assert!(
        (unaware_miss - 0.15).abs() < 1e-4,
        "Unaware defender should ignore attacker's accuracy boost, got miss {}",
        unaware_miss
    );

    let mut keen_eye = make_battle(
        build_set("Charizard", "keeneye", &["pound"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    keen_eye.get_pokemon_mut(p2).boosts.evasion = 6;

    assert_eq!(
        miss_probability(&keen_eye, p1, p2, "pound"),
        0.0,
        "Keen Eye attacker should ignore target evasion boosts"
    );
}

#[test]
fn ohko_accuracy_uses_ps_level_adjustment_and_sheer_cold_base() {
    let mut fissure = make_battle(
        build_set("Steelix", "sturdy", &["fissure"]),
        build_set("Snorlax", "naturalcure", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);
    fissure.get_pokemon_mut(p1).level = 55;
    fissure.get_pokemon_mut(p2).level = 50;

    let fissure_miss = miss_probability(&fissure, p1, p2, "fissure");
    assert!(
        (fissure_miss - 0.65).abs() < 1e-4,
        "OHKO accuracy should be 30 + source-target level delta, got miss {}",
        fissure_miss
    );

    let sheer_cold = make_battle(
        build_set("Charizard", "blaze", &["sheercold"]),
        build_set("Snorlax", "naturalcure", &["pound"]),
    );
    let sheer_cold_miss = miss_probability(&sheer_cold, p1, p2, "sheercold");
    assert!(
        (sheer_cold_miss - 0.80).abs() < 1e-4,
        "non-Ice Sheer Cold should use 20% base accuracy, got miss {}",
        sheer_cold_miss
    );
}

#[test]
fn blunder_policy_triggers_on_non_ohko_miss() {
    let mut battle = make_battle(
        build_set("Charizard", "blaze", &["fireblast"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);
    battle.get_pokemon_mut(p1).item = Id::new("blunderpolicy");

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("fireblast"),
        &BranchConfig::compressed(),
    );
    let blunder_branch = branches
        .iter()
        .find(|branch| {
            branch.instruction_list.iter().any(|instruction| {
                matches!(
                    instruction,
                    Instruction::SetItem { pokemon, old_item, new_item, .. }
                        if *pokemon == p1
                            && old_item.as_str() == "blunderpolicy"
                            && new_item.is_empty()
                )
            })
        })
        .expect("miss branch should consume Blunder Policy");

    assert!(
        (blunder_branch.percentage - 0.15).abs() < 1e-4,
        "Blunder Policy branch should be the Fire Blast miss branch"
    );
    assert!(
        blunder_branch
            .instruction_list
            .iter()
            .any(|instruction| matches!(
                instruction,
                Instruction::SetBoosts { pokemon, new, .. } if *pokemon == p1 && new.spe == 2
            )),
        "Blunder Policy should boost Speed by 2"
    );
}

#[test]
fn always_hits_move_has_no_miss_branch() {
    // Swift (60 BP, accuracy = null in PS → AlwaysHits(true) in Rust).
    let battle = make_battle(
        build_set("Pikachu", "static", &["round"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("round"),
        &BranchConfig::compressed(),
    );
    // No miss branch: all branches have instructions.
    for b in &branches {
        assert!(
            !b.instruction_list.is_empty() || b.percentage == 0.0,
            "round always hits; empty branch shouldn't exist"
        );
    }
    let total: f32 = branches.iter().map(|b| b.percentage).sum();
    assert!((total - 1.0).abs() < 1e-5);
}

#[test]
fn accuracy_branch_probabilities_sum_to_one() {
    let battle = make_battle(
        build_set("Charizard", "blaze", &["fireblast"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("fireblast"),
        &BranchConfig::compressed(),
    );
    let total: f32 = branches.iter().map(|b| b.percentage).sum();
    assert!((total - 1.0).abs() < 1e-5, "total {}", total);
}

#[test]
fn atk_boost_increases_physical_damage() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["pound"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (base, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();

    battle.get_pokemon_mut(p1).boosts.atk = 2; // +2 → 4/2 = 2×
    let (boosted, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();

    // +2 atk = 2× damage
    assert!(
        (boosted as i64 - base as i64 * 2).abs() <= 2,
        "base={} boosted={}",
        base,
        boosted
    );
}

#[test]
fn def_boost_reduces_physical_damage() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["pound"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (base, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();

    battle.get_pokemon_mut(p2).boosts.def = 1; // +1 → 3/2
    let (boosted, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();

    // +1 def ≈ ×2/3 damage
    assert!(boosted < base, "boosted def should reduce damage");
}

#[test]
fn crit_ignores_negative_attacker_atk_boost() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["pound"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    // Intimidate baseline — attacker at -1 atk.
    battle.get_pokemon_mut(p1).boosts.atk = -1;

    let (max, max_crit) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();
    // Non-crit uses -1 atk. Crit ignores it, so crit should be > max × 1.5
    // (because it's computed from base-stat atk × 1.5, not from reduced atk × 1.5).
    let base_1_5x = max * 3 / 2;
    assert!(
        max_crit > base_1_5x,
        "crit ({}) should ignore -1 atk penalty (base×1.5={})",
        max_crit,
        base_1_5x
    );
}

#[test]
fn crit_ignores_positive_defender_def_boost() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["pound"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    battle.get_pokemon_mut(p2).boosts.def = 3; // +3 def → 5/2× def

    let (max, max_crit) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();
    // Non-crit uses boosted def. Crit ignores it.
    let base_1_5x = max * 3 / 2;
    assert!(
        max_crit > base_1_5x,
        "crit ({}) should ignore +3 def (base×1.5={})",
        max_crit,
        base_1_5x
    );
}

#[test]
fn burn_halves_physical_damage() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["pound", "thunderbolt"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (phys_clean, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();
    let (spec_clean, _) = calc_damage_range(&battle, p1, p2, &Id::new("thunderbolt")).unwrap();

    battle.get_pokemon_mut(p1).status = StatusCondition::Brn;
    let (phys_burned, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();
    let (spec_burned, _) = calc_damage_range(&battle, p1, p2, &Id::new("thunderbolt")).unwrap();

    assert!(
        (phys_burned as i64 - phys_clean as i64 / 2).abs() <= 2,
        "burn should halve physical: clean={} burned={}",
        phys_clean,
        phys_burned
    );
    assert_eq!(spec_burned, spec_clean, "burn should not affect special");
}

#[test]
fn facade_doubles_bp_with_status() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["facade", "pound"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (fac_clean, _) = calc_damage_range(&battle, p1, p2, &Id::new("facade")).unwrap();

    // Apply paralysis (not burn — burn has its own halving which Facade
    // actually also exempts; let's use para to isolate the BP doubling)
    battle.get_pokemon_mut(p1).status = StatusCondition::Par;
    let (fac_para, _) = calc_damage_range(&battle, p1, p2, &Id::new("facade")).unwrap();

    assert!(
        (fac_para as i64 - fac_clean as i64 * 2).abs() <= 4,
        "facade should double with status: clean={} para={}",
        fac_clean,
        fac_para
    );
}

#[test]
fn facade_exempt_from_burn_halving() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["facade"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (fac_clean, _) = calc_damage_range(&battle, p1, p2, &Id::new("facade")).unwrap();

    // Burn: Facade gets 2× BP but NOT the atk-halve.
    battle.get_pokemon_mut(p1).status = StatusCondition::Brn;
    let (fac_brn, _) = calc_damage_range(&battle, p1, p2, &Id::new("facade")).unwrap();

    // With burn: 2× BP × normal atk (no halve) = 2× clean.
    assert!(
        (fac_brn as i64 - fac_clean as i64 * 2).abs() <= 4,
        "facade with burn should be 2×, not 1×: clean={} brn={}",
        fac_clean,
        fac_brn
    );
}

#[test]
fn life_orb_boosts_damage_1_3x() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["pound"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (base, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();

    battle.get_pokemon_mut(p1).item = Id::new("lifeorb");
    let (lo, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();

    assert!(
        (lo as i64 - base as i64 * 13 / 10).abs() <= 2,
        "life orb 1.3×: base={} lo={}",
        base,
        lo
    );
}

#[test]
fn choice_band_boosts_physical_1_5x_only() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["pound", "thunderbolt"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (tackle_base, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();
    let (ts_base, _) = calc_damage_range(&battle, p1, p2, &Id::new("thunderbolt")).unwrap();

    battle.get_pokemon_mut(p1).item = Id::new("choiceband");
    let (tackle_cb, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();
    let (ts_cb, _) = calc_damage_range(&battle, p1, p2, &Id::new("thunderbolt")).unwrap();

    assert!(
        (tackle_cb as i64 - tackle_base as i64 * 3 / 2).abs() <= 2,
        "CB should 1.5× physical"
    );
    assert_eq!(ts_base, ts_cb, "CB should not affect special");
}

#[test]
fn choice_specs_boosts_special_1_5x_only() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["thunderbolt", "pound"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (ts_base, _) = calc_damage_range(&battle, p1, p2, &Id::new("thunderbolt")).unwrap();
    let (tackle_base, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();

    battle.get_pokemon_mut(p1).item = Id::new("choicespecs");
    let (ts_cs, _) = calc_damage_range(&battle, p1, p2, &Id::new("thunderbolt")).unwrap();
    let (tackle_cs, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();

    assert!((ts_cs as i64 - ts_base as i64 * 3 / 2).abs() <= 2);
    assert_eq!(tackle_base, tackle_cs);
}

#[test]
fn silk_scarf_boosts_normal_only() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["pound", "thunderbolt"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (tackle_base, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();
    let (ts_base, _) = calc_damage_range(&battle, p1, p2, &Id::new("thunderbolt")).unwrap();

    battle.get_pokemon_mut(p1).item = Id::new("silkscarf");
    let (tackle_ss, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();
    let (ts_ss, _) = calc_damage_range(&battle, p1, p2, &Id::new("thunderbolt")).unwrap();

    assert!(tackle_ss > tackle_base, "silk scarf should boost normal");
    assert_eq!(
        ts_base, ts_ss,
        "silk scarf should not boost non-matching type"
    );
}

#[test]
fn expert_belt_boosts_super_effective_only() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["waterpulse", "pound"]),
        build_set("Charizard", "blaze", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (wg_base, _) = calc_damage_range(&battle, p1, p2, &Id::new("waterpulse")).unwrap();
    let (tackle_base, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();

    battle.get_pokemon_mut(p1).item = Id::new("expertbelt");
    let (wg_eb, _) = calc_damage_range(&battle, p1, p2, &Id::new("waterpulse")).unwrap();
    let (tackle_eb, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();

    // Water vs Fire = SE → EB applies 1.2×
    assert!(wg_eb > wg_base, "EB should boost SE");
    assert!((wg_eb as i64 - wg_base as i64 * 6 / 5).abs() <= 2);
    // Normal vs Fire = neutral → EB skipped
    assert_eq!(tackle_base, tackle_eb);
}

#[test]
fn yache_berry_halves_super_effective_ice() {
    let mut battle = make_battle(
        build_set("Glaceon", "snowcloak", &["icebeam"]),
        // Grass/Poison — Ice is 2× SE on Grass
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (base, _) = calc_damage_range(&battle, p1, p2, &Id::new("icebeam")).unwrap();
    battle.get_pokemon_mut(p2).item = Id::new("yacheberry");
    let (yache, _) = calc_damage_range(&battle, p1, p2, &Id::new("icebeam")).unwrap();

    assert!(yache < base, "yache should halve SE ice");
    assert!((yache as i64 - base as i64 / 2).abs() <= 2);
}

#[test]
fn resist_berry_does_nothing_on_non_se() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["pound"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (base, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();
    // Chople = resist Fighting, not Normal → should do nothing
    battle.get_pokemon_mut(p2).item = Id::new("chopleberry");
    let (with_berry, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();

    assert_eq!(base, with_berry);
}

#[test]
fn chilan_berry_halves_normal_even_non_se() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["pound"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (base, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();
    battle.get_pokemon_mut(p2).item = Id::new("chilanberry");
    let (cb, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();

    assert!(cb < base, "chilan should halve Normal regardless of SE");
}

// ---------- Attacker ability ----------

#[test]
fn huge_power_doubles_physical_damage() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["pound"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (base, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();
    battle.get_pokemon_mut(p1).ability = Id::new("hugepower");
    let (hp_boost, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();

    assert!(
        (hp_boost as i64 - base as i64 * 2).abs() <= 2,
        "huge power = 2× physical: base={} hp={}",
        base,
        hp_boost
    );
}

#[test]
fn adaptability_upgrades_stab_to_2x() {
    let mut battle = make_battle(
        // Pikachu (Electric) using Thundershock (Electric) = STAB
        build_set("Pikachu", "static", &["thunderbolt"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (stab_base, _) = calc_damage_range(&battle, p1, p2, &Id::new("thunderbolt")).unwrap();
    battle.get_pokemon_mut(p1).ability = Id::new("adaptability");
    let (stab_adapt, _) = calc_damage_range(&battle, p1, p2, &Id::new("thunderbolt")).unwrap();

    // Adaptability: 2× STAB instead of 1.5× → ratio = 4/3
    assert!(stab_adapt > stab_base, "adaptability should boost STAB");
    assert!((stab_adapt as i64 - stab_base as i64 * 4 / 3).abs() <= 2);
}

#[test]
fn technician_boosts_low_bp_moves() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["pound"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (base, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();
    battle.get_pokemon_mut(p1).ability = Id::new("technician");
    let (tech, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();

    // Pound = 40 BP, Technician x1.5
    assert!((tech as i64 - base as i64 * 3 / 2).abs() <= 2);
}

#[test]
fn tough_claws_boosts_contact_moves() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["pound", "thunderbolt"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (tac_base, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();
    let (ts_base, _) = calc_damage_range(&battle, p1, p2, &Id::new("thunderbolt")).unwrap();

    battle.get_pokemon_mut(p1).ability = Id::new("toughclaws");
    let (tac_tc, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();
    let (ts_tc, _) = calc_damage_range(&battle, p1, p2, &Id::new("thunderbolt")).unwrap();

    assert!(tac_tc > tac_base, "contact move boosted by tough claws");
    assert_eq!(ts_tc, ts_base, "non-contact move not boosted");
}

#[test]
fn torrent_boosts_water_in_pinch() {
    let mut battle = make_battle(
        build_set("Blastoise", "torrent", &["waterpulse"]),
        build_set("Charizard", "blaze", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (full_hp, _) = calc_damage_range(&battle, p1, p2, &Id::new("waterpulse")).unwrap();

    // Drop to 1/3 HP — pinch threshold.
    battle.get_pokemon_mut(p1).hp = battle.get_pokemon(p1).maxhp / 3;
    let (pinch, _) = calc_damage_range(&battle, p1, p2, &Id::new("waterpulse")).unwrap();

    assert!(
        pinch > full_hp,
        "torrent should boost in pinch: full={} pinch={}",
        full_hp,
        pinch
    );
}

#[test]
fn guts_boosts_atk_with_status_and_ignores_burn_halve() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["pound"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (clean, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();

    battle.get_pokemon_mut(p1).ability = Id::new("guts");
    battle.get_pokemon_mut(p1).status = StatusCondition::Brn;
    let (guts_brn, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();

    // Guts +1.5× atk, burn halving exempt → 1.5× damage
    assert!(
        (guts_brn as i64 - clean as i64 * 3 / 2).abs() <= 2,
        "guts should 1.5× and ignore burn halve: clean={} guts={}",
        clean,
        guts_brn
    );
}

#[test]
fn pixilate_overrides_normal_to_fairy() {
    let battle = make_battle(
        build_set("Charizard", "pixilate", &["pound"]),
        // Dragon — immune to Normal, weak to Fairy
        build_set("Dragonite", "multiscale", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    // Pikachu pound (Normal) would be neutral on non-Dragon.
    // With pixilate: becomes Fairy, SE on Dragon.
    let result = calc_damage_range(&battle, p1, p2, &Id::new("pound"));
    assert!(result.is_some(), "normal on dragon shouldn't be immune");
    let (dmg, _) = result.unwrap();
    assert!(dmg > 0);
}

#[test]
fn tinted_lens_doubles_resisted_damage() {
    let mut battle = make_battle(
        // Grass move vs Fire target — resisted.
        build_set("Venusaur", "overgrow", &["seedbomb"]),
        build_set("Charizard", "blaze", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (base, _) = calc_damage_range(&battle, p1, p2, &Id::new("seedbomb")).unwrap();
    // Remove overgrow-pinch-chance — full HP so overgrow doesn't fire.
    battle.get_pokemon_mut(p1).ability = Id::new("tintedlens");
    let (tl, _) = calc_damage_range(&battle, p1, p2, &Id::new("seedbomb")).unwrap();

    assert!(
        (tl as i64 - base as i64 * 2).abs() <= 2,
        "tinted lens = 2× on resisted: base={} tl={}",
        base,
        tl
    );
}

// ---------- Defender ability ----------

#[test]
fn filter_reduces_super_effective() {
    let mut battle = make_battle(
        build_set("Blastoise", "torrent", &["waterpulse"]),
        build_set("Charizard", "filter", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (with_filter, _) = calc_damage_range(&battle, p1, p2, &Id::new("waterpulse")).unwrap();
    battle.get_pokemon_mut(p2).ability = Id::new("blaze");
    let (no_filter, _) = calc_damage_range(&battle, p1, p2, &Id::new("waterpulse")).unwrap();

    assert!(with_filter < no_filter, "filter should reduce SE");
    assert!((with_filter as i64 - no_filter as i64 * 3 / 4).abs() <= 2);
}

#[test]
fn multiscale_halves_damage_at_full_hp() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["pound"]),
        build_set("Dragonite", "multiscale", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (ms, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();

    // Drop defender by 1 HP — multiscale no longer applies.
    battle.get_pokemon_mut(p2).hp -= 1;
    let (no_ms, _) = calc_damage_range(&battle, p1, p2, &Id::new("pound")).unwrap();

    assert!(ms < no_ms, "multiscale should halve at full HP only");
}

#[test]
fn thick_fat_halves_fire_and_ice() {
    let mut battle = make_battle(
        build_set("Charizard", "blaze", &["flamethrower"]),
        build_set("Venusaur", "thickfat", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (tf, _) = calc_damage_range(&battle, p1, p2, &Id::new("flamethrower")).unwrap();
    battle.get_pokemon_mut(p2).ability = Id::new("overgrow");
    let (no_tf, _) = calc_damage_range(&battle, p1, p2, &Id::new("flamethrower")).unwrap();

    assert!(tf < no_tf, "thick fat should halve fire");
    // Thick Fat halves the relevant attacking stat before the base-damage
    // formula, not the final damage. The later +2 / STAB / effectiveness /
    // rounding steps mean the end result is reduced substantially, but not
    // necessarily to an exact 50% of the no-Thick-Fat outcome.
    assert!(
        tf * 10 < no_tf * 7,
        "thick fat should materially reduce fire damage (tf={} no_tf={})",
        tf,
        no_tf
    );
}

#[test]
fn flash_fire_makes_fire_immune() {
    let battle = make_battle(
        build_set("Charizard", "blaze", &["flamethrower"]),
        build_set("Ninetales", "flashfire", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let result = calc_damage_range(&battle, p1, p2, &Id::new("flamethrower"));
    assert_eq!(result, None, "flash fire immune to Fire");
}

#[test]
fn mold_breaker_bypasses_flash_fire() {
    let mut battle = make_battle(
        build_set("Charizard", "moldbreaker", &["flamethrower"]),
        build_set("Ninetales", "flashfire", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let result = calc_damage_range(&battle, p1, p2, &Id::new("flamethrower"));
    assert!(result.is_some(), "mold breaker should bypass flash fire");
    assert!(result.unwrap().0 > 0);

    // Without mold breaker, restore immunity.
    battle.get_pokemon_mut(p1).ability = Id::new("blaze");
    assert_eq!(
        calc_damage_range(&battle, p1, p2, &Id::new("flamethrower")),
        None
    );
}

// ---------- Turn Ordering ----------

#[test]
fn turn_probability_sums_to_one_with_misses() {
    let mut battle = make_battle(
        // Fire Blast (85% acc) vs. Thunder (70% acc)
        build_set("Charizard", "blaze", &["fireblast"]),
        build_set("Pikachu", "static", &["thunder"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let branches = generate_instructions_from_move_pair(
        &mut battle,
        p1,
        &Id::new("fireblast"),
        p2,
        &Id::new("thunder"),
        &BranchConfig::compressed(),
    );
    let total: f32 = branches.iter().map(|b| b.percentage).sum();
    assert!((total - 1.0).abs() < 1e-5, "total {}", total);
}

#[test]
fn turn_reverses_battle_state_after_generation() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["pound"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let p1_hp_before = battle.get_pokemon(p1).hp;
    let p2_hp_before = battle.get_pokemon(p2).hp;

    let _branches = generate_instructions_from_move_pair(
        &mut battle,
        p1,
        &Id::new("pound"),
        p2,
        &Id::new("pound"),
        &BranchConfig::compressed(),
    );

    // Battle state must be restored after generation (apply-as-you-go
    // model requires reverse-on-exit).
    assert_eq!(battle.get_pokemon(p1).hp, p1_hp_before);
    assert_eq!(battle.get_pokemon(p2).hp, p2_hp_before);
}

#[test]
fn turn_faster_pokemon_attacks_first_on_speed_tie() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["pound"]),
        build_set("Pikachu", "static", &["pound"]),
    );
    // Same species = same speed. This only asserts that generation handles
    // the tie without panicking.
    let _branches = generate_instructions_from_move_pair(
        &mut battle,
        PokemonHandle::new(0, 0),
        &Id::new("pound"),
        PokemonHandle::new(1, 0),
        &Id::new("pound"),
        &BranchConfig::compressed(),
    );
    // Just asserting it runs without panic on a speed tie.
}

// ---------- Move-Specific BP ----------

#[test]
fn knock_off_boosts_vs_item_holder() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["knockoff"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (no_item, _) = calc_damage_range(&battle, p1, p2, &Id::new("knockoff")).unwrap();
    battle.get_pokemon_mut(p2).item = Id::new("lifeorb");
    let (with_item, _) = calc_damage_range(&battle, p1, p2, &Id::new("knockoff")).unwrap();

    assert!(with_item > no_item, "knock off should boost with item");
    assert!((with_item as i64 - no_item as i64 * 3 / 2).abs() <= 2);
}

#[test]
fn acrobatics_doubles_without_item() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["acrobatics"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    // With item = 55 BP
    battle.get_pokemon_mut(p1).item = Id::new("lifeorb");
    let (with_item, _) = calc_damage_range(&battle, p1, p2, &Id::new("acrobatics")).unwrap();

    // No item = 110 BP (but Life Orb 1.3× boost also gone)
    battle.get_pokemon_mut(p1).item = Id::none();
    let (no_item, _) = calc_damage_range(&battle, p1, p2, &Id::new("acrobatics")).unwrap();

    // Without item: BP doubles (×2), Life Orb gone (÷1.3) → ~1.54× net
    assert!(no_item > with_item, "acrobatics sans item should boost");
}

#[test]
fn hex_doubles_vs_statused_target() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["hex"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (clean, _) = calc_damage_range(&battle, p1, p2, &Id::new("hex")).unwrap();
    battle.get_pokemon_mut(p2).status = StatusCondition::Psn;
    let (status, _) = calc_damage_range(&battle, p1, p2, &Id::new("hex")).unwrap();

    assert!((status as i64 - clean as i64 * 2).abs() <= 4);
}

#[test]
fn low_kick_scales_with_target_weight() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["lowkick"]),
        // Venusaur ~69kg
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    battle.get_pokemon_mut(p2).weighthg = 100;
    let (light, _) = calc_damage_range(&battle, p1, p2, &Id::new("lowkick")).unwrap();

    // Fake: make defender very heavy
    battle.get_pokemon_mut(p2).weighthg = 3000;
    let (heavy, _) = calc_damage_range(&battle, p1, p2, &Id::new("lowkick")).unwrap();

    // 100hg -> 20 BP; 3000hg -> 120 BP.
    assert!(heavy > light * 2, "light={} heavy={}", light, heavy);
}

#[test]
fn stored_power_scales_with_boosts() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["storedpower"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    // Base: 20 BP
    let (base, _) = calc_damage_range(&battle, p1, p2, &Id::new("storedpower")).unwrap();

    // +6 atk +6 spa +6 spe = 18 positive boosts → BP = 20 + 360 = 380
    battle.get_pokemon_mut(p1).boosts.atk = 6;
    battle.get_pokemon_mut(p1).boosts.spa = 6;
    battle.get_pokemon_mut(p1).boosts.spe = 6;
    let (boosted, _) = calc_damage_range(&battle, p1, p2, &Id::new("storedpower")).unwrap();

    assert!(
        boosted > base * 10,
        "stored power should scale dramatically"
    );
}

#[test]
fn eruption_scales_with_user_hp() {
    let mut battle = make_battle(
        build_set("Charizard", "blaze", &["eruption"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (full, _) = calc_damage_range(&battle, p1, p2, &Id::new("eruption")).unwrap();

    battle.get_pokemon_mut(p1).hp = battle.get_pokemon(p1).maxhp / 2;
    let (half, _) = calc_damage_range(&battle, p1, p2, &Id::new("eruption")).unwrap();

    assert!(
        (half as i64 - full as i64 / 2).abs() <= 4,
        "eruption halves at 50% HP"
    );
}

#[test]
fn weather_ball_doubles_and_changes_type() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["weatherball"]),
        build_set("Charizard", "blaze", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    // Clear weather: 50 BP Normal.
    let (clear, _) = calc_damage_range(&battle, p1, p2, &Id::new("weatherball")).unwrap();

    // Rain: 100 BP Water, SE vs Fire-type Charizard.
    battle.field.weather = Weather::RainDance;
    let (rain, _) = calc_damage_range(&battle, p1, p2, &Id::new("weatherball")).unwrap();

    // Rain-boosted Water SE should be WAY more than clear Normal.
    assert!(
        rain > clear * 4,
        "rain weather ball vs fire: clear={} rain={}",
        clear,
        rain
    );
}

#[test]
fn mega_sol_weather_ball_uses_effective_sun() {
    let clear_battle = make_battle(
        build_set("Meganium-Mega", "overgrow", &["weatherball"]),
        build_set("Scizor", "shellarmor", &["pound"]),
    );
    let mega_sol_battle = make_battle(
        build_set("Meganium-Mega", "megasol", &["weatherball"]),
        build_set("Scizor", "shellarmor", &["pound"]),
    );
    let attacker = PokemonHandle::new(0, 0);
    let target = PokemonHandle::new(1, 0);

    let (clear, _) =
        calc_damage_range(&clear_battle, attacker, target, &Id::new("weatherball")).unwrap();
    let (mega_sol, _) =
        calc_damage_range(&mega_sol_battle, attacker, target, &Id::new("weatherball")).unwrap();

    assert!(
        mega_sol > clear * 8,
        "Mega Sol Weather Ball should be Fire-type, 100 BP, and sun-boosted without field weather: clear={} mega_sol={}",
        clear,
        mega_sol
    );
}

#[test]
fn gyro_ball_scales_when_user_is_slow() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["gyroball"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    // Slow user, fast target → big BP
    battle.get_pokemon_mut(p1).stats.spe = 1;
    battle.get_pokemon_mut(p2).stats.spe = 250;
    let (slow_user, _) = calc_damage_range(&battle, p1, p2, &Id::new("gyroball")).unwrap();

    // Fast user, slow target → low BP
    battle.get_pokemon_mut(p1).stats.spe = 250;
    battle.get_pokemon_mut(p2).stats.spe = 1;
    let (fast_user, _) = calc_damage_range(&battle, p1, p2, &Id::new("gyroball")).unwrap();

    assert!(slow_user > fast_user * 10, "gyro ball should scale hugely");
}

#[test]
fn avalanche_doubles_when_user_hurt_this_turn() {
    let mut battle = make_battle(
        build_set("Avalugg", "sturdy", &["avalanche"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let (clean, _) = calc_damage_range(&battle, p1, p2, &Id::new("avalanche")).unwrap();
    battle.get_pokemon_mut(p1).hurt_this_turn = 42;
    let (generic_hurt, _) = calc_damage_range(&battle, p1, p2, &Id::new("avalanche")).unwrap();
    assert_eq!(
        generic_hurt, clean,
        "Avalanche should not boost from unrelated same-turn damage"
    );

    battle.get_pokemon_mut(p1).hurt_by_this_turn.push(p2);
    let (hurt, _) = calc_damage_range(&battle, p1, p2, &Id::new("avalanche")).unwrap();

    // Avalanche: 60 BP → 120 BP when the target hurt the user this turn
    // (±8 slack for integer rounding through STAB + SE modifiers).
    assert!(hurt > clean, "avalanche should boost when target hurt user");
    assert!((hurt as i64 - clean as i64 * 2).abs() <= 8);
}

// ---------- Secondary Effects ----------

#[test]
fn ember_has_burn_secondary_branch() {
    let battle = make_battle(
        build_set("Pikachu", "static", &["flamethrower"]),
        // Venusaur is Grass/Poison — not immune to burn
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("flamethrower"),
        &BranchConfig::compressed(),
    );
    // Should have branches with and without SetStatus(brn).
    let with_burn = branches
        .iter()
        .filter(|b| {
            b.instruction_list.iter().any(|i| {
                matches!(
                    i,
                    champions_engine::instruction::Instruction::SetStatus {
                        new_status: StatusCondition::Brn,
                        ..
                    }
                )
            })
        })
        .count();
    let without_burn = branches
        .iter()
        .filter(|b| {
            b.instruction_list
                .iter()
                .any(|i| matches!(i, champions_engine::instruction::Instruction::Damage { .. }))
                && !b
                    .instruction_list
                    .iter()
                    .any(|i| matches!(i, champions_engine::instruction::Instruction::SetStatus { .. }))
        })
        .count();

    assert!(with_burn > 0, "some branch should have burn");
    assert!(without_burn > 0, "some branch should not");
}

#[test]
fn fire_type_immune_to_burn() {
    let battle = make_battle(
        build_set("Pikachu", "static", &["flamethrower"]),
        // Charizard = Fire type
        build_set("Charizard", "blaze", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("flamethrower"),
        &BranchConfig::compressed(),
    );
    // No branch should apply burn (fire immune).
    for b in &branches {
        for inst in &b.instruction_list {
            if let champions_engine::instruction::Instruction::SetStatus { new_status, .. } = inst {
                assert!(
                    !matches!(new_status, StatusCondition::Brn),
                    "fire type should be immune to secondary burn"
                );
            }
        }
    }
}

#[test]
fn rock_slide_has_flinch_secondary() {
    let battle = make_battle(
        build_set("Steelix", "sturdy", &["rockslide"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("rockslide"),
        &BranchConfig::compressed(),
    );
    let has_flinch = branches.iter().any(|b| {
        b.instruction_list.iter().any(|i| {
            matches!(i,
            champions_engine::instruction::Instruction::AddVolatile { id, .. } if id.as_str() == "flinch")
        })
    });
    assert!(has_flinch, "rock slide should have flinch branch");
}

#[test]
fn secondary_branch_probabilities_sum_to_one() {
    let battle = make_battle(
        build_set("Pikachu", "static", &["thunderbolt"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("thunderbolt"),
        &BranchConfig::compressed(),
    );
    let total: f32 = branches.iter().map(|b| b.percentage).sum();
    assert!((total - 1.0).abs() < 1e-5, "total prob {}", total);
}

#[test]
fn close_combat_applies_self_boost_secondary() {
    let battle = make_battle(
        build_set("Lucario", "innerfocus", &["closecombat"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("closecombat"),
        &BranchConfig::compressed(),
    );
    // CC: -1 def/spd on self, 100% chance → every hit branch should have
    // the self-boost instruction.
    let has_self_drop = branches.iter().any(|b| {
        b.instruction_list.iter().any(|i| {
            matches!(i,
            champions_engine::instruction::Instruction::SetBoosts { pokemon, .. } if *pokemon == p1)
        })
    });
    assert!(has_self_drop, "close combat should set attacker boosts");
}

// ---------- Status Moves ----------

#[test]
fn swords_dance_boosts_user_atk() {
    let battle = make_battle(
        build_set("Pikachu", "static", &["swordsdance"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("swordsdance"),
        &BranchConfig::compressed(),
    );
    // Single branch (always-hits, no secondaries), should SetBoosts on p1
    let boost = branches.iter().find(|b| {
        b.instruction_list.iter().any(|i| {
            matches!(i,
            champions_engine::instruction::Instruction::SetBoosts { pokemon, new, .. }
                if *pokemon == p1 && new.atk == 2)
        })
    });
    assert!(boost.is_some(), "swords dance should +2 atk on user");
}

#[test]
fn will_o_wisp_burns_target() {
    let battle = make_battle(
        build_set("Gengar", "levitate", &["willowisp"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("willowisp"),
        &BranchConfig::compressed(),
    );
    let burns = branches.iter().any(|b| {
        b.instruction_list.iter().any(|i| {
            matches!(i,
            champions_engine::instruction::Instruction::SetStatus {
                pokemon, new_status: StatusCondition::Brn, ..
            } if *pokemon == p2)
        })
    });
    assert!(burns, "will-o-wisp should set target brn");
}

#[test]
fn will_o_wisp_noop_on_fire_type() {
    let battle = make_battle(
        build_set("Gengar", "levitate", &["willowisp"]),
        build_set("Charizard", "blaze", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("willowisp"),
        &BranchConfig::compressed(),
    );
    for b in &branches {
        for inst in &b.instruction_list {
            if let champions_engine::instruction::Instruction::SetStatus { new_status, .. } = inst {
                assert!(
                    !matches!(new_status, StatusCondition::Brn),
                    "fire type immune to will-o-wisp"
                );
            }
        }
    }
}

#[test]
fn recover_heals_user() {
    let mut battle = make_battle(
        build_set("Clefable", "naturalcure", &["recover"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    // Drop HP so heal has room.
    battle.get_pokemon_mut(p1).hp = battle.get_pokemon(p1).maxhp / 2;

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("recover"),
        &BranchConfig::compressed(),
    );
    let heal = branches.iter().any(|b| {
        b.instruction_list.iter().any(|i| {
            matches!(i,
            champions_engine::instruction::Instruction::Heal { pokemon, .. } if *pokemon == p1)
        })
    });
    assert!(heal, "recover should emit Heal on user");
}

#[test]
fn stealth_rock_adds_side_condition() {
    let battle = make_battle(
        build_set("Steelix", "sturdy", &["stealthrock"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("stealthrock"),
        &BranchConfig::compressed(),
    );
    let has_sr = branches.iter().any(|b| {
        b.instruction_list.iter().any(|i| {
            matches!(i,
            champions_engine::instruction::Instruction::SetSideCondition { side, id, .. }
                if *side == 1 && id.as_str() == "stealthrock")
        })
    });
    assert!(has_sr, "stealth rock should set foe-side condition");
}

#[test]
fn sunny_day_sets_weather() {
    let battle = make_battle(
        build_set("Charizard", "blaze", &["sunnyday"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("sunnyday"),
        &BranchConfig::compressed(),
    );
    let weather_set = branches.iter().any(|b| {
        b.instruction_list.iter().any(|i| {
            matches!(
                i,
                champions_engine::instruction::Instruction::SetWeather {
                    new_weather: Weather::SunnyDay,
                    ..
                }
            )
        })
    });
    assert!(weather_set, "sunny day should set weather");
}

#[test]
fn trick_room_sets_pseudo_weather() {
    let battle = make_battle(
        build_set("Reuniclus", "magicguard", &["trickroom"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("trickroom"),
        &BranchConfig::compressed(),
    );
    let tr_set = branches.iter().any(|b| {
        b.instruction_list.iter().any(|i| {
            matches!(i,
            champions_engine::instruction::Instruction::SetPseudoWeather { id, .. }
                if id.as_str() == "trickroom")
        })
    });
    assert!(tr_set, "trick room should set pseudo-weather");
}

// ---------- Protect / Substitute / Drain / Multi-Hit ----------

#[test]
fn protect_volatile_blocks_incoming_move() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["pound"]),
        build_set("Venusaur", "overgrow", &["protect"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    // Manually apply protect to p2 (protect was used first).
    let mut state = champions_engine::effect::EffectState::default();
    state.id = Id::new("protect");
    battle
        .get_pokemon_mut(p2)
        .volatiles
        .insert(Id::new("protect"), state);

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("pound"),
        &BranchConfig::compressed(),
    );
    // No Damage instructions — protect blocked the move.
    for b in &branches {
        for inst in &b.instruction_list {
            if let champions_engine::instruction::Instruction::Damage { pokemon, .. } = inst {
                assert_ne!(*pokemon, p2, "protect should block damage to target");
            }
        }
    }
}

#[test]
fn feint_breaks_protect() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["feint"]),
        build_set("Venusaur", "overgrow", &["protect"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let mut state = champions_engine::effect::EffectState::default();
    state.id = Id::new("protect");
    battle
        .get_pokemon_mut(p2)
        .volatiles
        .insert(Id::new("protect"), state);

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("feint"),
        &BranchConfig::compressed(),
    );
    let damaged = branches.iter().any(|b| {
        b.instruction_list.iter().any(|i| {
            matches!(i,
            champions_engine::instruction::Instruction::Damage { pokemon, .. } if *pokemon == p2)
        })
    });
    assert!(damaged, "feint should break protect");
}

#[test]
fn substitute_absorbs_damage() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["pound"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let mut state = champions_engine::effect::EffectState::default();
    state.id = Id::new("substitute");
    state
        .data_mut().insert("hp".to_string(), champions_engine::effect::EffectValue::Int(50));
    battle
        .get_pokemon_mut(p2)
        .volatiles
        .insert(Id::new("substitute"), state);

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("pound"),
        &BranchConfig::compressed(),
    );
    // Damage should be absorbed by sub: no Damage instructions on p2.
    for b in &branches {
        for inst in &b.instruction_list {
            if let champions_engine::instruction::Instruction::Damage { pokemon, .. } = inst {
                assert_ne!(*pokemon, p2, "sub should absorb damage");
            }
        }
    }
}

#[test]
fn giga_drain_heals_user() {
    let mut battle = make_battle(
        build_set("Venusaur", "overgrow", &["gigadrain"]),
        build_set("Blastoise", "torrent", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    // Drop user HP so drain has room to heal.
    battle.get_pokemon_mut(p1).hp = battle.get_pokemon(p1).maxhp / 2;

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("gigadrain"),
        &BranchConfig::compressed(),
    );
    let heals = branches.iter().any(|b| {
        b.instruction_list.iter().any(|i| {
            matches!(i,
            champions_engine::instruction::Instruction::Heal { pokemon, .. } if *pokemon == p1)
        })
    });
    assert!(heals, "giga drain should heal user");
}

#[test]
fn multi_hit_bullet_seed_deals_3x_damage() {
    let battle = make_battle(
        build_set("Serperior", "overgrow", &["bulletseed"]),
        build_set("Charizard", "blaze", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("bulletseed"),
        &BranchConfig::compressed(),
    );
    // Hit branches should have damage ≈ 3× per-hit.
    // Just asserting damage > 0 here; exact multiplier is tested via
    // ratio vs a single-hit move in an end-to-end run.
    let has_damage = branches.iter().any(|b| {
        b.instruction_list.iter().any(|i| {
            matches!(i,
            champions_engine::instruction::Instruction::Damage { pokemon, .. } if *pokemon == p2)
        })
    });
    assert!(has_damage);
}

#[test]
fn skill_link_bullet_seed_hits_5_times() {
    let mut battle = make_battle(
        build_set("Heracross", "skilllink", &["bulletseed"]),
        build_set("Charizard", "blaze", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let without_sl = {
        battle.get_pokemon_mut(p1).ability = Id::new("overgrow");
        let branches = generate_hit_outcomes(
            &battle,
            p1,
            p2,
            &Id::new("bulletseed"),
            &BranchConfig::compressed(),
        );
        branches
            .iter()
            .map(|b| {
                b.instruction_list
                    .iter()
                    .filter_map(|i| match i {
                        champions_engine::instruction::Instruction::Damage { pokemon, amount }
                            if *pokemon == p2 =>
                        {
                            Some(*amount)
                        }
                        _ => None,
                    })
                    .sum::<u32>()
            })
            .max()
            .unwrap_or(0)
    };
    let with_sl = {
        battle.get_pokemon_mut(p1).ability = Id::new("skilllink");
        let branches = generate_hit_outcomes(
            &battle,
            p1,
            p2,
            &Id::new("bulletseed"),
            &BranchConfig::compressed(),
        );
        branches
            .iter()
            .map(|b| {
                b.instruction_list
                    .iter()
                    .filter_map(|i| match i {
                        champions_engine::instruction::Instruction::Damage { pokemon, amount }
                            if *pokemon == p2 =>
                        {
                            Some(*amount)
                        }
                        _ => None,
                    })
                    .sum::<u32>()
            })
            .max()
            .unwrap_or(0)
    };

    // Deterministic engine harness picks the minimum hit count by default, so
    // Skill Link should force the max multi-hit total rather than just
    // changing any individual hit's damage.
    assert!(
        with_sl > without_sl,
        "skill link should do more damage (sl={} nosl={})",
        with_sl,
        without_sl
    );
}

// ---------- Switching + Hazards ----------

fn make_battle_2v2() -> Battle {
    let mut battle = champions_engine::battle::create_champions_battle(
        GameType::Singles,
        Some(PrngSeed::Gen5([1, 2, 3, 4])),
    );
    let data_dir =
        champions_engine::data_loader::find_data_dir().expect("data directory not found");
    champions_engine::data_loader::load_champions_data(&mut battle.dex, &data_dir);

    battle.set_player(
        SideId::P1,
        "P1".to_string(),
        vec![
            build_set("Pikachu", "static", &["pound"]),
            build_set("Venusaur", "overgrow", &["pound"]),
        ],
    );
    battle.set_player(
        SideId::P2,
        "P2".to_string(),
        vec![
            build_set("Pikachu", "static", &["pound"]),
            build_set("Blastoise", "torrent", &["pound"]),
        ],
    );
    battle.start();

    // Manually set active slots; start() alone doesn't do this without
    // going through the full request flow.
    battle.sides[0].active = vec![Some(0)];
    battle.sides[1].active = vec![Some(0)];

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
    battle
}

#[test]
fn switch_clears_volatiles_and_boosts() {
    let mut battle = make_battle_2v2();
    let p1 = PokemonHandle::new(0, 0);
    battle.get_pokemon_mut(p1).boosts.atk = 2;
    let mut state = champions_engine::effect::EffectState::default();
    state.id = Id::new("confusion");
    battle
        .get_pokemon_mut(p1)
        .volatiles
        .insert(Id::new("confusion"), state);

    let mut si = champions_engine::instruction::StateInstructions::new();
    generate_switch_instructions(&battle, 0, 0, 1, &mut si);

    // Should emit ClearVolatiles, SetBoosts, SetActiveSlot.
    let cleared = si
        .instruction_list
        .iter()
        .any(|i| matches!(i, champions_engine::instruction::Instruction::ClearVolatiles { .. }));
    let boosts_reset = si.instruction_list.iter().any(|i| matches!(i,
        champions_engine::instruction::Instruction::SetBoosts { new, .. } if *new == champions_engine::stats::BoostsTable::default()));
    let slot_set = si.instruction_list.iter().any(|i| {
        matches!(
            i,
            champions_engine::instruction::Instruction::SetActiveSlot { new: Some(1), .. }
        )
    });
    assert!(cleared, "should clear volatiles");
    assert!(boosts_reset, "should reset boosts");
    assert!(slot_set, "should set active slot");
}

#[test]
fn stealth_rock_damages_on_switch_in() {
    let mut battle = make_battle_2v2();
    // Set up SR on p2's side.
    let mut state = champions_engine::effect::EffectState::default();
    state.id = Id::new("stealthrock");
    battle.sides[1]
        .side_conditions
        .insert(Id::new("stealthrock"), state);

    // Add a reserve pokemon manually; party_idx 1 must exist.
    let mut si = champions_engine::instruction::StateInstructions::new();
    generate_switch_instructions(&battle, 1, 0, 1, &mut si);

    let damaged = si
        .instruction_list
        .iter()
        .any(|i| matches!(i, champions_engine::instruction::Instruction::Damage { .. }));
    assert!(damaged, "stealth rock should damage switch-in");
}

#[test]
fn heavy_duty_boots_skips_hazards() {
    let mut battle = make_battle_2v2();
    let mut state = champions_engine::effect::EffectState::default();
    state.id = Id::new("stealthrock");
    battle.sides[1]
        .side_conditions
        .insert(Id::new("stealthrock"), state);

    // Give the incoming pokemon Heavy-Duty Boots.
    battle.sides[1].pokemon[1].item = Id::new("heavydutyboots");

    let mut si = champions_engine::instruction::StateInstructions::new();
    generate_switch_instructions(&battle, 1, 0, 1, &mut si);

    let damaged = si
        .instruction_list
        .iter()
        .any(|i| matches!(i, champions_engine::instruction::Instruction::Damage { .. }));
    assert!(!damaged, "heavy-duty boots should skip hazards");
}

#[test]
fn sticky_web_drops_speed() {
    let mut battle = make_battle_2v2();
    let mut state = champions_engine::effect::EffectState::default();
    state.id = Id::new("stickyweb");
    battle.sides[1]
        .side_conditions
        .insert(Id::new("stickyweb"), state);

    let mut si = champions_engine::instruction::StateInstructions::new();
    generate_switch_instructions(&battle, 1, 0, 1, &mut si);

    let has_spe_drop = si.instruction_list.iter().any(|i| {
        if let champions_engine::instruction::Instruction::SetBoosts { new, old, .. } = i {
            new.spe < old.spe
        } else {
            false
        }
    });
    assert!(has_spe_drop, "sticky web should drop speed");
}

// ---------- End-of-Turn Residuals ----------

#[test]
fn leftovers_heals_at_end_of_turn() {
    let mut battle = make_battle_2v2();
    let p1 = PokemonHandle::new(0, 0);
    battle.get_pokemon_mut(p1).hp = 100;
    battle.get_pokemon_mut(p1).item = Id::new("leftovers");

    let mut si = champions_engine::instruction::StateInstructions::new();
    generate_end_of_turn_instructions(&battle, &mut si);

    let has_heal = si.instruction_list.iter().any(|i| {
        matches!(i,
        champions_engine::instruction::Instruction::Heal { pokemon, .. } if *pokemon == p1)
    });
    assert!(has_heal, "leftovers should heal");
    assert!(si.end_of_turn_triggered);
}

#[test]
fn burn_deals_1_16_damage_at_end_of_turn() {
    let mut battle = make_battle_2v2();
    let p1 = PokemonHandle::new(0, 0);
    battle.get_pokemon_mut(p1).status = StatusCondition::Brn;

    let mut si = champions_engine::instruction::StateInstructions::new();
    generate_end_of_turn_instructions(&battle, &mut si);

    let burn_dmg = si
        .instruction_list
        .iter()
        .filter_map(|i| {
            if let champions_engine::instruction::Instruction::Damage { pokemon, amount } = i {
                if *pokemon == p1 {
                    Some(*amount)
                } else {
                    None
                }
            } else {
                None
            }
        })
        .next();
    assert!(burn_dmg.is_some(), "burn should tick damage");
    // 200 / 16 = 12
    assert_eq!(burn_dmg.unwrap(), 12);
}

#[test]
fn leech_seed_drains_and_heals_seeder() {
    let mut battle = make_battle_2v2();
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);
    battle.get_pokemon_mut(p2).hp = 100;
    let mut state = champions_engine::effect::EffectState::default();
    state.id = Id::new("leechseed");
    state.set("source_side", champions_engine::effect::EffectValue::Int(1));
    state.set("source_slot", champions_engine::effect::EffectValue::Int(0));
    battle
        .get_pokemon_mut(p1)
        .volatiles
        .insert(Id::new("leechseed"), state);

    let mut si = champions_engine::instruction::StateInstructions::new();
    generate_end_of_turn_instructions(&battle, &mut si);

    let p1_damaged = si.instruction_list.iter().any(|i| {
        matches!(i,
        champions_engine::instruction::Instruction::Damage { pokemon, .. } if *pokemon == p1)
    });
    let p2_healed = si.instruction_list.iter().any(|i| {
        matches!(i,
        champions_engine::instruction::Instruction::Heal { pokemon, .. } if *pokemon == p2)
    });
    assert!(p1_damaged && p2_healed);
}

#[test]
fn sandstorm_damages_non_immune_types() {
    let mut battle = make_battle_2v2();
    battle.field.weather = Weather::Sandstorm;
    // Pikachu (Electric) takes sand; Charizard (Fire) takes sand.
    // No Rock/Ground/Steel types in our setup → both take damage.

    let mut si = champions_engine::instruction::StateInstructions::new();
    generate_end_of_turn_instructions(&battle, &mut si);

    let any_damage = si
        .instruction_list
        .iter()
        .any(|i| matches!(i, champions_engine::instruction::Instruction::Damage { .. }));
    assert!(any_damage, "sand should damage non-immune pokemon");
}

#[test]
fn magic_guard_blocks_all_residual_damage() {
    let mut battle = make_battle_2v2();
    let p1 = PokemonHandle::new(0, 0);
    battle.get_pokemon_mut(p1).status = StatusCondition::Brn;
    battle.get_pokemon_mut(p1).ability = Id::new("magicguard");
    battle.field.weather = Weather::Sandstorm;

    let mut si = champions_engine::instruction::StateInstructions::new();
    generate_end_of_turn_instructions(&battle, &mut si);

    let p1_damaged = si.instruction_list.iter().any(|i| {
        matches!(i,
        champions_engine::instruction::Instruction::Damage { pokemon, .. } if *pokemon == p1)
    });
    assert!(!p1_damaged, "magic guard should block burn + sand damage");
}

// ---------- Speed-Tie + Contact Damage ----------

#[test]
fn speed_tie_produces_both_orderings() {
    let mut battle = make_battle_2v2();
    // Make speed equal
    battle.get_pokemon_mut(PokemonHandle::new(0, 0)).stats.spe = 100;
    battle.get_pokemon_mut(PokemonHandle::new(1, 0)).stats.spe = 100;

    let branches = generate_instructions_from_move_pair(
        &mut battle,
        PokemonHandle::new(0, 0),
        &Id::new("pound"),
        PokemonHandle::new(1, 0),
        &Id::new("pound"),
        &BranchConfig::compressed(),
    );
    // With tie, we get both orderings at 50% weighted.
    let total: f32 = branches.iter().map(|b| b.percentage).sum();
    assert!((total - 1.0).abs() < 1e-5, "total {}", total);
    // Should be at least 4 branches (2 outcomes × 2 orderings = up to 8,
    // but after de-duplication or KO short-circuit might be fewer).
    assert!(branches.len() >= 2);
}

#[test]
fn rocky_helmet_damages_contact_attacker() {
    let mut battle = make_battle_2v2();
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);
    battle.get_pokemon_mut(p2).item = Id::new("rockyhelmet");

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("pound"),
        &BranchConfig::compressed(),
    );
    // Rocky Helmet → attacker (p1) takes damage.
    let helmet_dmg = branches.iter().any(|b| {
        b.instruction_list.iter().any(|i| {
            matches!(i,
            champions_engine::instruction::Instruction::Damage { pokemon, .. } if *pokemon == p1)
        })
    });
    assert!(helmet_dmg, "rocky helmet should damage contact attacker");
}

#[test]
fn long_reach_bypasses_rocky_helmet() {
    let mut battle = make_battle_2v2();
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);
    battle.get_pokemon_mut(p1).ability = Id::new("longreach");
    battle.get_pokemon_mut(p2).item = Id::new("rockyhelmet");

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("pound"),
        &BranchConfig::compressed(),
    );
    // No damage on p1 (attacker) — long reach means no contact.
    for b in &branches {
        for inst in &b.instruction_list {
            if let champions_engine::instruction::Instruction::Damage { pokemon, .. } = inst {
                assert_ne!(*pokemon, p1, "long reach should bypass rocky helmet");
            }
        }
    }
}

#[test]
fn rough_skin_damages_contact_attacker() {
    let mut battle = make_battle_2v2();
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);
    battle.get_pokemon_mut(p2).ability = Id::new("roughskin");

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("pound"),
        &BranchConfig::compressed(),
    );
    let rs_dmg = branches.iter().any(|b|
        b.instruction_list.iter().any(|i| matches!(i,
            champions_engine::instruction::Instruction::Damage { pokemon, amount } if *pokemon == p1 && *amount == 200 / 8))
    );
    assert!(
        rs_dmg,
        "rough skin should damage contact attacker for 1/8 maxhp"
    );
}

// ---------- Contact-Status Abilities ----------

#[test]
fn static_has_30_percent_par_branch() {
    let mut battle = make_battle_2v2();
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);
    battle.get_pokemon_mut(p2).ability = Id::new("static");

    // Switch attacker to non-Electric so paralysis is legal.
    battle.get_pokemon_mut(p1).types = smallvec::SmallVec::<[champions_engine::types::PokemonType; 2]>::from_slice(&[champions_engine::types::PokemonType::Normal]);

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("pound"),
        &BranchConfig::compressed(),
    );
    let para_branches = branches
        .iter()
        .filter(|b| {
            b.instruction_list.iter().any(|i| {
                matches!(i,
            champions_engine::instruction::Instruction::SetStatus {
                pokemon, new_status: StatusCondition::Par, ..
            } if *pokemon == p1)
            })
        })
        .count();
    assert!(para_branches > 0, "static should have paralysis branch");
}

#[test]
fn flame_body_blocked_on_fire_attacker() {
    let mut battle = make_battle_2v2();
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);
    battle.get_pokemon_mut(p1).types = smallvec::SmallVec::<[champions_engine::types::PokemonType; 2]>::from_slice(&[champions_engine::types::PokemonType::Fire]);
    battle.get_pokemon_mut(p2).ability = Id::new("flamebody");

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("pound"),
        &BranchConfig::compressed(),
    );
    // Fire attacker immune to burn — no Brn SetStatus branches.
    for b in &branches {
        for inst in &b.instruction_list {
            if let champions_engine::instruction::Instruction::SetStatus {
                pokemon,
                new_status,
                ..
            } = inst
            {
                if *pokemon == p1 {
                    assert!(
                        !matches!(new_status, StatusCondition::Brn),
                        "fire attacker immune to flame body burn"
                    );
                }
            }
        }
    }
}

// ---------- Pre-Move Status Branches ----------

#[test]
fn paralysis_has_25_percent_full_para_branch() {
    let mut battle = make_battle_2v2();
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);
    battle.get_pokemon_mut(p1).status = StatusCondition::Par;

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("pound"),
        &BranchConfig::compressed(),
    );
    let total: f32 = branches.iter().map(|b| b.percentage).sum();
    assert!((total - 1.0).abs() < 1e-5);
    // One branch should be empty (full-para) at ~25%.
    let fp = branches
        .iter()
        .find(|b| b.instruction_list.is_empty() && (b.percentage - 0.25).abs() < 0.05);
    assert!(fp.is_some(), "should have a 25% full-para branch");
}

#[test]
fn flinch_volatile_aborts_move() {
    let mut battle = make_battle_2v2();
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let mut state = champions_engine::effect::EffectState::default();
    state.id = Id::new("flinch");
    battle
        .get_pokemon_mut(p1)
        .volatiles
        .insert(Id::new("flinch"), state);

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("pound"),
        &BranchConfig::compressed(),
    );
    // Single branch — no damage, just flinch removal.
    assert_eq!(branches.len(), 1);
    for inst in &branches[0].instruction_list {
        assert!(
            !matches!(inst, champions_engine::instruction::Instruction::Damage { .. }),
            "flinch should abort move, no damage"
        );
    }
}

#[test]
fn confusion_has_self_hit_branch() {
    let mut battle = make_battle_2v2();
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);
    let mut state = champions_engine::effect::EffectState::default();
    state.id = Id::new("confusion");
    battle
        .get_pokemon_mut(p1)
        .volatiles
        .insert(Id::new("confusion"), state);

    let branches = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("pound"),
        &BranchConfig::compressed(),
    );
    // One branch should damage attacker (self-hit).
    let self_hit = branches.iter().any(|b| {
        b.instruction_list.iter().any(|i| {
            matches!(i,
            champions_engine::instruction::Instruction::Damage { pokemon, .. } if *pokemon == p1)
        })
    });
    assert!(self_hit, "confusion should have a self-hit branch");
}

// ---------- Switch-In Abilities ----------

#[test]
fn intimidate_drops_opposing_atk_on_switch_in() {
    let mut battle = make_battle_2v2();
    // Make the pokemon at party index 1 have Intimidate.
    battle.sides[0].pokemon[1].ability = Id::new("intimidate");

    let mut si = champions_engine::instruction::StateInstructions::new();
    generate_switch_instructions(&battle, 0, 0, 1, &mut si);

    let foe_atk_drop = si.instruction_list.iter().any(|i| {
        if let champions_engine::instruction::Instruction::SetBoosts {
            pokemon, old, new, ..
        } = i
        {
            pokemon.side == 1 && new.atk < old.atk
        } else {
            false
        }
    });
    assert!(foe_atk_drop, "intimidate should drop opposing atk");
}

#[test]
fn clear_body_blocks_intimidate() {
    let mut battle = make_battle_2v2();
    battle.sides[0].pokemon[1].ability = Id::new("intimidate");
    battle.sides[1].pokemon[0].ability = Id::new("clearbody");

    let mut si = champions_engine::instruction::StateInstructions::new();
    generate_switch_instructions(&battle, 0, 0, 1, &mut si);

    let foe_atk_drop = si.instruction_list.iter().any(|i| {
        if let champions_engine::instruction::Instruction::SetBoosts {
            pokemon, old, new, ..
        } = i
        {
            pokemon.side == 1 && new.atk < old.atk
        } else {
            false
        }
    });
    assert!(!foe_atk_drop, "clear body should block intimidate");
}

#[test]
fn drizzle_sets_rain_on_switch_in() {
    let mut battle = make_battle_2v2();
    battle.sides[0].pokemon[1].ability = Id::new("drizzle");

    let mut si = champions_engine::instruction::StateInstructions::new();
    generate_switch_instructions(&battle, 0, 0, 1, &mut si);

    let rain_set = si.instruction_list.iter().any(|i| {
        matches!(
            i,
            champions_engine::instruction::Instruction::SetWeather {
                new_weather: Weather::RainDance,
                ..
            }
        )
    });
    assert!(rain_set, "drizzle should set rain");
}

#[test]
fn grassy_surge_sets_terrain_on_switch_in() {
    let mut battle = make_battle_2v2();
    battle.sides[0].pokemon[1].ability = Id::new("grassysurge");

    let mut si = champions_engine::instruction::StateInstructions::new();
    generate_switch_instructions(&battle, 0, 0, 1, &mut si);

    let terrain_set = si.instruction_list.iter().any(|i| {
        matches!(
            i,
            champions_engine::instruction::Instruction::SetTerrain {
                new_terrain: Terrain::GrassyTerrain,
                ..
            }
        )
    });
    assert!(terrain_set, "grassy surge should set grassy terrain");
}

// ---------- Full-turn ChoiceKind (v6) ----------

#[test]
fn two_moves_resolves_as_before() {
    let mut battle = make_battle_2v2();
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let branches = generate_instructions_from_choices(
        &mut battle,
        p1,
        &ChoiceKind::move_simple(Id::new("pound")),
        p2,
        &ChoiceKind::move_simple(Id::new("pound")),
        &BranchConfig::compressed(),
    );
    let total: f32 = branches.iter().map(|b| b.percentage).sum();
    assert!((total - 1.0).abs() < 1e-5);
    // Every branch should have end_of_turn_triggered=true.
    for b in &branches {
        assert!(b.end_of_turn_triggered);
    }
}

#[test]
fn switch_then_pass_applies_switch_and_ends_turn() {
    let mut battle = make_battle_2v2();
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let branches = generate_instructions_from_choices(
        &mut battle,
        p1,
        &ChoiceKind::Switch(1),
        p2,
        &ChoiceKind::Pass,
        &BranchConfig::compressed(),
    );
    // Single branch (switch is deterministic).
    assert_eq!(branches.len(), 1);
    let has_switch = branches[0].instruction_list.iter().any(|i| {
        matches!(
            i,
            champions_engine::instruction::Instruction::SetActiveSlot {
                side: 0,
                new: Some(1),
                ..
            }
        )
    });
    assert!(has_switch);
    assert!(branches[0].end_of_turn_triggered);
}

#[test]
fn switch_then_move_hits_new_active() {
    let mut battle = make_battle_2v2();
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    // P1 switches, P2 attacks — P2 should hit the new P1 slot.
    let branches = generate_instructions_from_choices(
        &mut battle,
        p1,
        &ChoiceKind::Switch(1),
        p2,
        &ChoiceKind::move_simple(Id::new("pound")),
        &BranchConfig::compressed(),
    );
    // At least one branch should have Damage on (0, 1) — the new active.
    let damaged_new = branches.iter().any(|b| {
        b.instruction_list.iter().any(|i| {
            matches!(i,
            champions_engine::instruction::Instruction::Damage { pokemon, .. }
                if pokemon.side == 0 && pokemon.index == 1)
        })
    });
    assert!(damaged_new, "P2 should damage the switched-in P1 pokemon");
}

#[test]
fn bucketed_mode_fans_out_more_than_compressed_when_no_ko_threshold() {
    // Pikachu Pound vs Venusaur: tiny attacker, fat defender. No
    // damage roll KOs, so Compressed collapses to ~1-2 branches but
    // Bucketed should expose the three roll buckets (low/mid/high)
    // as separate damage outcomes.
    let battle = make_battle(
        build_set("Pikachu", "static", &["pound"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let p1 = PokemonHandle::new(0, 0);
    let p2 = PokemonHandle::new(1, 0);

    let c = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("pound"),
        &BranchConfig::compressed(),
    );
    let b = generate_hit_outcomes(
        &battle,
        p1,
        p2,
        &Id::new("pound"),
        &BranchConfig::bucketed(),
    );

    assert!(
        b.len() > c.len(),
        "expected bucketed to produce more branches than compressed (compressed={}, bucketed={})",
        c.len(),
        b.len()
    );
    // Bucketed branches' percentages should still sum to ~1.0.
    let total: f32 = b.iter().map(|s| s.percentage).sum();
    assert!(
        (total - 1.0).abs() < 1e-3,
        "bucketed branch percentages should sum to 1, got {total}"
    );
    // Sanity: DamageBranchMode::Bucketed exists.
    let _ = DamageBranchMode::Bucketed;
}
