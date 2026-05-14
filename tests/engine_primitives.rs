use champions_engine::battle::Battle;
use champions_engine::battle_actions::is_grounded_public;
use champions_engine::effect::EffectState;
use champions_engine::engine::{
    calc_damage_range, effective_priority, generate_damage_outcomes, generate_hit_outcomes,
    generate_instructions_from_choices, generate_instructions_from_doubles_choices,
    generate_instructions_from_move_pair, generate_multi_target_hit_outcomes, redirect_target,
    resolve_targets, BranchConfig, ChoiceKind,
};
use champions_engine::id::Id;
use champions_engine::instruction::Instruction;
use champions_engine::pokemon::PokemonHandle;
use champions_engine::pokemon_set::PokemonSet;
use champions_engine::prng::PrngSeed;
use champions_engine::stats::{Nature, StatsTable};
use champions_engine::types::{GameType, Gender, MoveTarget, SideId, StatusCondition, Terrain};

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

fn make_battle(attacker: PokemonSet, defender: PokemonSet) -> Battle {
    let mut battle = champions_engine::battle::create_champions_battle(
        GameType::Singles,
        Some(PrngSeed::Gen5([1, 2, 3, 4])),
    );
    let data_dir =
        champions_engine::data_loader::find_data_dir().expect("data directory not found");
    champions_engine::data_loader::load_champions_data(&mut battle.dex, &data_dir);

    battle.set_player(SideId::P1, "P1".to_string(), vec![attacker]);
    battle.set_player(SideId::P2, "P2".to_string(), vec![defender]);
    battle.start();
    battle.sides[0].active = vec![Some(0)];
    battle.sides[1].active = vec![Some(0)];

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

fn make_doubles_battle(p1_team: Vec<PokemonSet>, p2_team: Vec<PokemonSet>) -> Battle {
    let mut battle = champions_engine::battle::create_champions_battle(
        GameType::Doubles,
        Some(PrngSeed::Gen5([1, 2, 3, 4])),
    );
    let data_dir =
        champions_engine::data_loader::find_data_dir().expect("data directory not found");
    champions_engine::data_loader::load_champions_data(&mut battle.dex, &data_dir);

    battle.set_player(SideId::P1, "P1".to_string(), p1_team);
    battle.set_player(SideId::P2, "P2".to_string(), p2_team);
    battle.start();
    battle.sides[0].active = vec![Some(0), Some(1)];
    battle.sides[1].active = vec![Some(0), Some(1)];
    battle.sides[0].pokemon[0].is_active = true;
    battle.sides[0].pokemon[1].is_active = true;
    battle.sides[1].pokemon[0].is_active = true;
    battle.sides[1].pokemon[1].is_active = true;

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
fn guaranteed_ko_damage_outcome_stays_single_branch() {
    let outcomes = generate_damage_outcomes(100, 150, 80, 1.0 / 24.0, &BranchConfig::compressed());
    assert_eq!(outcomes.len(), 1);
    assert!((outcomes[0].probability - 1.0).abs() < 1e-6);
}

#[test]
fn spanning_ko_damage_outcomes_split_ko_and_survive() {
    let outcomes = generate_damage_outcomes(100, 150, 90, 1.0 / 24.0, &BranchConfig::compressed());
    assert_eq!(outcomes.len(), 2);

    let ko = outcomes.iter().find(|o| o.amount == 90).expect("ko branch");
    let survive = outcomes
        .iter()
        .find(|o| o.amount == 87)
        .expect("survive branch");
    let expected_ko = (23.0 / 24.0) * (11.0 / 16.0) + (1.0 / 24.0);
    let expected_survive = 1.0 - expected_ko;

    assert!((ko.probability - expected_ko).abs() < 1e-6);
    assert!((survive.probability - expected_survive).abs() < 1e-6);
}

#[test]
fn force_max_damage_outcomes_use_max_rolls() {
    let config = BranchConfig::deterministic();
    let outcomes = generate_damage_outcomes(100, 150, 200, 0.25, &config);
    assert_eq!(outcomes.len(), 2);

    let non_crit = outcomes
        .iter()
        .find(|o| !o.was_crit)
        .expect("non-crit branch");
    let crit = outcomes.iter().find(|o| o.was_crit).expect("crit branch");

    assert_eq!(non_crit.amount, 100);
    assert_eq!(crit.amount, 150);
    assert!((non_crit.probability - 0.75).abs() < 1e-6);
    assert!((crit.probability - 0.25).abs() < 1e-6);
}

#[test]
fn forced_crit_damage_outcome_keeps_crit_amount_for_substitute_threshold() {
    let config = BranchConfig::deterministic();
    let outcomes = generate_damage_outcomes(87, 104, 96, 1.0, &config);

    assert_eq!(outcomes.len(), 1);
    assert!(outcomes[0].was_crit);
    assert_eq!(outcomes[0].amount, 104);
}

#[test]
fn last_action_protect_failure_marks_move_result_false() {
    let mut battle = make_battle(
        build_set("Garchomp", "roughskin", &["protect", "stompingtantrum"]),
        build_set("Farigiraf", "armortail", &["helpinghand"]),
    );
    let garchomp = PokemonHandle::new(0, 0);
    let farigiraf = PokemonHandle::new(1, 0);
    let branches = generate_instructions_from_move_pair(
        &mut battle,
        garchomp,
        &Id::new("protect"),
        farigiraf,
        &Id::new("helpinghand"),
        &BranchConfig::deterministic(),
    );

    assert!(
        branches
            .iter()
            .any(|branch| branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetMoveThisTurnResult {
                        pokemon,
                        new: Some(false),
                        ..
                    } if *pokemon == garchomp
                )
            })),
        "Protect should fail when no later action remains and record a failed move result"
    );
}

#[test]
fn singles_helping_hand_without_ally_records_no_target_failure() {
    let mut battle = make_battle(
        build_set("Dedenne", "plus", &["paraboliccharge"]),
        build_set("Appletun", "thickfat", &["helpinghand", "stompingtantrum"]),
    );
    let dedenne = PokemonHandle::new(0, 0);
    let appletun = PokemonHandle::new(1, 0);
    let branches = generate_instructions_from_move_pair(
        &mut battle,
        dedenne,
        &Id::new("paraboliccharge"),
        appletun,
        &Id::new("helpinghand"),
        &BranchConfig::deterministic(),
    );

    assert!(
        branches.iter().any(|branch| {
            let deducted_pp = branch.instruction_list.iter().any(|inst| {
                matches!(inst, Instruction::DeductPP { pokemon, .. } if *pokemon == appletun)
            });
            let failed = branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetMoveThisTurnResult {
                        pokemon,
                        new: Some(false),
                        ..
                    } if *pokemon == appletun
                )
            });
            deducted_pp && failed
        }),
        "Helping Hand in singles should consume PP and record a no-target failure"
    );
}

#[test]
fn failed_previous_turn_doubles_stomping_tantrum_base_power() {
    let mut battle = make_battle(
        build_set("Garchomp", "roughskin", &["stompingtantrum"]),
        build_set("Farigiraf", "armortail", &["helpinghand"]),
    );
    let garchomp = PokemonHandle::new(0, 0);
    let farigiraf = PokemonHandle::new(1, 0);
    let normal = calc_damage_range(&battle, garchomp, farigiraf, &Id::new("stompingtantrum"))
        .expect("normal Stomping Tantrum damage")
        .0;

    battle.get_pokemon_mut(garchomp).move_last_turn_result = Some(false);
    let boosted = calc_damage_range(&battle, garchomp, farigiraf, &Id::new("stompingtantrum"))
        .expect("boosted Stomping Tantrum damage")
        .0;

    assert!(
        boosted > normal * 19 / 10,
        "a failed previous move should roughly double Stomping Tantrum damage"
    );
}

#[test]
fn failed_previous_turn_temper_flare_base_power() {
    let mut battle = make_battle(
        build_set("Infernape", "blaze", &["temperflare"]),
        build_set("Blastoise", "torrent", &["waterpulse"]),
    );
    let infernape = PokemonHandle::new(0, 0);
    let blastoise = PokemonHandle::new(1, 0);
    let normal = calc_damage_range(&battle, infernape, blastoise, &Id::new("temperflare"))
        .expect("normal Temper Flare damage")
        .0;

    battle.get_pokemon_mut(infernape).move_last_turn_result = Some(false);
    let boosted = calc_damage_range(&battle, infernape, blastoise, &Id::new("temperflare"))
        .expect("boosted Temper Flare damage")
        .0;

    assert!(
        boosted > normal * 19 / 10,
        "a failed previous move should roughly double Temper Flare damage"
    );
}

#[test]
fn effective_priority_applies_prankster_gale_wings_and_triage() {
    let mut battle = make_battle(
        build_set(
            "Whimsicott",
            "prankster",
            &["thunderwave", "acrobatics", "drainingkiss"],
        ),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let attacker = PokemonHandle::new(0, 0);

    assert_eq!(
        effective_priority(
            &battle,
            &Id::new("thunderwave"),
            battle.get_pokemon(attacker)
        ),
        1,
        "prankster should add +1 priority to status moves",
    );

    battle.get_pokemon_mut(attacker).ability = Id::new("galewings");
    assert_eq!(
        effective_priority(
            &battle,
            &Id::new("acrobatics"),
            battle.get_pokemon(attacker)
        ),
        1,
        "gale wings should add +1 at full HP",
    );
    battle.get_pokemon_mut(attacker).hp -= 1;
    assert_eq!(
        effective_priority(
            &battle,
            &Id::new("acrobatics"),
            battle.get_pokemon(attacker)
        ),
        0,
        "gale wings should switch off below full HP",
    );

    battle.get_pokemon_mut(attacker).ability = Id::new("triage");
    assert_eq!(
        effective_priority(
            &battle,
            &Id::new("drainingkiss"),
            battle.get_pokemon(attacker)
        ),
        3,
        "triage should add +3 to healing moves",
    );
}

#[test]
fn effective_terrain_requires_grounding() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["thunderbolt"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    battle.field.terrain = Terrain::ElectricTerrain;

    assert_eq!(
        battle.field.effective_terrain(true),
        Terrain::ElectricTerrain
    );
    assert_eq!(battle.field.effective_terrain(false), Terrain::None);
}

#[test]
fn grounded_primitive_handles_levitate_air_balloon_and_iron_ball() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["pound"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let target = PokemonHandle::new(0, 0);

    assert!(is_grounded_public(&battle, target));

    battle.get_pokemon_mut(target).ability = Id::new("levitate");
    assert!(!is_grounded_public(&battle, target));

    battle.get_pokemon_mut(target).item = Id::new("airballoon");
    assert!(!is_grounded_public(&battle, target));

    battle.get_pokemon_mut(target).item = Id::new("ironball");
    assert!(is_grounded_public(&battle, target));
}

#[test]
fn mold_breaker_ground_move_hits_levitate_target() {
    let battle = make_battle(
        build_set("Pangoro", "moldbreaker", &["earthquake"]),
        build_set("Chimecho", "levitate", &["pound"]),
    );
    let attacker = PokemonHandle::new(0, 0);
    let defender = PokemonHandle::new(1, 0);

    let damage = calc_damage_range(&battle, attacker, defender, &Id::new("earthquake"));
    assert!(
        damage.is_some(),
        "Mold Breaker should let Ground moves hit Levitate targets"
    );
}

#[test]
fn fur_coat_reduces_only_physical_damage() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["pound", "thunderbolt"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let attacker = PokemonHandle::new(0, 0);
    let defender = PokemonHandle::new(1, 0);

    let (phys_base, _) = calc_damage_range(&battle, attacker, defender, &Id::new("pound"))
        .expect("pound should have a damage range");
    let (spec_base, _) = calc_damage_range(&battle, attacker, defender, &Id::new("thunderbolt"))
        .expect("thunderbolt should have a damage range");

    battle.get_pokemon_mut(defender).ability = Id::new("furcoat");

    let (phys_fur, _) = calc_damage_range(&battle, attacker, defender, &Id::new("pound"))
        .expect("pound should still have a damage range");
    let (spec_fur, _) = calc_damage_range(&battle, attacker, defender, &Id::new("thunderbolt"))
        .expect("thunderbolt should still have a damage range");

    assert!(
        phys_fur < phys_base,
        "Fur Coat should reduce physical damage"
    );
    assert_eq!(
        spec_fur, spec_base,
        "Fur Coat should not reduce special damage"
    );
}

#[test]
fn reckless_boosts_recoil_moves_only() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["doubleedge", "pound"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let attacker = PokemonHandle::new(0, 0);
    let defender = PokemonHandle::new(1, 0);

    let (recoil_base, _) = calc_damage_range(&battle, attacker, defender, &Id::new("doubleedge"))
        .expect("double-edge should have a damage range");
    let (safe_base, _) = calc_damage_range(&battle, attacker, defender, &Id::new("pound"))
        .expect("pound should have a damage range");

    battle.get_pokemon_mut(attacker).ability = Id::new("reckless");

    let (recoil_reckless, _) =
        calc_damage_range(&battle, attacker, defender, &Id::new("doubleedge"))
            .expect("double-edge should still have a damage range");
    let (safe_reckless, _) = calc_damage_range(&battle, attacker, defender, &Id::new("pound"))
        .expect("pound should still have a damage range");

    assert!(
        recoil_reckless > recoil_base,
        "Reckless should boost recoil moves"
    );
    assert_eq!(
        safe_reckless, safe_base,
        "Reckless should not boost non-recoil moves"
    );
}

#[test]
fn analytic_boosts_after_target_moved() {
    let mut battle = make_battle(
        build_set("Starmie", "analytic", &["zenheadbutt"]),
        build_set("Corviknight", "mirrorarmor", &["bravebird"]),
    );
    let attacker = PokemonHandle::new(0, 0);
    let defender = PokemonHandle::new(1, 0);

    let (base_damage, _) = calc_damage_range(&battle, attacker, defender, &Id::new("zenheadbutt"))
        .expect("Zen Headbutt should have a damage range");
    battle.get_pokemon_mut(defender).move_this_turn_result = Some(true);
    let (analytic_damage, _) =
        calc_damage_range(&battle, attacker, defender, &Id::new("zenheadbutt"))
            .expect("Zen Headbutt should still have a damage range");

    assert!(
        analytic_damage > base_damage,
        "Analytic should boost damage after the target has already moved"
    );
}

#[test]
fn rivalry_modifies_base_power_by_gender_matchup() {
    let attacker = PokemonHandle::new(0, 0);
    let defender = PokemonHandle::new(1, 0);
    let make_rivalry_battle = |attacker_gender, defender_gender| {
        let mut battle = make_battle(
            build_set("Luxray", "rivalry", &["thunderbolt"]),
            build_set("Abomasnow", "snowwarning", &["protect"]),
        );
        battle.get_pokemon_mut(attacker).gender = attacker_gender;
        battle.get_pokemon_mut(defender).gender = defender_gender;
        battle
    };

    let same_gender = make_rivalry_battle(Gender::Male, Gender::Male);
    let opposite_gender = make_rivalry_battle(Gender::Male, Gender::Female);
    let genderless = make_rivalry_battle(Gender::Genderless, Gender::Male);

    let same = calc_damage_range(&same_gender, attacker, defender, &Id::new("thunderbolt"))
        .expect("Thunderbolt should damage")
        .0;
    let opposite = calc_damage_range(
        &opposite_gender,
        attacker,
        defender,
        &Id::new("thunderbolt"),
    )
    .expect("Thunderbolt should damage")
    .0;
    let neutral = calc_damage_range(&genderless, attacker, defender, &Id::new("thunderbolt"))
        .expect("Thunderbolt should damage")
        .0;

    assert!(same > neutral, "same-gender Rivalry should boost damage");
    assert!(
        opposite < neutral,
        "opposite-gender Rivalry should weaken damage"
    );
}

#[test]
fn sheer_force_boosts_secondary_moves_only() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["thunderbolt", "round"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let attacker = PokemonHandle::new(0, 0);
    let defender = PokemonHandle::new(1, 0);

    let (secondary_base, _) =
        calc_damage_range(&battle, attacker, defender, &Id::new("thunderbolt"))
            .expect("thunderbolt should have a damage range");
    let (plain_base, _) = calc_damage_range(&battle, attacker, defender, &Id::new("round"))
        .expect("round should have a damage range");

    battle.get_pokemon_mut(attacker).ability = Id::new("sheerforce");

    let (secondary_sf, _) = calc_damage_range(&battle, attacker, defender, &Id::new("thunderbolt"))
        .expect("thunderbolt should still have a damage range");
    let (plain_sf, _) = calc_damage_range(&battle, attacker, defender, &Id::new("round"))
        .expect("round should still have a damage range");

    assert!(
        secondary_sf > secondary_base,
        "Sheer Force should boost moves with secondary effects"
    );
    assert_eq!(
        plain_sf, plain_base,
        "Sheer Force should not boost moves without secondary effects"
    );
}

#[test]
fn spread_damage_primitive_scales_each_target() {
    let mut battle = make_doubles_battle(
        vec![
            build_set("Blastoise", "torrent", &["surf"]),
            build_set("Venusaur", "overgrow", &["pound"]),
        ],
        vec![
            build_set("Snorlax", "immunity", &["pound"]),
            build_set("Snorlax", "immunity", &["pound"]),
        ],
    );
    let source = PokemonHandle::new(0, 0);
    let left_target = PokemonHandle::new(1, 0);
    let right_target = PokemonHandle::new(1, 1);

    let left_single = champions_engine::engine::generate_hit_outcomes(
        &battle,
        source,
        left_target,
        &Id::new("surf"),
        &BranchConfig::deterministic(),
    );
    let left_single = left_single
        .iter()
        .max_by(|a, b| a.percentage.total_cmp(&b.percentage))
        .expect("expected a single-target surf branch");
    let single_damage = left_single
        .instruction_list
        .iter()
        .find_map(|inst| match inst {
            champions_engine::instruction::Instruction::Damage { pokemon, amount }
                if *pokemon == left_target =>
            {
                Some(*amount)
            }
            _ => None,
        })
        .expect("expected target damage on the single-target branch");

    let spread = generate_multi_target_hit_outcomes(
        &mut battle,
        source,
        &[left_target, right_target],
        &Id::new("surf"),
        &BranchConfig::deterministic(),
    );
    let spread = spread
        .iter()
        .max_by(|a, b| a.percentage.total_cmp(&b.percentage))
        .expect("expected a spread surf branch");

    let left_spread = spread
        .instruction_list
        .iter()
        .find_map(|inst| match inst {
            champions_engine::instruction::Instruction::Damage { pokemon, amount }
                if *pokemon == left_target =>
            {
                Some(*amount)
            }
            _ => None,
        })
        .expect("expected left-target spread damage");
    let right_spread = spread
        .instruction_list
        .iter()
        .find_map(|inst| match inst {
            champions_engine::instruction::Instruction::Damage { pokemon, amount }
                if *pokemon == right_target =>
            {
                Some(*amount)
            }
            _ => None,
        })
        .expect("expected right-target spread damage");

    assert!(
        left_spread < single_damage,
        "spread damage should be lower than the plain single-target amount"
    );
    assert_eq!(left_spread, right_spread);
}

#[test]
fn instruct_replayed_spread_move_keeps_spread_modifier_through_protect() {
    let mut direct_battle = make_doubles_battle(
        vec![
            build_set("Arcanine-Hisui", "intimidate", &["snarl"]),
            build_set("Venusaur", "overgrow", &["pound"]),
        ],
        vec![
            build_set("Oranguru", "innerfocus", &["instruct"]),
            build_set("Snorlax", "immunity", &["protect"]),
        ],
    );
    let arcanine = PokemonHandle::new(0, 0);
    let oranguru = PokemonHandle::new(1, 0);
    let snorlax = PokemonHandle::new(1, 1);
    let snarl = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("snarl"),
        target_loc: -1,
            mechanic: None,
    };
    let instruct = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("instruct"),
        target_loc: 1,
            mechanic: None,
    };
    let protect = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("protect"),
        target_loc: 0,
            mechanic: None,
    };
    let pass = champions_engine::engine::SlotAction::Pass;

    let direct = generate_instructions_from_doubles_choices(
        &mut direct_battle,
        [&snarl, &pass],
        [&pass, &protect],
        &BranchConfig::deterministic(),
    );
    let direct_damage = direct[0]
        .instruction_list
        .iter()
        .find_map(|inst| match inst {
            champions_engine::instruction::Instruction::Damage { pokemon, amount }
                if *pokemon == oranguru =>
            {
                Some(*amount)
            }
            _ => None,
        })
        .expect("direct Snarl should damage Oranguru");

    let mut instructed_battle = make_doubles_battle(
        vec![
            build_set("Arcanine-Hisui", "intimidate", &["snarl"]),
            build_set("Venusaur", "overgrow", &["pound"]),
        ],
        vec![
            build_set("Oranguru", "innerfocus", &["instruct"]),
            build_set("Snorlax", "immunity", &["protect"]),
        ],
    );
    instructed_battle.get_pokemon_mut(arcanine).last_move = Some(Id::new("snarl"));
    instructed_battle
        .get_pokemon_mut(arcanine)
        .last_move_target_loc = Some(-1);

    let instructed = generate_instructions_from_doubles_choices(
        &mut instructed_battle,
        [&pass, &pass],
        [&instruct, &protect],
        &BranchConfig::deterministic(),
    );
    let instructed_damage = instructed[0]
        .instruction_list
        .iter()
        .find_map(|inst| match inst {
            champions_engine::instruction::Instruction::Damage { pokemon, amount }
                if *pokemon == oranguru =>
            {
                Some(*amount)
            }
            _ => None,
        })
        .expect("instructed Snarl should damage Oranguru");
    let protected_damage = instructed[0].instruction_list.iter().any(|inst| {
        matches!(
            inst,
            champions_engine::instruction::Instruction::Damage { pokemon, amount }
                if *pokemon == snorlax && *amount > 0
        )
    });

    assert_eq!(
        instructed_damage, direct_damage,
        "Instructed spread moves should use the same spread modifier as direct spread moves"
    );
    assert!(
        !protected_damage,
        "the protected secondary target should still block instructed spread damage"
    );
}

#[test]
fn flash_fire_volatile_boosts_fire_damage() {
    let mut battle = make_battle(
        build_set("Charizard", "blaze", &["flamethrower"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let attacker = PokemonHandle::new(0, 0);
    let defender = PokemonHandle::new(1, 0);

    let (base, _) = calc_damage_range(&battle, attacker, defender, &Id::new("flamethrower"))
        .expect("flamethrower should have a damage range");

    let mut state = EffectState::default();
    state.id = Id::new("flashfire");
    battle
        .get_pokemon_mut(attacker)
        .volatiles
        .insert(Id::new("flashfire"), state);

    let (boosted, _) = calc_damage_range(&battle, attacker, defender, &Id::new("flamethrower"))
        .expect("flamethrower should still have a damage range");

    assert!(
        boosted > base,
        "Flash Fire volatile should boost Fire damage"
    );
}

#[test]
fn fairy_aura_globally_boosts_opposing_fairy_moves() {
    let mut base_battle = make_battle(
        build_set("Clefable", "magicguard", &["moonblast"]),
        build_set("Floette-Eternal", "flowerveil", &["pound"]),
    );
    let attacker = PokemonHandle::new(0, 0);
    let defender = PokemonHandle::new(1, 0);
    let (base, _) = calc_damage_range(&base_battle, attacker, defender, &Id::new("moonblast"))
        .expect("Moonblast should damage Floette");

    base_battle.get_pokemon_mut(defender).ability = Id::new("fairyaura");
    let (target_aura, _) =
        calc_damage_range(&base_battle, attacker, defender, &Id::new("moonblast"))
            .expect("Moonblast should still damage with target Fairy Aura");

    let attacker_aura_battle = make_battle(
        build_set("Clefable", "fairyaura", &["moonblast"]),
        build_set("Floette-Eternal", "flowerveil", &["pound"]),
    );
    let (attacker_aura, _) = calc_damage_range(
        &attacker_aura_battle,
        attacker,
        defender,
        &Id::new("moonblast"),
    )
    .expect("Moonblast should damage with attacker Fairy Aura");

    assert!(
        target_aura > base,
        "target-side Fairy Aura should globally boost opposing Fairy damage"
    );
    assert_eq!(
        target_aura, attacker_aura,
        "Fairy Aura should be global, not attacker-only"
    );
}

#[test]
fn dark_aura_globally_boosts_dark_moves_and_aura_break_inverts() {
    let mut battle = make_battle(
        build_set("Hydreigon", "levitate", &["darkpulse"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let attacker = PokemonHandle::new(0, 0);
    let defender = PokemonHandle::new(1, 0);
    let (base, _) = calc_damage_range(&battle, attacker, defender, &Id::new("darkpulse"))
        .expect("Dark Pulse should damage");

    battle.get_pokemon_mut(defender).ability = Id::new("darkaura");
    let (boosted, _) = calc_damage_range(&battle, attacker, defender, &Id::new("darkpulse"))
        .expect("Dark Pulse should damage with Dark Aura");
    assert!(
        boosted > base,
        "target-side Dark Aura should boost Dark damage"
    );

    battle.get_pokemon_mut(attacker).ability = Id::new("aurabreak");
    let (inverted, _) = calc_damage_range(&battle, attacker, defender, &Id::new("darkpulse"))
        .expect("Dark Pulse should damage with Aura Break");
    assert!(
        inverted < base,
        "Aura Break should invert the active Dark Aura modifier"
    );
}

#[test]
fn polkadot_bow_boosts_normal_move_base_power() {
    let mut battle = make_battle(
        build_set("Gliscor", "hypercutter", &["quickattack"]),
        build_set("Goodra-Hisui", "shellarmor", &["protect"]),
    );
    let gliscor = PokemonHandle::new(0, 0);
    let goodra = PokemonHandle::new(1, 0);

    let without_item = calc_damage_range(&battle, gliscor, goodra, &Id::new("quickattack"))
        .expect("Quick Attack should deal damage");
    battle.get_pokemon_mut(gliscor).item = Id::new("polkadotbow");
    let with_bow = calc_damage_range(&battle, gliscor, goodra, &Id::new("quickattack"))
        .expect("Quick Attack should deal damage");
    battle.get_pokemon_mut(gliscor).item = Id::new("silkscarf");
    let with_silk_scarf = calc_damage_range(&battle, gliscor, goodra, &Id::new("quickattack"))
        .expect("Quick Attack should deal damage");

    assert!(
        with_bow.0 > without_item.0,
        "Polkadot Bow should boost Normal-type move damage: without={without_item:?} with={with_bow:?}"
    );
    assert!(
        with_silk_scarf.0 >= with_bow.0,
        "Silk Scarf's 1.2x boost should be at least as strong as Polkadot Bow's 1.1x boost: bow={with_bow:?} scarf={with_silk_scarf:?}"
    );
}

#[test]
fn redirect_target_prefers_follow_me_over_lightning_rod() {
    let mut battle = make_doubles_battle(
        vec![
            build_set("Pikachu", "static", &["thunderbolt"]),
            build_set("Venusaur", "overgrow", &["pound"]),
        ],
        vec![
            build_set("Venusaur", "overgrow", &["pound"]),
            build_set("Venusaur", "lightningrod", &["pound"]),
        ],
    );
    let source = PokemonHandle::new(0, 0);
    let intended = PokemonHandle::new(1, 0);
    let move_id = Id::new("thunderbolt");

    battle
        .get_pokemon_mut(intended)
        .volatiles
        .insert(Id::new("followme"), EffectState::default());

    let move_data = battle.dex.get_move(&move_id).expect("move should exist");
    let redirected = redirect_target(&battle, source, intended, move_data.move_type, move_data);

    assert_eq!(
        redirected, intended,
        "Follow Me should outrank Lightning Rod by PS RedirectTarget priority"
    );
}

#[test]
fn all_adjacent_targets_adjacent_ally_before_foes() {
    let battle = make_doubles_battle(
        vec![
            build_set("Stunfisk", "static", &["protect"]),
            build_set("Mudsdale", "stamina", &["protect"]),
        ],
        vec![
            build_set("Runerigus", "wanderingspirit", &["brutalswing"]),
            build_set("Sableye", "prankster", &["protect"]),
        ],
    );
    let source = PokemonHandle::new(1, 0);

    assert_eq!(
        resolve_targets(&battle, source, MoveTarget::AllAdjacent, 1),
        vec![
            PokemonHandle::new(1, 1),
            PokemonHandle::new(0, 0),
            PokemonHandle::new(0, 1),
        ],
        "AllAdjacent should match PS ordering: adjacent ally first, then adjacent foes in foe-slot order"
    );
}

#[test]
fn redirect_target_skips_rage_powder_for_grass_user() {
    let mut battle = make_doubles_battle(
        vec![
            build_set("Venusaur", "overgrow", &["pound"]),
            build_set("Pikachu", "static", &["pound"]),
        ],
        vec![
            build_set("Venusaur", "overgrow", &["pound"]),
            build_set("Charizard", "blaze", &["pound"]),
        ],
    );
    let source = PokemonHandle::new(0, 0);
    let intended = PokemonHandle::new(1, 1);
    let move_id = Id::new("pound");

    battle
        .get_pokemon_mut(PokemonHandle::new(1, 0))
        .volatiles
        .insert(Id::new("ragepowder"), EffectState::default());

    let move_data = battle.dex.get_move(&move_id).expect("move should exist");
    let redirected = redirect_target(&battle, source, intended, move_data.move_type, move_data);

    assert_eq!(
        redirected, intended,
        "Grass attackers should ignore Rage Powder redirection"
    );
}

#[test]
fn redirect_target_skips_rage_powder_for_stalwart_user() {
    let mut battle = make_doubles_battle(
        vec![
            build_set("Skarmory", "stalwart", &["bravebird"]),
            build_set("Pikachu", "static", &["pound"]),
        ],
        vec![
            build_set("Venusaur", "overgrow", &["ragepowder"]),
            build_set("Charizard", "blaze", &["pound"]),
        ],
    );
    let source = PokemonHandle::new(0, 0);
    let redirector = PokemonHandle::new(1, 0);
    let intended = PokemonHandle::new(1, 1);
    let move_id = Id::new("bravebird");

    battle
        .get_pokemon_mut(redirector)
        .volatiles
        .insert(Id::new("ragepowder"), EffectState::default());

    let move_data = battle.dex.get_move(&move_id).expect("move should exist");
    let redirected = redirect_target(&battle, source, intended, move_data.move_type, move_data);

    assert_eq!(
        redirected, intended,
        "Stalwart attackers should ignore Rage Powder redirection"
    );
}

#[test]
fn redirect_target_prefers_faster_equal_priority_redirector() {
    let mut battle = make_doubles_battle(
        vec![
            build_set("Kingambit", "defiant", &["ironhead"]),
            build_set("Sneasler", "unburden", &["pound"]),
        ],
        vec![
            build_set("Sinistcha", "hospitality", &["ragepowder"]),
            build_set("Volcarona", "flamebody", &["ragepowder"]),
        ],
    );
    let source = PokemonHandle::new(0, 0);
    let intended = PokemonHandle::new(1, 0);
    let faster_redirector = PokemonHandle::new(1, 1);
    let move_id = Id::new("ironhead");

    battle.get_pokemon_mut(intended).stats.spe = 50;
    battle.get_pokemon_mut(faster_redirector).stats.spe = 100;
    battle
        .get_pokemon_mut(intended)
        .volatiles
        .insert(Id::new("ragepowder"), EffectState::default());
    battle
        .get_pokemon_mut(faster_redirector)
        .volatiles
        .insert(Id::new("ragepowder"), EffectState::default());

    let move_data = battle.dex.get_move(&move_id).expect("move should exist");
    let redirected = redirect_target(&battle, source, intended, move_data.move_type, move_data);

    assert_eq!(
        redirected, faster_redirector,
        "equal-priority redirectors should be ordered by effective speed"
    );
}

#[test]
fn redirect_target_prefers_slower_equal_priority_redirector_under_trick_room() {
    let mut battle = make_doubles_battle(
        vec![
            build_set("Kingambit", "defiant", &["ironhead"]),
            build_set("Sneasler", "unburden", &["pound"]),
        ],
        vec![
            build_set("Sinistcha", "hospitality", &["ragepowder"]),
            build_set("Volcarona", "flamebody", &["ragepowder"]),
        ],
    );
    let source = PokemonHandle::new(0, 0);
    let slower_redirector = PokemonHandle::new(1, 0);
    let faster_redirector = PokemonHandle::new(1, 1);
    let move_id = Id::new("ironhead");

    battle.get_pokemon_mut(slower_redirector).stats.spe = 50;
    battle.get_pokemon_mut(faster_redirector).stats.spe = 100;
    battle
        .get_pokemon_mut(slower_redirector)
        .volatiles
        .insert(Id::new("ragepowder"), EffectState::default());
    battle
        .get_pokemon_mut(faster_redirector)
        .volatiles
        .insert(Id::new("ragepowder"), EffectState::default());
    let mut trick_room = EffectState::new(Id::new("trickroom"));
    trick_room.duration = Some(4);
    battle
        .field
        .pseudo_weather
        .insert(Id::new("trickroom"), trick_room);

    let move_data = battle.dex.get_move(&move_id).expect("move should exist");
    let redirected = redirect_target(
        &battle,
        source,
        faster_redirector,
        move_data.move_type,
        move_data,
    );

    assert_eq!(
        redirected, slower_redirector,
        "Trick Room should invert equal-priority RedirectTarget speed order"
    );
}

#[test]
fn redirect_target_prefers_spotlight_priority_over_faster_rage_powder() {
    let mut battle = make_doubles_battle(
        vec![
            build_set("Kingambit", "defiant", &["ironhead"]),
            build_set("Sneasler", "unburden", &["pound"]),
        ],
        vec![
            build_set("Sinistcha", "hospitality", &["ragepowder"]),
            build_set("Volcarona", "flamebody", &["ragepowder"]),
        ],
    );
    let source = PokemonHandle::new(0, 0);
    let spotlight_user = PokemonHandle::new(1, 0);
    let rage_powder_user = PokemonHandle::new(1, 1);
    let move_id = Id::new("ironhead");

    battle.get_pokemon_mut(spotlight_user).stats.spe = 50;
    battle.get_pokemon_mut(rage_powder_user).stats.spe = 100;
    battle
        .get_pokemon_mut(spotlight_user)
        .volatiles
        .insert(Id::new("spotlight"), EffectState::default());
    battle
        .get_pokemon_mut(rage_powder_user)
        .volatiles
        .insert(Id::new("ragepowder"), EffectState::default());

    let move_data = battle.dex.get_move(&move_id).expect("move should exist");
    let redirected = redirect_target(
        &battle,
        source,
        rage_powder_user,
        move_data.move_type,
        move_data,
    );

    assert_eq!(
        redirected, spotlight_user,
        "Spotlight should outrank Rage Powder even when the Spotlight user is slower"
    );
}

#[test]
fn damage_callback_level_moves_deal_user_level_damage() {
    let battle = make_battle(
        build_set("Spiritomb", "pressure", &["nightshade"]),
        build_set("Garchomp", "roughskin", &["dragonclaw"]),
    );
    let attacker = PokemonHandle::new(0, 0);
    let defender = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &battle,
        attacker,
        defender,
        &Id::new("nightshade"),
        &BranchConfig::deterministic(),
    );
    assert_eq!(branches.len(), 1);
    let dealt_level_damage = branches[0].instruction_list.iter().any(|inst| {
        matches!(
            inst,
            champions_engine::instruction::Instruction::Damage { pokemon, amount }
                if *pokemon == defender && *amount == 50
        )
    });

    assert!(
        dealt_level_damage,
        "Night Shade should use the harness damageCallback level marker"
    );
}

#[test]
fn bulletproof_blocks_bullet_flagged_attacks() {
    let battle = make_battle(
        build_set("Skeledirge", "unaware", &["shadowball"]),
        build_set("Chesnaught", "bulletproof", &["leechseed"]),
    );
    let attacker = PokemonHandle::new(0, 0);
    let defender = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &battle,
        attacker,
        defender,
        &Id::new("shadowball"),
        &BranchConfig::deterministic(),
    );
    assert_eq!(branches.len(), 1);
    let damaged_or_dropped = branches[0].instruction_list.iter().any(|inst| {
        matches!(
            inst,
            champions_engine::instruction::Instruction::Damage { pokemon, .. }
                | champions_engine::instruction::Instruction::SetBoosts { pokemon, .. }
                if *pokemon == defender
        )
    });

    assert!(
        !damaged_or_dropped,
        "Bulletproof should block Shadow Ball damage and secondaries"
    );
}

#[test]
fn mold_breaker_allows_crits_through_shell_armor() {
    let mut battle = make_battle(
        build_set("Emboar", "moldbreaker", &["drainpunch"]),
        build_set("Torterra", "shellarmor", &["amnesia"]),
    );
    let attacker = PokemonHandle::new(0, 0);
    let defender = PokemonHandle::new(1, 0);
    let (max_damage, max_crit_damage) =
        calc_damage_range(&battle, attacker, defender, &Id::new("drainpunch")).unwrap();

    let mold_breaker_branches = generate_hit_outcomes(
        &battle,
        attacker,
        defender,
        &Id::new("drainpunch"),
        &BranchConfig::deterministic(),
    );
    let mold_breaker_damage = mold_breaker_branches[0]
        .instruction_list
        .iter()
        .find_map(|inst| match inst {
            champions_engine::instruction::Instruction::Damage { pokemon, amount }
                if *pokemon == defender =>
            {
                Some(*amount)
            }
            _ => None,
        })
        .expect("Drain Punch should damage Shell Armor target");
    assert_eq!(
        mold_breaker_damage, max_crit_damage,
        "Mold Breaker should suppress Shell Armor's crit immunity"
    );

    battle.get_pokemon_mut(attacker).ability = Id::new("blaze");
    let shell_armor_branches = generate_hit_outcomes(
        &battle,
        attacker,
        defender,
        &Id::new("drainpunch"),
        &BranchConfig::deterministic(),
    );
    let shell_armor_damage = shell_armor_branches[0]
        .instruction_list
        .iter()
        .find_map(|inst| match inst {
            champions_engine::instruction::Instruction::Damage { pokemon, amount }
                if *pokemon == defender =>
            {
                Some(*amount)
            }
            _ => None,
        })
        .expect("Drain Punch should damage Shell Armor target");
    assert_eq!(
        shell_armor_damage, max_damage,
        "Shell Armor should still block crits without Mold Breaker"
    );
}

#[test]
fn rest_sets_sleep_and_heals_to_full() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["rest"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let attacker = PokemonHandle::new(0, 0);
    let defender = PokemonHandle::new(1, 0);
    battle.get_pokemon_mut(attacker).hp = battle.get_pokemon(attacker).maxhp / 2;

    let branches = generate_instructions_from_choices(
        &mut battle,
        attacker,
        &ChoiceKind::move_simple(Id::new("rest")),
        defender,
        &ChoiceKind::Pass,
        &BranchConfig::deterministic(),
    );

    let rest_branch = branches
        .iter()
        .find(|branch| {
            branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    champions_engine::instruction::Instruction::SetStatus { pokemon, new_status, .. }
                        if *pokemon == attacker && *new_status == StatusCondition::Slp
                )
            })
        })
        .expect("expected Rest to set sleep on the user");

    assert!(
        rest_branch.instruction_list.iter().any(|inst| matches!(
            inst,
            champions_engine::instruction::Instruction::Heal { pokemon, amount }
                if *pokemon == attacker && *amount == battle.get_pokemon(attacker).maxhp / 2
        )),
        "Rest should heal the user to full HP"
    );
}

#[test]
fn rest_fails_for_grounded_user_in_electric_terrain() {
    let mut battle = make_battle(
        build_set("Pikachu", "static", &["rest"]),
        build_set("Venusaur", "overgrow", &["pound"]),
    );
    let attacker = PokemonHandle::new(0, 0);
    let defender = PokemonHandle::new(1, 0);
    battle.get_pokemon_mut(attacker).hp = battle.get_pokemon(attacker).maxhp / 2;
    battle.field.terrain = Terrain::ElectricTerrain;

    let branches = generate_instructions_from_choices(
        &mut battle,
        attacker,
        &ChoiceKind::move_simple(Id::new("rest")),
        defender,
        &ChoiceKind::Pass,
        &BranchConfig::deterministic(),
    );

    assert!(
        branches
            .iter()
            .all(|branch| branch.instruction_list.iter().all(|inst| {
                !matches!(
                    inst,
                    champions_engine::instruction::Instruction::SetStatus { pokemon, new_status, .. }
                        if *pokemon == attacker && *new_status == StatusCondition::Slp
                ) && !matches!(
                    inst,
                    champions_engine::instruction::Instruction::Heal { pokemon, .. }
                        if *pokemon == attacker
                )
            })),
        "Electric Terrain should stop Rest from putting a grounded user to sleep or healing it"
    );
}

#[test]
fn sleep_powder_respects_ally_sweet_veil_in_doubles() {
    let mut battle = make_doubles_battle(
        vec![
            build_set("Venusaur", "regenerator", &["sleeppowder"]),
            build_set("Venusaur", "overgrow", &["pound"]),
        ],
        vec![
            build_set("Pikachu", "static", &["pound"]),
            build_set("Clefable", "sweetveil", &["pound"]),
        ],
    );
    let p1a = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("sleeppowder"),
        target_loc: 1,
            mechanic: None,
    };
    let pass = champions_engine::engine::SlotAction::Pass;

    let branches = generate_instructions_from_doubles_choices(
        &mut battle,
        [&p1a, &pass],
        [&pass, &pass],
        &BranchConfig::deterministic(),
    );

    assert!(branches
        .iter()
        .all(|branch| branch.instruction_list.iter().all(|inst| {
            !matches!(
                inst,
                champions_engine::instruction::Instruction::SetStatus { pokemon, new_status, .. }
                    if *pokemon == PokemonHandle::new(1, 0) && *new_status == StatusCondition::Slp
            )
        })));
}

#[test]
fn doubles_stealth_rock_only_sets_foe_side_once() {
    let mut battle = make_doubles_battle(
        vec![
            build_set("Forretress", "sturdy", &["stealthrock"]),
            build_set("Venusaur", "overgrow", &["pound"]),
        ],
        vec![
            build_set("Empoleon", "torrent", &["pound"]),
            build_set("Politoed", "drizzle", &["protect"]),
        ],
    );
    let rocks = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("stealthrock"),
        target_loc: -1,
            mechanic: None,
    };
    let protect = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("protect"),
        target_loc: -1,
            mechanic: None,
    };
    let pass = champions_engine::engine::SlotAction::Pass;

    let branches = generate_instructions_from_doubles_choices(
        &mut battle,
        [&rocks, &pass],
        [&pass, &protect],
        &BranchConfig::deterministic(),
    );
    assert_eq!(branches.len(), 1, "expected deterministic harness branch");

    let branch = &branches[0].instruction_list;
    let foe_side_sets = branch
        .iter()
        .filter(|inst| {
            matches!(
                inst,
                champions_engine::instruction::Instruction::SetSideCondition { side, id, .. }
                    if *side == 1 && id.as_str() == "stealthrock"
            )
        })
        .count();
    let own_side_sets = branch
        .iter()
        .filter(|inst| {
            matches!(
                inst,
                champions_engine::instruction::Instruction::SetSideCondition { side, id, .. }
                    if *side == 0 && id.as_str() == "stealthrock"
            )
        })
        .count();

    assert_eq!(
        foe_side_sets, 1,
        "Stealth Rock should be set once on the foe side"
    );
    assert_eq!(
        own_side_sets, 0,
        "Stealth Rock should not be set on the user's side"
    );
}

#[test]
fn foe_side_hazard_bounces_from_magic_bounce_ally_slot() {
    let battle = make_doubles_battle(
        vec![
            build_set("Bastiodon", "sturdy", &["stealthrock"]),
            build_set("Venusaur", "overgrow", &["pound"]),
        ],
        vec![
            build_set("Emboar", "blaze", &["pound"]),
            build_set("Espeon", "magicbounce", &["calmmind"]),
        ],
    );
    let source = PokemonHandle::new(0, 0);
    let canonical_target = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &battle,
        source,
        canonical_target,
        &Id::new("stealthrock"),
        &BranchConfig::deterministic(),
    );
    assert_eq!(branches.len(), 1, "expected deterministic hazard branch");
    let branch = &branches[0].instruction_list;

    assert!(
        branch.iter().any(|inst| matches!(
            inst,
            champions_engine::instruction::Instruction::SetSideCondition { side, id, .. }
                if *side == 0 && id.as_str() == "stealthrock"
        )),
        "Magic Bounce from the target side's ally should reflect hazards to the user's side"
    );
    assert!(
        !branch.iter().any(|inst| matches!(
            inst,
            champions_engine::instruction::Instruction::SetSideCondition { side, id, .. }
                if *side == 1 && id.as_str() == "stealthrock"
        )),
        "Reflected hazards should not land on the Magic Bounce side"
    );
}

#[test]
fn guard_split_averages_both_defensive_stats() {
    let battle = make_battle(
        build_set("Runerigus", "wanderingspirit", &["guardsplit"]),
        build_set("Gliscor", "sandveil", &["earthquake"]),
    );
    let source = PokemonHandle::new(0, 0);
    let target = PokemonHandle::new(1, 0);
    let source_stats = battle.get_pokemon(source).stats;
    let target_stats = battle.get_pokemon(target).stats;
    let expected_def = ((source_stats.def as u32 + target_stats.def as u32) / 2) as u16;
    let expected_spd = ((source_stats.spd as u32 + target_stats.spd as u32) / 2) as u16;

    let branches = generate_hit_outcomes(
        &battle,
        source,
        target,
        &Id::new("guardsplit"),
        &BranchConfig::deterministic(),
    );
    assert_eq!(
        branches.len(),
        1,
        "expected deterministic Guard Split branch"
    );
    let branch = &branches[0].instruction_list;

    for handle in [source, target] {
        let new_stats = branch
            .iter()
            .find_map(|inst| match inst {
                champions_engine::instruction::Instruction::SetStats { pokemon, new, .. }
                    if *pokemon == handle =>
                {
                    Some(*new)
                }
                _ => None,
            })
            .expect("Guard Split should update both Pokemon");
        assert_eq!(new_stats.def, expected_def);
        assert_eq!(new_stats.spd, expected_spd);
    }
}

#[test]
fn doubles_perish_song_applies_once_per_active() {
    let mut battle = make_doubles_battle(
        vec![
            build_set("Politoed", "drizzle", &["perishsong"]),
            build_set("Venusaur", "overgrow", &["pound"]),
        ],
        vec![
            build_set("Empoleon", "torrent", &["pound"]),
            build_set("Pikachu", "static", &["pound"]),
        ],
    );
    let perish_song = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("perishsong"),
        target_loc: -1,
            mechanic: None,
    };
    let pass = champions_engine::engine::SlotAction::Pass;

    let branches = generate_instructions_from_doubles_choices(
        &mut battle,
        [&perish_song, &pass],
        [&pass, &pass],
        &BranchConfig::deterministic(),
    );
    assert_eq!(branches.len(), 1, "expected deterministic harness branch");

    let initial_perishsong_adds = branches[0]
        .instruction_list
        .iter()
        .filter(|inst| {
            matches!(
                inst,
                champions_engine::instruction::Instruction::AddVolatile { id, state, .. }
                    if id.as_str() == "perishsong" && state.duration == Some(4)
            )
        })
        .count();

    assert_eq!(
        initial_perishsong_adds, 4,
        "Perish Song should initially add one volatile per active Pokemon"
    );
}

#[test]
fn misty_terrain_blocks_move_inflicted_status_on_grounded_target() {
    let mut battle = make_battle(
        build_set("Charizard", "blaze", &["willowisp"]),
        build_set("Pikachu", "static", &["pound"]),
    );
    battle.field.terrain = Terrain::MistyTerrain;
    let attacker = PokemonHandle::new(0, 0);
    let defender = PokemonHandle::new(1, 0);

    let branches = generate_instructions_from_choices(
        &mut battle,
        attacker,
        &ChoiceKind::move_simple(Id::new("willowisp")),
        defender,
        &ChoiceKind::Pass,
        &BranchConfig::deterministic(),
    );

    assert!(branches
        .iter()
        .all(|branch| branch.instruction_list.iter().all(|inst| {
            !matches!(
                inst,
                champions_engine::instruction::Instruction::SetStatus { pokemon, .. } if *pokemon == defender
            )
        })));
}

#[test]
fn misty_terrain_blocks_secondary_status_on_grounded_target() {
    let mut battle = make_battle(
        build_set("Medicham", "telepathy", &["thunderpunch"]),
        build_set("Aurorus", "refrigerate", &["pound"]),
    );
    battle.field.terrain = Terrain::MistyTerrain;
    let attacker = PokemonHandle::new(0, 0);
    let defender = PokemonHandle::new(1, 0);

    let branches = generate_instructions_from_choices(
        &mut battle,
        attacker,
        &ChoiceKind::move_simple(Id::new("thunderpunch")),
        defender,
        &ChoiceKind::Pass,
        &BranchConfig::deterministic(),
    );

    assert!(
        branches.iter().all(|branch| {
            branch.instruction_list.iter().all(|inst| {
                !matches!(
                    inst,
                    champions_engine::instruction::Instruction::SetStatus {
                        pokemon,
                        new_status,
                        ..
                    } if *pokemon == defender && *new_status == StatusCondition::Par
                )
            })
        }),
        "Misty Terrain should block Thunder Punch's paralysis secondary on grounded targets"
    );
}

#[test]
fn misty_terrain_blocks_confuse_ray_on_grounded_target() {
    let mut battle = make_battle(
        build_set("Ampharos", "static", &["confuseray"]),
        build_set("Palafin", "zerotohero", &["pound"]),
    );
    battle.field.terrain = Terrain::MistyTerrain;
    let attacker = PokemonHandle::new(0, 0);
    let defender = PokemonHandle::new(1, 0);

    let branches = generate_instructions_from_choices(
        &mut battle,
        attacker,
        &ChoiceKind::move_simple(Id::new("confuseray")),
        defender,
        &ChoiceKind::Pass,
        &BranchConfig::deterministic(),
    );

    assert!(branches.iter().all(|branch| {
        branch.instruction_list.iter().all(|inst| {
            !matches!(
                inst,
                champions_engine::instruction::Instruction::AddVolatile { pokemon, id, .. }
                    if *pokemon == defender && id.as_str() == "confusion"
            )
        })
    }));
}

#[test]
fn plus_minus_partner_boosts_special_damage() {
    let mut battle = make_doubles_battle(
        vec![
            build_set("Manectric", "minus", &["thunderbolt"]),
            build_set("Ampharos", "plus", &["protect"]),
        ],
        vec![
            build_set("Zoroark-Hisui", "illusion", &["protect"]),
            build_set("Patrat", "runaway", &["protect"]),
        ],
    );
    let attacker = PokemonHandle::new(0, 0);
    let partner = PokemonHandle::new(0, 1);
    let defender = PokemonHandle::new(1, 0);

    let (boosted, _) =
        calc_damage_range(&battle, attacker, defender, &Id::new("thunderbolt")).unwrap();
    battle.get_pokemon_mut(partner).ability = Id::new("static");
    let (unboosted, _) =
        calc_damage_range(&battle, attacker, defender, &Id::new("thunderbolt")).unwrap();

    assert!(
        boosted * 10 >= unboosted * 14,
        "an active Plus/Minus partner should provide the PS 1.5x special-attack boost"
    );
}

#[test]
fn heal_block_secondary_blocks_sitrus_berry_consumption() {
    let mut battle = make_battle(
        build_set("Chimecho", "levitate", &["psychicnoise"]),
        build_set("Clawitzer", "megalauncher", &["splash"]),
    );
    let defender = PokemonHandle::new(1, 0);
    battle.get_pokemon_mut(defender).item = Id::new("sitrusberry");
    // Push defender under 50% so a single Psychic Noise hit triggers the
    // HP threshold at the moment damage applies.
    let maxhp = battle.get_pokemon(defender).maxhp;
    battle.get_pokemon_mut(defender).hp = (maxhp / 2) + 1;

    let p1_choice = ChoiceKind::move_simple(Id::new("psychicnoise"));
    let p2_choice = ChoiceKind::move_simple(Id::new("splash"));
    let p1_active = PokemonHandle::new(0, 0);
    let branches = generate_instructions_from_choices(
        &mut battle,
        p1_active,
        &p1_choice,
        defender,
        &p2_choice,
        &BranchConfig::deterministic(),
    );
    // Apply deterministic branch and check Clawitzer still has sitrusberry.
    let chosen = branches
        .iter()
        .max_by(|a, b| a.percentage.partial_cmp(&b.percentage).unwrap())
        .unwrap()
        .clone();
    battle.apply_instructions(&chosen.instruction_list);
    let d = battle.get_pokemon(defender);
    assert_eq!(
        d.item,
        Id::new("sitrusberry"),
        "Heal Block secondary should block Sitrus Berry's onTryEatItem"
    );
    assert!(d.hp * 2 <= d.maxhp, "defender should be below 50% HP");
}

#[test]
fn magic_bounce_reflects_spread_status_to_both_foes() {
    let mut battle = make_doubles_battle(
        vec![
            build_set("Vivillon", "shielddust", &["stringshot"]),
            build_set("Dedenne", "plus", &["splash"]),
        ],
        vec![
            build_set("Vivillon", "shielddust", &["splash"]),
            build_set("Sableye", "magicbounce", &["splash"]),
        ],
    );

    let p1a_vivillon = PokemonHandle::new(0, 0);
    let p1b_dedenne = PokemonHandle::new(0, 1);

    let p1_a_action = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("stringshot"),
        target_loc: -1,
            mechanic: None,
    };
    let p1_b_action = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("splash"),
        target_loc: 0,
            mechanic: None,
    };
    let p2_a_action = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("splash"),
        target_loc: 0,
            mechanic: None,
    };
    let p2_b_action = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("splash"),
        target_loc: 0,
            mechanic: None,
    };
    let branches = generate_instructions_from_doubles_choices(
        &mut battle,
        [&p1_a_action, &p1_b_action],
        [&p2_a_action, &p2_b_action],
        &BranchConfig::deterministic(),
    );
    let chosen = branches
        .iter()
        .max_by(|a, b| a.percentage.partial_cmp(&b.percentage).unwrap())
        .unwrap()
        .clone();
    battle.apply_instructions(&chosen.instruction_list);

    // Sableye-Mega's Magic Bounce reflects String Shot back. The reflected
    // move hits all adjacent foes of the reflector (both P1 active mons).
    let vivillon = battle.get_pokemon(p1a_vivillon);
    let dedenne = battle.get_pokemon(p1b_dedenne);
    assert_eq!(
        vivillon.boosts.spe, -2,
        "original attacker should receive reflected String Shot"
    );
    assert_eq!(
        dedenne.boosts.spe, -2,
        "ally of original attacker should also be hit by reflected spread move"
    );
}

#[test]
fn eject_button_mid_spread_does_not_leave_deferred_drop_on_bench() {
    let mut battle = make_doubles_battle(
        vec![
            build_set("Mudsdale", "innerfocus", &["splash"]),
            build_set("Ninetales", "drought", &["splash"]),
            build_set("Morpeko", "hungerswitch", &["splash"]),
        ],
        vec![
            build_set("Milotic", "cutecharm", &["bulldoze"]),
            build_set("Meowstic", "infiltrator", &["splash"]),
        ],
    );
    let mudsdale = PokemonHandle::new(0, 0);
    battle.get_pokemon_mut(mudsdale).item = Id::new("ejectbutton");

    let p1_a_action = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("splash"),
        target_loc: 0,
            mechanic: None,
    };
    let p1_b_action = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("splash"),
        target_loc: 0,
            mechanic: None,
    };
    let p2_a_action = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("bulldoze"),
        target_loc: -1,
            mechanic: None,
    };
    let p2_b_action = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("splash"),
        target_loc: 0,
            mechanic: None,
    };
    let branches = generate_instructions_from_doubles_choices(
        &mut battle,
        [&p1_a_action, &p1_b_action],
        [&p2_a_action, &p2_b_action],
        &BranchConfig::deterministic(),
    );
    let chosen = branches
        .iter()
        .max_by(|a, b| a.percentage.partial_cmp(&b.percentage).unwrap())
        .unwrap()
        .clone();
    battle.apply_instructions(&chosen.instruction_list);

    // Mudsdale triggered Eject Button from Bulldoze, switching to Ninetales
    // bench. The deferred -1 spe secondary must NOT land on the ejected
    // Mudsdale (which is no longer on-slot).
    assert_eq!(
        battle.get_pokemon(mudsdale).boosts.spe,
        0,
        "Eject Button ejection should clear Mudsdale's boosts; deferred Bulldoze -1 spe should not re-apply"
    );
    assert!(
        battle.get_pokemon(mudsdale).item.is_empty(),
        "Eject Button should be consumed"
    );
}

#[test]
fn protean_does_not_fire_on_copycat() {
    let mut battle = make_battle(
        build_set("Meowscarada", "protean", &["copycat"]),
        build_set("Slowpoke", "oblivious", &["splash"]),
    );
    let user = PokemonHandle::new(0, 0);
    let p1_choice = ChoiceKind::move_simple(Id::new("copycat"));
    let p2_choice = ChoiceKind::move_simple(Id::new("splash"));
    let p1_active = PokemonHandle::new(0, 0);
    let p2_active = PokemonHandle::new(1, 0);
    let branches = generate_instructions_from_choices(
        &mut battle,
        p1_active,
        &p1_choice,
        p2_active,
        &p2_choice,
        &BranchConfig::deterministic(),
    );
    let chosen = branches
        .iter()
        .max_by(|a, b| a.percentage.partial_cmp(&b.percentage).unwrap())
        .unwrap()
        .clone();
    battle.apply_instructions(&chosen.instruction_list);

    let types = battle.get_pokemon(user).types.clone();
    assert_eq!(
        types.as_slice(),
        &[
            champions_engine::types::PokemonType::Grass,
            champions_engine::types::PokemonType::Dark,
        ][..],
        "Protean should not fire on calls-move (Copycat) — types should stay Grass/Dark"
    );
}

#[test]
fn mold_breaker_suppresses_friend_guard() {
    let mut battle = make_doubles_battle(
        vec![
            build_set("Basculegion", "moldbreaker", &["liquidation"]),
            build_set("Floette-Eternal", "flowerveil", &["splash"]),
        ],
        vec![
            build_set("Patrat", "runaway", &["splash"]),
            build_set("Vivillon", "friendguard", &["splash"]),
        ],
    );
    let attacker = PokemonHandle::new(0, 0);
    let target = PokemonHandle::new(1, 0);

    let (with_mold_breaker, _) =
        calc_damage_range(&battle, attacker, target, &Id::new("liquidation")).unwrap();

    // Remove Mold Breaker and recompute: Friend Guard now applies.
    battle.get_pokemon_mut(attacker).ability = Id::new("swiftswim");
    let (without_mold_breaker, _) =
        calc_damage_range(&battle, attacker, target, &Id::new("liquidation")).unwrap();

    assert!(
        with_mold_breaker > without_mold_breaker,
        "Mold Breaker should suppress Friend Guard's 0.75x damage reduction"
    );
    // Ratio should be close to 1 / 0.75 = 1.333
    assert!(
        (with_mold_breaker as f32) / (without_mold_breaker as f32) > 1.25,
        "Mold Breaker should remove Friend Guard's roughly-0.75x modifier"
    );
}

#[test]
fn sun_water_suppress_applies_in_doubles_spread() {
    let mut battle = make_doubles_battle(
        vec![
            build_set("Scizor", "technician", &["splash"]),
            build_set("Sandaconda", "sandspit", &["splash"]),
        ],
        vec![
            build_set("Sharpedo", "strongjaw", &["surf"]),
            build_set("Simipour", "gluttony", &["splash"]),
        ],
    );
    let attacker = PokemonHandle::new(1, 0);
    let target = PokemonHandle::new(0, 0);

    let (rain_damage, _) = calc_damage_range(&battle, attacker, target, &Id::new("surf")).unwrap();

    battle.field.weather = champions_engine::types::Weather::SunnyDay;
    let (sun_damage, _) = calc_damage_range(&battle, attacker, target, &Id::new("surf")).unwrap();

    assert!(
        sun_damage < rain_damage,
        "Sunny Day should halve Water-type damage in doubles spread calc too"
    );
    // Ratio should be close to 0.5
    assert!(
        (sun_damage as f32) / (rain_damage as f32) < 0.6,
        "Sun water suppress should be ~0.5x, got sun={} rain={}",
        sun_damage,
        rain_damage
    );
}

#[test]
fn confusion_self_hit_fires_before_focus_punch_cant() {
    let mut battle = make_battle(
        build_set("Krookodile", "moxie", &["focuspunch"]),
        build_set("Lucario", "innerfocus", &["splash"]),
    );
    let user = PokemonHandle::new(0, 0);

    // Confuse Krookodile and mark Focus Punch's lostFocus.
    let confusion_state = {
        let mut st = champions_engine::effect::EffectState::default();
        st.id = Id::new("confusion");
        st.set("time", champions_engine::effect::EffectValue::Int(2));
        st
    };
    battle
        .get_pokemon_mut(user)
        .volatiles
        .insert(Id::new("confusion"), confusion_state);
    let mut focuspunch_state = champions_engine::effect::EffectState::default();
    focuspunch_state.id = Id::new("focuspunch");
    focuspunch_state.set("lostFocus", champions_engine::effect::EffectValue::Bool(true));
    battle
        .get_pokemon_mut(user)
        .volatiles
        .insert(Id::new("focuspunch"), focuspunch_state);

    let pre_hp = battle.get_pokemon(user).hp;

    let p1_choice = ChoiceKind::move_simple(Id::new("focuspunch"));
    let p2_choice = ChoiceKind::move_simple(Id::new("splash"));
    let branches = generate_instructions_from_choices(
        &mut battle,
        PokemonHandle::new(0, 0),
        &p1_choice,
        PokemonHandle::new(1, 0),
        &p2_choice,
        &BranchConfig::deterministic(),
    );
    let chosen = branches
        .iter()
        .max_by(|a, b| a.percentage.partial_cmp(&b.percentage).unwrap())
        .unwrap()
        .clone();
    battle.apply_instructions(&chosen.instruction_list);

    // Under forceRandomChance=true the confusion self-hit fires, which
    // happens before Focus Punch's beforeMoveCallback cancels the move.
    assert!(
        battle.get_pokemon(user).hp < pre_hp,
        "Confusion self-hit must apply before Focus Punch cant-fail (pre={}, post={})",
        pre_hp,
        battle.get_pokemon(user).hp
    );
}

#[test]
fn ally_switch_updates_last_move_for_encore_lock() {
    let mut battle = make_doubles_battle(
        vec![
            build_set("Rotom", "levitate", &["splash"]),
            build_set("Vivillon", "friendguard", &["splash"]),
        ],
        vec![
            build_set("Runerigus", "wanderingspirit", &["allyswitch"]),
            build_set("Sableye", "prankster", &["splash"]),
        ],
    );
    let runerigus = PokemonHandle::new(1, 0);

    let p1a = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("splash"),
        target_loc: 0,
            mechanic: None,
    };
    let p1b = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("splash"),
        target_loc: 0,
            mechanic: None,
    };
    let p2a = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("allyswitch"),
        target_loc: 0,
            mechanic: None,
    };
    let p2b = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("splash"),
        target_loc: 0,
            mechanic: None,
    };
    let branches = generate_instructions_from_doubles_choices(
        &mut battle,
        [&p1a, &p1b],
        [&p2a, &p2b],
        &BranchConfig::deterministic(),
    );
    let chosen = branches
        .iter()
        .max_by(|a, b| a.percentage.partial_cmp(&b.percentage).unwrap())
        .unwrap()
        .clone();
    battle.apply_instructions(&chosen.instruction_list);

    // Ally Switch is a same-side slot swap, not a switch-out. The source
    // pokemon should still be on-field with last_move=allyswitch so that
    // subsequent Encore / Mirror Move / Copycat resolve against the move
    // that just ran.
    assert_eq!(
        battle.get_pokemon(runerigus).last_move.as_ref().map(|id| id.as_str()),
        Some("allyswitch"),
        "Ally Switch must update the user's last_move"
    );
}

#[test]
fn flower_veil_protects_self_from_body_slam_paralysis() {
    let mut battle = make_doubles_battle(
        vec![
            build_set("Flapple", "flowerveil", &["splash"]),
            build_set("Flareon", "flashfire", &["splash"]),
        ],
        vec![
            build_set("Forretress", "overcoat", &["bodyslam"]),
            build_set("Froslass", "cursedbody", &["splash"]),
        ],
    );
    let flapple = PokemonHandle::new(0, 0);

    let p1a = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("splash"),
        target_loc: 0,
            mechanic: None,
    };
    let p1b = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("splash"),
        target_loc: 0,
            mechanic: None,
    };
    let p2a = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("bodyslam"),
        target_loc: -1,
            mechanic: None,
    };
    let p2b = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("splash"),
        target_loc: 0,
            mechanic: None,
    };
    let branches = generate_instructions_from_doubles_choices(
        &mut battle,
        [&p1a, &p1b],
        [&p2a, &p2b],
        &BranchConfig::deterministic(),
    );
    let chosen = branches
        .iter()
        .max_by(|a, b| a.percentage.partial_cmp(&b.percentage).unwrap())
        .unwrap()
        .clone();
    battle.apply_instructions(&chosen.instruction_list);

    // Body Slam's 100% harness-forced paralysis chance must be blocked by
    // Flapple's own Flower Veil (Grass-type + onAllySetStatus fires for
    // self in PS).
    assert_eq!(
        battle.get_pokemon(flapple).status,
        champions_engine::types::StatusCondition::None,
        "Flower Veil holder should be immune to Body Slam paralysis"
    );
}

#[test]
fn chilling_water_force_max_always_crits_without_shell_armor() {
    let battle = make_doubles_battle(
        vec![
            build_set("Greninja", "battlebond", &["chillingwater"]),
            build_set("Gyarados", "intimidate", &["splash"]),
        ],
        vec![
            build_set("Hawlucha", "noguard", &["splash"]),
            build_set("Heliolisk", "drymode", &["splash"]),
        ],
    );
    let attacker = PokemonHandle::new(0, 0);
    let target = PokemonHandle::new(1, 0);

    // calc_damage_range returns (max, max_crit) — max_crit should be
    // strictly higher than max when the target doesn't have an
    // anti-crit ability.
    let (max, max_crit) =
        calc_damage_range(&battle, attacker, target, &Id::new("chillingwater")).unwrap();
    assert!(
        max_crit > max,
        "Expected crit damage > non-crit damage for Chilling Water on Hawlucha (no anti-crit ability); got max={}, max_crit={}",
        max,
        max_crit
    );
}

#[test]
fn protean_skips_rest_at_full_hp() {
    let mut battle = make_battle(
        build_set("Meowscarada", "protean", &["rest"]),
        build_set("Emolga", "motordrive", &["splash"]),
    );
    let user = PokemonHandle::new(0, 0);
    // User at full HP → Rest's onTry fails. Protean must not fire.

    let p1_choice = ChoiceKind::move_simple(Id::new("rest"));
    let p2_choice = ChoiceKind::move_simple(Id::new("splash"));
    let branches = generate_instructions_from_choices(
        &mut battle,
        user,
        &p1_choice,
        PokemonHandle::new(1, 0),
        &p2_choice,
        &BranchConfig::deterministic(),
    );
    let chosen = branches
        .iter()
        .max_by(|a, b| a.percentage.partial_cmp(&b.percentage).unwrap())
        .unwrap()
        .clone();
    battle.apply_instructions(&chosen.instruction_list);

    // Meowscarada stays Grass/Dark — Protean onPrepareHit doesn't fire
    // because Rest failed in onTry.
    assert_eq!(
        battle.get_pokemon(user).types.as_slice(),
        &[
            champions_engine::types::PokemonType::Grass,
            champions_engine::types::PokemonType::Dark,
        ][..],
        "Protean should not trigger on Rest when user is at full HP"
    );
}

#[test]
fn dark_pulse_crits_heliolisk_under_force_max() {
    let mut battle = make_doubles_battle(
        vec![
            build_set("Greninja", "protean", &["darkpulse"]),
            build_set("Gyarados", "intimidate", &["splash"]),
        ],
        vec![
            build_set("Hawlucha", "limber", &["splash"]),
            build_set("Heliolisk", "sandveil", &["splash"]),
        ],
    );
    let attacker = PokemonHandle::new(0, 0);
    let target = PokemonHandle::new(1, 1);

    let (max, max_crit) =
        calc_damage_range(&battle, attacker, target, &Id::new("darkpulse")).unwrap();
    assert!(
        max_crit > max,
        "Dark Pulse should crit harder than non-crit on Heliolisk (no anti-crit ability)"
    );

    // Run the doubles branching path with force_max and confirm crit
    // damage lands on Heliolisk.
    let p1a = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("darkpulse"),
        target_loc: -2,
            mechanic: None,
    };
    let p1b = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("splash"),
        target_loc: 0,
            mechanic: None,
    };
    let p2a = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("splash"),
        target_loc: 0,
            mechanic: None,
    };
    let p2b = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("splash"),
        target_loc: 0,
            mechanic: None,
    };
    let starting_hp = battle.get_pokemon(target).hp;
    let branches = generate_instructions_from_doubles_choices(
        &mut battle,
        [&p1a, &p1b],
        [&p2a, &p2b],
        &BranchConfig::deterministic(),
    );
    let chosen = branches
        .iter()
        .max_by(|a, b| a.percentage.partial_cmp(&b.percentage).unwrap())
        .unwrap()
        .clone();
    battle.apply_instructions(&chosen.instruction_list);

    let damage_dealt = starting_hp - battle.get_pokemon(target).hp;
    assert!(
        damage_dealt >= max_crit,
        "Under force_max, Dark Pulse should deal crit damage (>= {}), got {}",
        max_crit,
        damage_dealt
    );
}

#[test]
fn earthquake_doubles_damage_against_dig_target() {
    let mut battle = make_battle(
        build_set("Gyarados", "intimidate", &["earthquake"]),
        build_set("Maushold", "friendguard", &["dig"]),
    );
    let attacker = PokemonHandle::new(0, 0);
    let target = PokemonHandle::new(1, 0);

    let (no_dig, _) =
        calc_damage_range(&battle, attacker, target, &Id::new("earthquake")).unwrap();

    // Give target the dig volatile (mid-charge) and recompute.
    let mut dig_state = champions_engine::effect::EffectState::default();
    dig_state.id = Id::new("dig");
    battle
        .get_pokemon_mut(target)
        .volatiles
        .insert(Id::new("dig"), dig_state);

    let (with_dig, _) =
        calc_damage_range(&battle, attacker, target, &Id::new("earthquake")).unwrap();
    // Should be roughly 2x the non-Dig damage (Dig's onSourceModifyDamage
    // chainModify(2)).
    assert!(
        with_dig as f32 >= no_dig as f32 * 1.8,
        "Earthquake on a Digging target should be ~2x damage (no_dig={}, with_dig={})",
        no_dig,
        with_dig
    );
}

#[test]
fn focus_band_prevents_ko_under_force_max() {
    let mut battle = make_battle(
        build_set("Vivillon", "shielddust", &["drainingkiss"]),
        build_set("Vivillon-Marine", "shielddust", &["splash"]),
    );
    let target = PokemonHandle::new(1, 0);
    battle.get_pokemon_mut(target).item = Id::new("focusband");
    battle.get_pokemon_mut(target).hp = 50;

    let p1_choice = ChoiceKind::move_simple(Id::new("drainingkiss"));
    let p2_choice = ChoiceKind::move_simple(Id::new("splash"));
    let branches = generate_instructions_from_choices(
        &mut battle,
        PokemonHandle::new(0, 0),
        &p1_choice,
        target,
        &p2_choice,
        &BranchConfig::deterministic(),
    );
    let chosen = branches
        .iter()
        .max_by(|a, b| a.percentage.partial_cmp(&b.percentage).unwrap())
        .unwrap()
        .clone();
    battle.apply_instructions(&chosen.instruction_list);

    // Under force_max, Focus Band always activates on a KO-ing hit.
    // Target should survive at 1 HP.
    let pkmn = battle.get_pokemon(target);
    assert!(
        !pkmn.fainted && pkmn.hp > 0,
        "Focus Band should prevent KO under force_max (hp={}, fainted={})",
        pkmn.hp,
        pkmn.fainted
    );
    assert_eq!(pkmn.hp, 1, "Focus Band survives at 1 HP");
}

#[test]
fn tidy_up_boosts_user_and_removes_substitutes_and_hazards() {
    let mut battle = make_battle(
        build_set("Maushold", "technician", &["tidyup"]),
        build_set("Appletun", "thickfat", &["protect"]),
    );
    let user = PokemonHandle::new(0, 0);
    let foe = PokemonHandle::new(1, 0);
    let mut substitute = EffectState::new(Id::new("substitute"));
    substitute.set("hp", champions_engine::effect::EffectValue::Int(24));
    battle
        .get_pokemon_mut(user)
        .volatiles
        .insert(Id::new("substitute"), substitute.clone());
    battle
        .get_pokemon_mut(foe)
        .volatiles
        .insert(Id::new("substitute"), substitute);
    battle.sides[0]
        .side_conditions
        .insert(Id::new("spikes"), EffectState::new(Id::new("spikes")));
    battle.sides[1].side_conditions.insert(
        Id::new("stealthrock"),
        EffectState::new(Id::new("stealthrock")),
    );

    let branches = generate_instructions_from_choices(
        &mut battle,
        user,
        &ChoiceKind::move_simple(Id::new("tidyup")),
        foe,
        &ChoiceKind::Pass,
        &BranchConfig::deterministic(),
    );
    let branch = &branches[0].instruction_list;

    assert!(branch.iter().any(|inst| matches!(
        inst,
        champions_engine::instruction::Instruction::SetBoosts { pokemon, new, .. }
            if *pokemon == user && new.atk == 1 && new.spe == 1
    )));
    for handle in [user, foe] {
        assert!(branch.iter().any(|inst| matches!(
            inst,
            champions_engine::instruction::Instruction::RemoveVolatile { pokemon, id, .. }
                if *pokemon == handle && id.as_str() == "substitute"
        )));
    }
    assert!(branch.iter().any(|inst| matches!(
        inst,
        champions_engine::instruction::Instruction::SetSideCondition { side, id, new, .. }
            if *side == 0 && id.as_str() == "spikes" && new.is_none()
    )));
    assert!(branch.iter().any(|inst| matches!(
        inst,
        champions_engine::instruction::Instruction::SetSideCondition { side, id, new, .. }
            if *side == 1 && id.as_str() == "stealthrock" && new.is_none()
    )));
}

#[test]
fn purifying_salt_blocks_thunder_wave() {
    let battle = make_battle(
        build_set("Farigiraf", "trace", &["thunderwave"]),
        build_set("Garganacl", "purifyingsalt", &["pound"]),
    );
    let attacker = PokemonHandle::new(0, 0);
    let defender = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &battle,
        attacker,
        defender,
        &Id::new("thunderwave"),
        &BranchConfig::deterministic(),
    );

    assert!(branches
        .iter()
        .all(|branch| branch.instruction_list.iter().all(|inst| {
            !matches!(
                inst,
                champions_engine::instruction::Instruction::SetStatus { pokemon, .. } if *pokemon == defender
            )
        })));
}

#[test]
fn trick_room_duration_one_still_inverts_singles_order() {
    let mut battle = make_battle(
        build_set("Farigiraf", "trace", &["thunderwave"]),
        build_set("Pidgeot", "keeneye", &["pound"]),
    );
    let slow = PokemonHandle::new(0, 0);
    let fast = PokemonHandle::new(1, 0);

    let mut trick_room = EffectState::default();
    trick_room.id = Id::new("trickroom");
    trick_room.duration = Some(1);
    battle
        .field
        .pseudo_weather
        .insert(Id::new("trickroom"), trick_room);

    let branches = generate_instructions_from_move_pair(
        &mut battle,
        slow,
        &Id::new("thunderwave"),
        fast,
        &Id::new("pound"),
        &BranchConfig::deterministic(),
    );
    assert_eq!(branches.len(), 1, "expected deterministic harness branch");

    let branch = &branches[0].instruction_list;
    assert!(
        branch.iter().any(|inst| matches!(
            inst,
            champions_engine::instruction::Instruction::SetStatus { pokemon, new_status, .. }
                if *pokemon == fast && *new_status == StatusCondition::Par
        )),
        "the slower user should still move first on Trick Room's final turn"
    );
    assert!(
        !branch.iter().any(|inst| matches!(
            inst,
            champions_engine::instruction::Instruction::Damage { pokemon, .. } if *pokemon == slow
        )),
        "the faster target should be fully paralyzed before it can move"
    );
}

#[test]
fn quash_reorders_turn_so_target_moves_after_ally_attacker() {
    // Tinkaton Quashes Toxicroak so Torkoal's Burning Jealousy resolves before
    // Toxicroak's Encore. Instruction ordering puts damage on Toxicroak before
    // Encore's AddVolatile on Torkoal, observable even if Toxicroak survives.
    let mut battle = make_doubles_battle(
        vec![
            build_set("Torkoal", "drought", &["burningjealousy"]),
            build_set("Tinkaton", "moldbreaker", &["quash"]),
        ],
        vec![
            build_set("Toxicroak", "dryskin", &["encore"]),
            build_set("Tsareena", "queenlymajesty", &["sunnyday"]),
        ],
    );
    let torkoal = PokemonHandle::new(0, 0);
    battle.get_pokemon_mut(torkoal).last_move = Some(Id::new("burningjealousy"));

    let burning = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("burningjealousy"),
        target_loc: 1,
            mechanic: None,
    };
    let quash = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("quash"),
        target_loc: 1,
            mechanic: None,
    };
    let encore = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("encore"),
        target_loc: -1,
            mechanic: None,
    };
    let sunnyday = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("sunnyday"),
        target_loc: 0,
            mechanic: None,
    };

    let branches = generate_instructions_from_doubles_choices(
        &mut battle,
        [&burning, &quash],
        [&encore, &sunnyday],
        &BranchConfig::deterministic(),
    );
    assert_eq!(branches.len(), 1);

    let toxicroak = PokemonHandle::new(1, 0);
    let branch = &branches[0].instruction_list;

    // Locate the first Burning Jealousy damage on Toxicroak and the Encore
    // AddVolatile on Torkoal. Quash demotes Toxicroak to last, so the damage
    // must precede Encore's volatile.
    let damage_idx = branch
        .iter()
        .position(|inst| matches!(
            inst,
            champions_engine::instruction::Instruction::Damage { pokemon, amount }
                if *pokemon == toxicroak && *amount > 0
        ));
    let encore_idx = branch
        .iter()
        .position(|inst| matches!(
            inst,
            champions_engine::instruction::Instruction::AddVolatile { pokemon, id, .. }
                if *pokemon == torkoal && id.as_str() == "encore"
        ));

    match (damage_idx, encore_idx) {
        (Some(d), Some(e)) => assert!(
            d < e,
            "Burning Jealousy damage must precede Encore after Quash demotes Toxicroak to last"
        ),
        (Some(_), None) => {
            // Toxicroak fainted or failed Encore — also consistent with Quash
            // firing before Toxicroak's action.
        }
        other => panic!("expected damage on Toxicroak, got {:?}", other),
    }
}

#[test]
fn rapid_spin_removes_hazards_from_users_side_on_hit() {
    // PS's Rapid Spin clears Stealth Rock / Spikes / Toxic Spikes / Sticky
    // Web / G-Max Steelsurge from the user's side in onAfterHit. Rust was
    // missing the hazard sweep; only the Spe+1 secondary was wired up.
    let mut battle = make_battle(
        build_set("Tsareena", "queenlymajesty", &["rapidspin"]),
        build_set("Tinkaton", "moldbreaker", &["rocksmash"]),
    );
    let spinner = PokemonHandle::new(0, 0);
    let defender = PokemonHandle::new(1, 0);
    battle.sides[spinner.side].side_conditions.insert(
        Id::new("stealthrock"),
        EffectState::new(Id::new("stealthrock")),
    );

    let branches = generate_hit_outcomes(
        &battle,
        spinner,
        defender,
        &Id::new("rapidspin"),
        &BranchConfig::deterministic(),
    );
    let cleared = branches.iter().any(|branch| {
        branch.instruction_list.iter().any(|inst| matches!(
            inst,
            Instruction::SetSideCondition { side, id, old: Some(_), new: None }
                if *side == spinner.side && id.as_str() == "stealthrock"
        ))
    });
    assert!(
        cleared,
        "Rapid Spin must clear Stealth Rock from the user's side after a successful hit"
    );
}

#[test]
fn magic_room_end_consumes_mago_berry_when_hp_is_under_threshold() {
    // Mago Berry is suppressed while Magic Room is active. When Magic Room
    // ends (user re-uses the move), PS runs the Update event which eats the
    // berry if the holder is at or below 1/4 HP. Rust's harness wiring
    // should mirror that: the berry must consume and heal immediately when
    // the pseudo-weather clears.
    let mut battle = make_battle(
        build_set("Delphox", "magician", &["magicroom"]),
        build_set("Darkrai", "baddreams", &["protect"]),
    );
    let user = PokemonHandle::new(0, 0);
    battle.get_pokemon_mut(user).item = Id::new("magoberry");
    battle.get_pokemon_mut(user).hp = battle.get_pokemon(user).maxhp / 4 - 1;
    // Activate Magic Room so the move-end path toggles it off.
    let mut mr_state = EffectState::default();
    mr_state.id = Id::new("magicroom");
    mr_state.duration = Some(5);
    battle
        .field
        .pseudo_weather
        .insert(Id::new("magicroom"), mr_state);

    let branches = generate_hit_outcomes(
        &battle,
        user,
        user,
        &Id::new("magicroom"),
        &BranchConfig::deterministic(),
    );
    let branch = branches
        .iter()
        .max_by(|a, b| a.percentage.partial_cmp(&b.percentage).unwrap())
        .expect("at least one branch");

    let consumed_berry = branch.instruction_list.iter().any(|inst| matches!(
        inst,
        Instruction::SetItem { pokemon, old_item, new_item, .. }
            if *pokemon == user
                && old_item.as_str() == "magoberry"
                && new_item.as_str() == ""
    ));
    let healed = branch.instruction_list.iter().any(|inst| matches!(
        inst,
        Instruction::Heal { pokemon, amount } if *pokemon == user && *amount > 0
    ));
    assert!(
        consumed_berry,
        "Magic Room ending must consume Mago Berry when holder is below 1/4 HP"
    );
    assert!(
        healed,
        "Magic Room ending must heal the holder from the consumed Mago Berry"
    );
}

#[test]
fn focus_punch_lost_focus_branch_does_not_deduct_pp_or_set_last_move() {
    // PS aborts Focus Punch in `beforeMoveCallback`, which runs before
    // `deductPP` and before `lastMove` is written. The generated branch for
    // a lost-focus turn should emit neither DeductPP nor SetLastMove so that
    // Encore's onTry check (read against `lastMove`) correctly fails next
    // turn and PP parity holds.
    let mut battle = make_battle(
        build_set("Tyranitar", "sandstream", &["focuspunch"]),
        build_set("Victreebel", "chlorophyll", &["bugbite"]),
    );
    let user = PokemonHandle::new(0, 0);

    let mut focuspunch_state = champions_engine::effect::EffectState::default();
    focuspunch_state.id = Id::new("focuspunch");
    focuspunch_state.set("lostFocus", champions_engine::effect::EffectValue::Bool(true));
    battle
        .get_pokemon_mut(user)
        .volatiles
        .insert(Id::new("focuspunch"), focuspunch_state);

    let branches = generate_hit_outcomes(
        &battle,
        user,
        PokemonHandle::new(1, 0),
        &Id::new("focuspunch"),
        &BranchConfig::deterministic(),
    );

    assert!(
        !branches.iter().any(|branch| {
            branch
                .instruction_list
                .iter()
                .any(|inst| matches!(inst, Instruction::DeductPP { pokemon, .. } if *pokemon == user))
        }),
        "Focus Punch lost-focus fail must not emit DeductPP"
    );
    assert!(
        !branches.iter().any(|branch| {
            branch.instruction_list.iter().any(|inst| matches!(
                inst,
                Instruction::SetLastMove { pokemon, new, .. }
                    if *pokemon == user && new.as_ref().is_some_and(|m| m.as_str() == "focuspunch")
            ))
        }),
        "Focus Punch lost-focus fail must not emit SetLastMove"
    );
}

#[test]
fn protean_skips_type_change_when_counter_fails_on_try() {
    // Greninja's Protean fires in PS `onPrepareHit`, which never runs when a
    // move fails earlier (Counter with no incoming physical damage). The type
    // change must not emit on a failed-onTry Counter, so a subsequent Dark
    // Pulse still gets STAB off Greninja's original Dark type.
    let battle = make_battle(
        build_set("Greninja", "protean", &["counter", "darkpulse"]),
        build_set("Heliolisk", "sandveil", &["charge"]),
    );
    let greninja = PokemonHandle::new(0, 0);
    let heliolisk = PokemonHandle::new(1, 0);

    let branches = generate_hit_outcomes(
        &battle,
        greninja,
        heliolisk,
        &Id::new("counter"),
        &BranchConfig::deterministic(),
    );

    let emits_type_change = branches.iter().any(|branch| {
        branch.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                champions_engine::instruction::Instruction::SetTypes { pokemon, .. }
                    if *pokemon == greninja
            )
        })
    });
    assert!(
        !emits_type_change,
        "Protean must not change type when Counter fails its onTry check"
    );

    let emits_libero_volatile = branches.iter().any(|branch| {
        branch.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                champions_engine::instruction::Instruction::AddVolatile { pokemon, id, .. }
                    if *pokemon == greninja && id.as_str() == "libero"
            )
        })
    });
    assert!(
        !emits_libero_volatile,
        "Protean must not mark its once-per-switch volatile on a failed Counter"
    );
    let _ = battle; // silence unused warning when macro expands
}

#[test]
fn leaf_guard_blocks_secondary_burn_under_sun() {
    use champions_engine::types::Weather;
    let mut battle = make_battle(
        build_set("Typhlosion", "flashfire", &["lavaplume"]),
        build_set("Tsareena", "leafguard", &["splash"]),
    );
    battle.field.weather = Weather::SunnyDay;
    battle.field.weather_state = EffectState::default();
    let typh = PokemonHandle::new(0, 0);
    let tsa = PokemonHandle::new(1, 0);

    let branches = generate_instructions_from_move_pair(
        &mut battle,
        typh,
        &Id::new("lavaplume"),
        tsa,
        &Id::new("splash"),
        &BranchConfig::deterministic(),
    );

    let any_burn = branches.iter().any(|branch| {
        branch.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                Instruction::SetStatus { pokemon, new_status: StatusCondition::Brn, .. }
                    if *pokemon == tsa
            )
        })
    });
    assert!(
        !any_burn,
        "Leaf Guard must block the secondary burn on a Grass-type target while the sun is up"
    );
}

#[test]
fn spit_up_consumes_stockpile_even_when_target_protected() {
    let mut battle = make_battle(
        build_set("Pelipper", "drizzle", &["spitup", "stockpile"]),
        build_set("Oranguru", "innerfocus", &["protect"]),
    );
    let pelipper = PokemonHandle::new(0, 0);
    // Seed an existing Stockpile volatile with layer=1 and a -1 def/spd
    // counter so that Spit Up's onEnd has something to remove.
    let mut sp_state = champions_engine::effect::EffectState::default();
    sp_state.id = Id::new("stockpile");
    sp_state.set("layers", champions_engine::effect::EffectValue::Int(1));
    sp_state.set("def", champions_engine::effect::EffectValue::Int(-1));
    sp_state.set("spd", champions_engine::effect::EffectValue::Int(-1));
    battle
        .get_pokemon_mut(pelipper)
        .volatiles
        .insert(Id::new("stockpile"), sp_state);
    battle.get_pokemon_mut(pelipper).boosts.def = 1;
    battle.get_pokemon_mut(pelipper).boosts.spd = 1;

    let branches = generate_instructions_from_move_pair(
        &mut battle,
        pelipper,
        &Id::new("spitup"),
        PokemonHandle::new(1, 0),
        &Id::new("protect"),
        &BranchConfig::deterministic(),
    );

    let consumed = branches.iter().any(|branch| {
        branch.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                Instruction::RemoveVolatile { pokemon, id, .. }
                    if *pokemon == pelipper && id.as_str() == "stockpile"
            )
        })
    });
    assert!(
        consumed,
        "Spit Up must still consume the Stockpile volatile when the target is protected"
    );
}

#[test]
fn stealth_rock_fires_when_both_foe_actives_fainted_earlier_in_turn() {
    // In doubles, when an earlier move KO's both foe actives in the same
    // turn, a later Stealth Rock from the foe side's second attacker must
    // still attach the side condition. PS processes the move; Rust was
    // bailing out of the per-move loop because targets.is_empty() and
    // falling into the no-target path.
    let mut battle = make_doubles_battle(
        vec![
            build_set("Tsareena", "sweetveil", &["splash"]),
            build_set("Typhlosion", "flashfire", &["splash"]),
        ],
        vec![
            build_set("Tyranitar", "sandstream", &["earthquake"]),
            build_set("Tyrantrum", "rockhead", &["stealthrock"]),
        ],
    );
    // KO both P1 actives directly before executing the turn so the move
    // queue sees an empty live-foes list for Tyrantrum's stealthrock.
    for idx in [0, 1] {
        let h = PokemonHandle::new(0, idx);
        battle.get_pokemon_mut(h).hp = 0;
        battle.get_pokemon_mut(h).fainted = true;
    }

    let splash = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("splash"),
        target_loc: 0,
            mechanic: None,
    };
    let stealthrock = champions_engine::engine::SlotAction::Move {
        move_id: Id::new("stealthrock"),
        target_loc: 0,
            mechanic: None,
    };
    let pass = champions_engine::engine::SlotAction::Pass;
    let branches = generate_instructions_from_doubles_choices(
        &mut battle,
        [&pass, &pass],
        [&splash, &stealthrock],
        &BranchConfig::deterministic(),
    );

    let sets_sr = branches.iter().any(|branch| {
        branch.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                champions_engine::instruction::Instruction::SetSideCondition { side, id, new: Some(_), .. }
                    if *side == 0 && id.as_str() == "stealthrock"
            )
        })
    });
    assert!(
        sets_sr,
        "Stealth Rock must attach to the foe side even when both opposing actives are already fainted"
    );
}

#[test]
fn salac_berry_fires_mid_multihit_when_threshold_crossed() {
    let mut battle = make_battle(
        build_set("Toucannon", "skilllink", &["rockblast"]),
        build_set("Tauros-Paldea-Combat", "intimidate", &["splash"]),
    );
    let toucannon = PokemonHandle::new(0, 0);
    let tauros = PokemonHandle::new(1, 0);
    battle.get_pokemon_mut(tauros).item = Id::new("salacberry");
    // Drop Tauros to 35% HP so Rock Blast's 5 hits will cross the
    // 25% pinch threshold mid-sequence.
    let maxhp = battle.get_pokemon(tauros).maxhp;
    let seeded_hp = (maxhp * 35) / 100;
    battle.get_pokemon_mut(tauros).hp = seeded_hp;

    let branches = generate_instructions_from_move_pair(
        &mut battle,
        toucannon,
        &Id::new("rockblast"),
        tauros,
        &Id::new("splash"),
        &BranchConfig::deterministic(),
    );

    let consumed_salac = branches.iter().any(|branch| {
        branch.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                Instruction::SetItem { pokemon, old_item, .. }
                    if *pokemon == tauros && old_item.as_str() == "salacberry"
            )
        })
    });
    assert!(
        consumed_salac,
        "Salac Berry must fire during a multi-hit move once the holder crosses 25% HP"
    );
}

#[test]
fn worry_seed_sets_insomnia_on_target() {
    let mut battle = make_battle(
        build_set("Venusaur", "overgrow", &["worryseed"]),
        build_set("Vivillon", "shielddust", &["stringshot"]),
    );
    let venu = PokemonHandle::new(0, 0);
    let viv = PokemonHandle::new(1, 0);
    let branches = generate_instructions_from_move_pair(
        &mut battle,
        venu,
        &Id::new("worryseed"),
        viv,
        &Id::new("stringshot"),
        &BranchConfig::deterministic(),
    );

    let flips_to_insomnia = branches.iter().any(|branch| {
        branch.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                Instruction::SetAbility { pokemon, new, .. }
                    if *pokemon == viv && new.as_str() == "insomnia"
            )
        })
    });
    assert!(
        flips_to_insomnia,
        "Worry Seed should overwrite the target's ability with Insomnia"
    );
}

#[test]
fn memento_faints_user_even_when_boosts_blocked_by_clear_amulet() {
    let mut battle = make_battle(
        build_set("Pichu", "static", &["memento"]),
        build_set("Charizard", "blaze", &["stringshot"]),
    );
    let pichu = PokemonHandle::new(0, 0);
    let charizard = PokemonHandle::new(1, 0);
    battle.get_pokemon_mut(charizard).item = Id::new("clearamulet");

    let branches = generate_instructions_from_move_pair(
        &mut battle,
        pichu,
        &Id::new("memento"),
        charizard,
        &Id::new("stringshot"),
        &BranchConfig::deterministic(),
    );

    let user_faints = branches.iter().any(|branch| {
        branch.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                Instruction::SetFainted { pokemon, new_fainted: true, .. }
                    if *pokemon == pichu
            )
        })
    });
    assert!(
        user_faints,
        "Memento must faint the user even when Clear Amulet blocks the stat drops"
    );
}

#[test]
fn misty_terrain_blocks_toxic_orb_self_inflict_on_grounded_holder() {
    use champions_engine::engine::generate_end_of_turn_instructions;
    use champions_engine::instruction::StateInstructions;
    let mut battle = make_battle(
        build_set("Milotic", "cutecharm", &["surf"]),
        build_set("Meowstic", "infiltrator", &["mistyterrain"]),
    );
    let milotic = PokemonHandle::new(0, 0);
    battle.get_pokemon_mut(milotic).item = Id::new("toxicorb");
    battle.field.terrain = Terrain::MistyTerrain;
    battle.field.terrain_state = EffectState::default();

    let mut si = StateInstructions::new();
    generate_end_of_turn_instructions(&battle, &mut si);
    let sets_tox = si.instruction_list.iter().any(|inst| {
        matches!(
            inst,
            Instruction::SetStatus { pokemon, new_status: StatusCondition::Tox, .. }
                if *pokemon == milotic
        )
    });
    assert!(
        !sets_tox,
        "Toxic Orb must not badly poison its grounded holder while Misty Terrain is active"
    );
}

#[test]
fn partial_trap_residual_skipped_when_source_faints_to_burn_earlier_in_turn() {
    use champions_engine::effect::EffectValue;
    use champions_engine::engine::generate_end_of_turn_instructions;
    use champions_engine::instruction::StateInstructions;

    let mut battle = make_battle(
        build_set("Steelix", "rockhead", &["bind"]),
        build_set("Talonflame", "flamebody", &["flamecharge"]),
    );
    let steelix = PokemonHandle::new(0, 0);
    let talon = PokemonHandle::new(1, 0);

    // Steelix holds the partial trap on Talonflame but will faint to burn
    // residual (HP <= 1/16 maxhp) before the trap's onResidualOrder 13.
    battle.get_pokemon_mut(steelix).hp = 4;
    battle.get_pokemon_mut(steelix).status = StatusCondition::Brn;

    let mut pt_state = EffectState::default();
    pt_state
        .data_mut().insert("source_side".to_string(), EffectValue::Int(0));
    pt_state
        .data_mut().insert("source_index".to_string(), EffectValue::Int(0));
    pt_state
        .data_mut().insert("boundDivisor".to_string(), EffectValue::Int(8));
    pt_state.duration = Some(4);
    battle
        .get_pokemon_mut(talon)
        .volatiles
        .insert(Id::new("partiallytrapped"), pt_state);

    let mut si = StateInstructions::new();
    generate_end_of_turn_instructions(&battle, &mut si);

    let talon_maxhp = battle.get_pokemon(talon).maxhp;
    let trap_divisor = 8;
    let trap_dmg = (talon_maxhp / trap_divisor).max(1);
    let trap_damage_booked = si.instruction_list.iter().any(|inst| matches!(
        inst,
        Instruction::Damage { pokemon, amount }
            if *pokemon == talon && *amount == trap_dmg
    ));
    assert!(
        !trap_damage_booked,
        "Partial-trap residual must not damage target when the source is about to faint from its own burn this turn"
    );
}

#[test]
fn misty_terrain_blocks_static_paralysis_on_grounded_attacker() {
    let mut battle = make_battle(
        build_set("Rampardos", "moldbreaker", &["crunch"]),
        build_set("Pikachu", "static", &["thunderbolt"]),
    );
    let rampardos = PokemonHandle::new(0, 0);
    let pikachu = PokemonHandle::new(1, 0);
    battle.field.terrain = Terrain::MistyTerrain;
    battle.field.terrain_state = EffectState::default();

    let branches = generate_instructions_from_move_pair(
        &mut battle,
        rampardos,
        &Id::new("crunch"),
        pikachu,
        &Id::new("thunderbolt"),
        &BranchConfig::deterministic(),
    );

    let paralyzes_attacker = branches.iter().any(|branch| {
        branch.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                Instruction::SetStatus { pokemon, new_status: StatusCondition::Par, .. }
                    if *pokemon == rampardos
            )
        })
    });
    assert!(
        !paralyzes_attacker,
        "Misty Terrain must protect the grounded attacker from Static's contact paralysis"
    );
}

#[test]
fn burn_up_deducts_pp_when_user_is_no_longer_fire_type() {
    let mut battle = make_battle(
        build_set("Typhlosion-Hisui", "frisk", &["burnup", "dig"]),
        build_set("Chimecho", "levitate", &["sleeptalk"]),
    );
    let user = PokemonHandle::new(0, 0);
    let target = PokemonHandle::new(1, 0);

    // Strip Fire so Burn Up's onTry condition fails, mirroring the
    // post-first-use state when the user has already shed Fire type.
    battle.get_pokemon_mut(user).types = smallvec::SmallVec::<[champions_engine::types::PokemonType; 2]>::from_slice(&[champions_engine::types::PokemonType::Ghost]);

    let branches = generate_instructions_from_move_pair(
        &mut battle,
        user,
        &Id::new("burnup"),
        target,
        &Id::new("sleeptalk"),
        &BranchConfig::deterministic(),
    );

    let burnup_slot = battle
        .get_pokemon(user)
        .move_slots
        .iter()
        .position(|m| m.id.as_str() == "burnup")
        .expect("burnup slot");

    let deducts_pp = branches.iter().any(|branch| {
        branch.instruction_list.iter().any(|inst| matches!(
            inst,
            Instruction::DeductPP { pokemon, move_index, amount }
                if *pokemon == user && *move_index == burnup_slot && *amount == 1
        ))
    });
    assert!(
        deducts_pp,
        "Burn Up should still cost PP when it fails because the user has lost its Fire type"
    );
}

#[test]
fn dual_typed_tera_grants_2x_stab() {
    // PS: terastallizing into a type that matches one of your original types
    // produces a 2.0x dual-typed STAB (battle-actions.ts:1797). Charizard is
    // Fire/Flying and teras into Fire — Fire moves should hit at 2.0x STAB,
    // i.e. ~1.33x harder than the regular 1.5x retained-tera STAB case.
    let battle = {
        let mut b = make_battle(
            build_set("Charizard", "blaze", &["flamethrower"]),
            build_set("Walrein", "thickfat", &["sleeptalk"]),
        );
        // Tera into Fire — matches an original type, should be 2.0x STAB.
        let p = PokemonHandle::new(0, 0);
        b.get_pokemon_mut(p).terastallized = Some(champions_engine::types::PokemonType::Fire);
        b.get_pokemon_mut(p).types = smallvec::SmallVec::<[champions_engine::types::PokemonType; 2]>::from_slice(&[champions_engine::types::PokemonType::Fire]);
        b
    };
    let attacker = PokemonHandle::new(0, 0);
    let defender = PokemonHandle::new(1, 0);
    let (dual_min, _) = calc_damage_range(&battle, attacker, defender, &Id::new("flamethrower"))
        .expect("flamethrower should have a damage range");

    // Compare against a non-tera Charizard (1.5x STAB) for the same matchup.
    let plain = make_battle(
        build_set("Charizard", "blaze", &["flamethrower"]),
        build_set("Walrein", "thickfat", &["sleeptalk"]),
    );
    let (plain_min, _) = calc_damage_range(&plain, attacker, defender, &Id::new("flamethrower"))
        .expect("plain flamethrower damage");

    // 2.0 / 1.5 = 1.333…; allow some integer-rounding tolerance.
    let ratio = dual_min as f64 / plain_min as f64;
    assert!(
        (1.30..=1.40).contains(&ratio),
        "dual-typed tera STAB ratio {ratio} (dual={dual_min}, plain={plain_min}) should be ~1.33"
    );
}

#[test]
fn retained_tera_stab_is_15x_for_original_type() {
    // Tera into a type that does NOT match an original type. The original
    // type still gets retained STAB (1.5x). Pikachu (Electric) teras into
    // Water — a Thunderbolt should still get 1.5x STAB despite the type
    // change.
    let battle = {
        let mut b = make_battle(
            build_set("Pikachu", "static", &["thunderbolt"]),
            build_set("Walrein", "thickfat", &["sleeptalk"]),
        );
        let p = PokemonHandle::new(0, 0);
        b.get_pokemon_mut(p).terastallized = Some(champions_engine::types::PokemonType::Water);
        b.get_pokemon_mut(p).types = smallvec::SmallVec::<[champions_engine::types::PokemonType; 2]>::from_slice(&[champions_engine::types::PokemonType::Water]);
        b
    };
    let plain = make_battle(
        build_set("Pikachu", "static", &["thunderbolt"]),
        build_set("Walrein", "thickfat", &["sleeptalk"]),
    );

    let (tera_min, _) = calc_damage_range(
        &battle,
        PokemonHandle::new(0, 0),
        PokemonHandle::new(1, 0),
        &Id::new("thunderbolt"),
    )
    .expect("tera flamethrower damage");
    let (plain_min, _) = calc_damage_range(
        &plain,
        PokemonHandle::new(0, 0),
        PokemonHandle::new(1, 0),
        &Id::new("thunderbolt"),
    )
    .expect("plain flamethrower damage");

    // Retained STAB (1.5x) should match the non-tera 1.5x. Equal min damage.
    assert_eq!(
        tera_min, plain_min,
        "retained-tera STAB on original-type move should equal pre-tera STAB"
    );
}

#[test]
fn toxic_chain_badly_poisons_target_on_damaging_hit() {
    // PS data/abilities.ts: Toxic Chain has 30% chance to badly poison
    // target on damaging hit. With force_max_damage=true, the chance is
    // forced to 100%, so a damaging move from a Toxic-Chain user always
    // tox's a non-immune target.
    let mut battle = make_battle(
        build_set("Pecharunt", "toxicchain", &["pound"]),
        build_set("Pikachu", "static", &["sleeptalk"]),
    );
    battle.force_max_damage = true;
    let attacker = PokemonHandle::new(0, 0);
    let target = PokemonHandle::new(1, 0);

    let branches = generate_instructions_from_move_pair(
        &mut battle,
        attacker,
        &Id::new("pound"),
        target,
        &Id::new("sleeptalk"),
        &BranchConfig::deterministic(),
    );

    let toxes_target = branches.iter().any(|branch| {
        branch.instruction_list.iter().any(|inst| matches!(
            inst,
            Instruction::SetStatus { pokemon, new_status: StatusCondition::Tox, .. }
                if *pokemon == target
        ))
    });
    assert!(
        toxes_target,
        "Toxic Chain should badly poison the target on a damaging move hit"
    );
}

#[test]
fn maxguard_volatile_clears_at_end_of_turn() {
    // Iter 11 fix: max guard is a single-turn protect-style volatile.
    // PS marks it duration=1; the engine's clear_per_turn_volatiles pass
    // owns the removal. Without it, maxguard persists turn after turn
    // and keeps blocking damaging moves indefinitely.
    use champions_engine::effect::EffectState;
    use champions_engine::id::Id;
    use champions_engine::instruction::StateInstructions;

    let mut battle = make_battle(
        build_set("Pikachu", "static", &["sleeptalk"]),
        build_set("Charmander", "blaze", &["sleeptalk"]),
    );

    // Place a maxguard volatile on the defender as if Max Guard had just
    // been used. The protect cleanup pass runs at end-of-turn and must
    // remove the volatile.
    let target = PokemonHandle::new(1, 0);
    battle
        .get_pokemon_mut(target)
        .volatiles
        .insert(Id::new("maxguard"), EffectState::new(Id::new("maxguard")));

    // Run the end-of-turn pass directly. clear_per_turn_volatiles owns
    // single-turn protect-style volatiles; if "maxguard" is missing
    // from its list, the volatile leaks past the turn it was set.
    let mut si = StateInstructions::new();
    champions_engine::engine::generate_end_of_turn_instructions(&battle, &mut si);

    let removes_maxguard = si.instruction_list.iter().any(|inst| matches!(
        inst,
        Instruction::RemoveVolatile { id, pokemon, .. }
            if id.as_str() == "maxguard" && *pokemon == target
    ));
    assert!(
        removes_maxguard,
        "maxguard volatile should be removed by clear_per_turn_volatiles at end of turn"
    );
}

#[test]
fn dynamax_volatile_decrements_each_end_of_turn() {
    // Iter 3+: dynamax is in TICKED so the engine's volatile-duration
    // tick decrements `state.duration` each end-of-turn. Without that,
    // a Dynamaxed pokemon stays at +HP forever and never restores on
    // expiry.
    use champions_engine::effect::{EffectState, EffectValue};
    use champions_engine::id::Id;
    use champions_engine::instruction::StateInstructions;

    let mut battle = make_battle(
        build_set("Pikachu", "static", &["sleeptalk"]),
        build_set("Charmander", "blaze", &["sleeptalk"]),
    );

    let target = PokemonHandle::new(1, 0);
    let mut state = EffectState::new(Id::new("dynamax"));
    state.duration = Some(3);
    state.set("original_maxhp", EffectValue::Int(150));
    battle
        .get_pokemon_mut(target)
        .volatiles
        .insert(Id::new("dynamax"), state);

    let mut si = StateInstructions::new();
    champions_engine::engine::generate_end_of_turn_instructions(&battle, &mut si);

    // Tick path emits Remove + Add to mutate duration in the immutable
    // model. Confirm both fire and the new duration is 2.
    let removes = si.instruction_list.iter().any(|inst| matches!(
        inst,
        Instruction::RemoveVolatile { id, pokemon, .. }
            if id.as_str() == "dynamax" && *pokemon == target
    ));
    let new_dur = si.instruction_list.iter().find_map(|inst| match inst {
        Instruction::AddVolatile { id, state, pokemon } if id.as_str() == "dynamax" && *pokemon == target => {
            state.duration
        }
        _ => None,
    });
    assert!(removes, "expected RemoveVolatile{{dynamax}} from duration tick");
    assert_eq!(
        new_dur,
        Some(2),
        "dynamax duration should decrement from 3 to 2 each end-of-turn"
    );
}
