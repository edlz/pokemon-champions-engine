use champions_engine::battle::Battle;
use champions_engine::data_loader;
use champions_engine::effect::{EffectState, EffectValue};
use champions_engine::engine::{ChoiceKind, SlotAction};
use champions_engine::id::Id;
use champions_engine::legal_actions::{enumerate_legal_actions, LegalActions};
use champions_engine::test_helpers::{build_set, EvSpread, TeamEntry};
use champions_engine::stats::calc_pp;
use champions_engine::types::{GameType, SideId};

fn make_entry(species: &str, ability: &str, item: &str, moves: &[&str]) -> TeamEntry {
    TeamEntry {
        species: species.to_string(),
        ability: ability.to_string(),
        item: item.to_string(),
        moves: moves.iter().map(|s| s.to_string()).collect(),
        nature: "Adamant".to_string(),
        evs: EvSpread::default(),
        gender: String::new(),
        tera_type: None,
        dynamax_level: None,
        gigantamax: false,
    }
}

fn init_battle(battle: &mut Battle) {
    let slots = match battle.game_type {
        GameType::Doubles => 2,
        _ => 1,
    };
    // Collect move data per pokemon before mutating (avoids borrow conflict with dex)
    let move_data_all: Vec<Vec<Vec<_>>> = battle
        .sides
        .iter()
        .map(|side| {
            side.pokemon
                .iter()
                .map(|pkmn| {
                    pkmn.set
                        .move_ids()
                        .iter()
                        .filter_map(|id| battle.dex.get_move(id).cloned())
                        .collect()
                })
                .collect()
        })
        .collect();

    for side_idx in 0..battle.sides.len() {
        battle.sides[side_idx].active = (0..slots)
            .map(|i| {
                if i < battle.sides[side_idx].pokemon.len() {
                    Some(i)
                } else {
                    None
                }
            })
            .collect();
        let pkmn_count = battle.sides[side_idx].pokemon.len();
        for i in 0..pkmn_count {
            let pkmn = &mut battle.sides[side_idx].pokemon[i];
            pkmn.is_active = i < slots;
            let base = &pkmn.species.base_stats;
            let level = pkmn.level as u32;
            pkmn.maxhp = ((2 * base.hp as u32 + 31) * level / 100) + level + 10;
            pkmn.hp = pkmn.maxhp;
            pkmn.stats.hp = pkmn.maxhp as u16;
            pkmn.stats.atk = (((2 * base.atk as u32 + 31) * level / 100) + 5) as u16;
            pkmn.stats.def = (((2 * base.def as u32 + 31) * level / 100) + 5) as u16;
            pkmn.stats.spa = (((2 * base.spa as u32 + 31) * level / 100) + 5) as u16;
            pkmn.stats.spd = (((2 * base.spd as u32 + 31) * level / 100) + 5) as u16;
            pkmn.stats.spe = (((2 * base.spe as u32 + 31) * level / 100) + 5) as u16;
            pkmn.init_move_slots(&move_data_all[side_idx][i], calc_pp);
        }
    }
}

fn setup_singles(p1: &[TeamEntry], p2: &[TeamEntry]) -> Battle {
    let mut battle = champions_engine::battle::create_champions_battle(GameType::Singles, None);
    let data_dir = data_loader::find_data_dir().expect("engine data dir");
    data_loader::load_champions_data(&mut battle.dex, &data_dir);

    let p1_sets: Vec<_> = p1.iter().map(|e| build_set(e, &battle.dex, 50)).collect();
    let p2_sets: Vec<_> = p2.iter().map(|e| build_set(e, &battle.dex, 50)).collect();

    battle.set_player(SideId::P1, "P1".to_string(), p1_sets);
    battle.set_player(SideId::P2, "P2".to_string(), p2_sets);
    battle.start();
    init_battle(&mut battle);
    battle
}

fn setup_doubles(p1: &[TeamEntry], p2: &[TeamEntry]) -> Battle {
    let mut battle = champions_engine::battle::create_champions_battle(GameType::Doubles, None);
    let data_dir = data_loader::find_data_dir().expect("engine data dir");
    data_loader::load_champions_data(&mut battle.dex, &data_dir);

    let p1_sets: Vec<_> = p1.iter().map(|e| build_set(e, &battle.dex, 50)).collect();
    let p2_sets: Vec<_> = p2.iter().map(|e| build_set(e, &battle.dex, 50)).collect();

    battle.set_player(SideId::P1, "P1".to_string(), p1_sets);
    battle.set_player(SideId::P2, "P2".to_string(), p2_sets);
    battle.start();
    init_battle(&mut battle);
    battle
}

fn move_ids(choices: &[ChoiceKind]) -> Vec<String> {
    choices
        .iter()
        .filter_map(|c| {
            if let ChoiceKind::Move { id, mechanic: _ } = c {
                Some(id.as_str().to_string())
            } else {
                None
            }
        })
        .collect()
}

fn has_move(choices: &[ChoiceKind], move_id: &str) -> bool {
    choices
        .iter()
        .any(|c| matches!(c, ChoiceKind::Move { id, mechanic: _ } if id.as_str() == move_id))
}

fn switch_targets(choices: &[ChoiceKind]) -> Vec<usize> {
    choices
        .iter()
        .filter_map(|c| {
            if let ChoiceKind::Switch(idx) = c {
                Some(*idx)
            } else {
                None
            }
        })
        .collect()
}

#[test]
fn singles_four_moves_no_bench() {
    let battle = setup_singles(
        &[make_entry(
            "Garchomp",
            "Rough Skin",
            "Life Orb",
            &["Earthquake", "Outrage", "Stone Edge", "Swords Dance"],
        )],
        &[make_entry(
            "Corviknight",
            "Mirror Armor",
            "Leftovers",
            &["Brave Bird", "Roost", "Defog", "U-turn"],
        )],
    );

    let LegalActions::Singles(choices) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Singles");
    };
    assert_eq!(move_ids(&choices).len(), 4);
    assert_eq!(switch_targets(&choices).len(), 0);
}

#[test]
fn singles_with_bench_has_switches() {
    let battle = setup_singles(
        &[
            make_entry("Garchomp", "Rough Skin", "Life Orb", &["Earthquake"]),
            make_entry("Charizard", "Blaze", "Leftovers", &["Flamethrower"]),
        ],
        &[make_entry(
            "Corviknight",
            "Mirror Armor",
            "Leftovers",
            &["Brave Bird"],
        )],
    );

    let LegalActions::Singles(choices) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Singles");
    };
    assert_eq!(switch_targets(&choices).len(), 1);
}

#[test]
fn taunt_blocks_status() {
    let mut battle = setup_singles(
        &[make_entry(
            "Garchomp",
            "Rough Skin",
            "Life Orb",
            &["Earthquake", "Swords Dance"],
        )],
        &[make_entry(
            "Corviknight",
            "Mirror Armor",
            "Leftovers",
            &["Brave Bird"],
        )],
    );
    let pi = battle.sides[0].active[0].unwrap();
    let mut state = EffectState::default();
    state.duration = Some(3);
    battle.sides[0].pokemon[pi]
        .volatiles
        .insert(Id::new("taunt"), state);

    let LegalActions::Singles(choices) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Singles");
    };
    assert_eq!(move_ids(&choices), vec!["earthquake"]);
}

#[test]
fn choice_lock_restricts() {
    let mut battle = setup_singles(
        &[make_entry(
            "Garchomp",
            "Rough Skin",
            "Choice Scarf",
            &["Earthquake", "Outrage", "Stone Edge", "Swords Dance"],
        )],
        &[make_entry(
            "Corviknight",
            "Mirror Armor",
            "Leftovers",
            &["Brave Bird"],
        )],
    );
    let pi = battle.sides[0].active[0].unwrap();
    battle.sides[0].pokemon[pi].last_move = Some(Id::new("earthquake"));

    let LegalActions::Singles(choices) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Singles");
    };
    assert_eq!(move_ids(&choices), vec!["earthquake"]);
}

#[test]
fn gorilla_tactics_locks_move() {
    let mut battle = setup_singles(
        &[make_entry(
            "Garchomp",
            "Gorilla Tactics",
            "Life Orb",
            &["Earthquake", "Outrage", "Stone Edge", "Swords Dance"],
        )],
        &[make_entry(
            "Corviknight",
            "Mirror Armor",
            "Leftovers",
            &["Brave Bird"],
        )],
    );
    let pi = battle.sides[0].active[0].unwrap();
    battle.sides[0].pokemon[pi].last_move = Some(Id::new("earthquake"));

    let LegalActions::Singles(choices) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Singles");
    };
    assert_eq!(move_ids(&choices), vec!["earthquake"]);
}

#[test]
fn trapped_blocks_switches() {
    let mut battle = setup_singles(
        &[
            make_entry("Garchomp", "Rough Skin", "Life Orb", &["Earthquake"]),
            make_entry("Charizard", "Blaze", "Leftovers", &["Flamethrower"]),
        ],
        &[make_entry(
            "Corviknight",
            "Mirror Armor",
            "Leftovers",
            &["Brave Bird"],
        )],
    );
    let pi = battle.sides[0].active[0].unwrap();
    battle.sides[0].pokemon[pi].trapped = true;

    let LegalActions::Singles(choices) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Singles");
    };
    assert_eq!(switch_targets(&choices).len(), 0);
}

#[test]
fn ghost_immune_to_trapping() {
    let mut battle = setup_singles(
        &[
            make_entry("Dragapult", "Infiltrator", "Life Orb", &["Shadow Ball"]),
            make_entry("Charizard", "Blaze", "Leftovers", &["Flamethrower"]),
        ],
        &[make_entry(
            "Corviknight",
            "Mirror Armor",
            "Leftovers",
            &["Brave Bird"],
        )],
    );
    let pi = battle.sides[0].active[0].unwrap();
    battle.sides[0].pokemon[pi].trapped = true;

    let LegalActions::Singles(choices) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Singles");
    };
    assert_eq!(switch_targets(&choices).len(), 1);
}

#[test]
fn ghost_immune_to_partial_trapping() {
    let mut battle = setup_singles(
        &[
            make_entry("Dragapult", "Infiltrator", "Life Orb", &["Shadow Ball"]),
            make_entry("Charizard", "Blaze", "Leftovers", &["Flamethrower"]),
        ],
        &[make_entry(
            "Corviknight",
            "Mirror Armor",
            "Leftovers",
            &["Brave Bird"],
        )],
    );
    let pi = battle.sides[0].active[0].unwrap();
    battle.sides[0].pokemon[pi]
        .volatiles
        .insert(Id::new("partiallytrapped"), EffectState::default());

    let LegalActions::Singles(choices) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Singles");
    };
    assert_eq!(switch_targets(&choices).len(), 1);
}

#[test]
fn all_pp_zero_gives_struggle() {
    let mut battle = setup_singles(
        &[make_entry(
            "Garchomp",
            "Rough Skin",
            "Life Orb",
            &["Earthquake", "Outrage"],
        )],
        &[make_entry(
            "Corviknight",
            "Mirror Armor",
            "Leftovers",
            &["Brave Bird"],
        )],
    );
    let pi = battle.sides[0].active[0].unwrap();
    for slot in &mut battle.sides[0].pokemon[pi].move_slots {
        slot.pp = 0;
    }

    let LegalActions::Singles(choices) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Singles");
    };
    assert_eq!(move_ids(&choices), vec!["struggle"]);
}

#[test]
fn encore_forces_move() {
    let mut battle = setup_singles(
        &[make_entry(
            "Garchomp",
            "Rough Skin",
            "Life Orb",
            &["Earthquake", "Outrage", "Stone Edge", "Swords Dance"],
        )],
        &[make_entry(
            "Corviknight",
            "Mirror Armor",
            "Leftovers",
            &["Brave Bird"],
        )],
    );
    let pi = battle.sides[0].active[0].unwrap();
    let mut encore_state = EffectState::default();
    encore_state.duration = Some(3);
    encore_state.set("move", EffectValue::Str("earthquake".to_string()));
    battle.sides[0].pokemon[pi]
        .volatiles
        .insert(Id::new("encore"), encore_state);

    let LegalActions::Singles(choices) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Singles");
    };
    assert_eq!(choices.len(), 1);
    assert_eq!(move_ids(&choices), vec!["earthquake"]);
}

#[test]
fn encore_duration_one_still_forces_move() {
    let mut battle = setup_singles(
        &[make_entry(
            "Garchomp",
            "Rough Skin",
            "Life Orb",
            &["Earthquake", "Outrage", "Stone Edge", "Swords Dance"],
        )],
        &[make_entry(
            "Corviknight",
            "Mirror Armor",
            "Leftovers",
            &["Brave Bird"],
        )],
    );
    let pi = battle.sides[0].active[0].unwrap();
    let mut encore_state = EffectState::default();
    encore_state.duration = Some(1);
    encore_state.set("move", EffectValue::Str("earthquake".to_string()));
    battle.sides[0].pokemon[pi]
        .volatiles
        .insert(Id::new("encore"), encore_state);

    let LegalActions::Singles(choices) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Singles");
    };
    assert_eq!(choices.len(), 1);
    assert_eq!(move_ids(&choices), vec!["earthquake"]);
}

#[test]
fn doubles_returns_compound_actions() {
    let battle = setup_doubles(
        &[
            make_entry("Garchomp", "Rough Skin", "Life Orb", &["Earthquake"]),
            make_entry("Charizard", "Blaze", "Leftovers", &["Flamethrower"]),
        ],
        &[
            make_entry("Corviknight", "Mirror Armor", "Leftovers", &["Brave Bird"]),
            make_entry("Toxapex", "Regenerator", "Black Sludge", &["Scald"]),
        ],
    );

    let LegalActions::Doubles(combos) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Doubles");
    };
    assert!(!combos.is_empty());
    for combo in &combos {
        assert!(
            !matches!((&combo[0], &combo[1]), (SlotAction::Pass, SlotAction::Pass)),
            "both slots should not both pass"
        );
    }
}

#[test]
fn doubles_no_duplicate_switch_targets() {
    let battle = setup_doubles(
        &[
            make_entry("Garchomp", "Rough Skin", "Life Orb", &["Earthquake"]),
            make_entry("Charizard", "Blaze", "Leftovers", &["Flamethrower"]),
            make_entry("Toxapex", "Regenerator", "Black Sludge", &["Scald"]),
        ],
        &[
            make_entry("Corviknight", "Mirror Armor", "Leftovers", &["Brave Bird"]),
            make_entry("Dragapult", "Infiltrator", "Life Orb", &["Shadow Ball"]),
        ],
    );

    let LegalActions::Doubles(combos) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Doubles");
    };
    for combo in &combos {
        if let (SlotAction::Switch(s0), SlotAction::Switch(s1)) = (&combo[0], &combo[1]) {
            assert_ne!(s0, s1, "both slots switching to same target");
        }
    }
}

#[test]
fn assault_vest_blocks_status() {
    let battle = setup_singles(
        &[make_entry(
            "Garchomp",
            "Rough Skin",
            "Assault Vest",
            &["Earthquake", "Swords Dance"],
        )],
        &[make_entry(
            "Corviknight",
            "Mirror Armor",
            "Leftovers",
            &["Brave Bird"],
        )],
    );

    let LegalActions::Singles(choices) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Singles");
    };
    assert_eq!(move_ids(&choices), vec!["earthquake"]);
}

#[test]
fn throat_chop_blocks_sound_moves() {
    let mut battle = setup_singles(
        &[make_entry(
            "Garchomp",
            "Rough Skin",
            "Life Orb",
            &["Earthquake", "Hyper Voice"],
        )],
        &[make_entry(
            "Corviknight",
            "Mirror Armor",
            "Leftovers",
            &["Brave Bird"],
        )],
    );
    let pi = battle.sides[0].active[0].unwrap();
    let mut state = EffectState::default();
    state.duration = Some(2);
    battle.sides[0].pokemon[pi]
        .volatiles
        .insert(Id::new("throatchop"), state);

    let LegalActions::Singles(choices) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Singles");
    };
    assert_eq!(move_ids(&choices), vec!["earthquake"]);
}

#[test]
fn heal_block_blocks_heal_moves() {
    let mut battle = setup_singles(
        &[make_entry(
            "Corviknight",
            "Mirror Armor",
            "Leftovers",
            &["Brave Bird", "Roost"],
        )],
        &[make_entry(
            "Garchomp",
            "Rough Skin",
            "Life Orb",
            &["Earthquake"],
        )],
    );
    let pi = battle.sides[0].active[0].unwrap();
    let mut state = EffectState::default();
    state.duration = Some(5);
    battle.sides[0].pokemon[pi]
        .volatiles
        .insert(Id::new("healblock"), state);

    let LegalActions::Singles(choices) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Singles");
    };
    assert_eq!(move_ids(&choices), vec!["bravebird"]);
}

#[test]
fn gravity_blocks_flying_moves() {
    let mut battle = setup_singles(
        &[make_entry(
            "Corviknight",
            "Mirror Armor",
            "Leftovers",
            &["Brave Bird", "Fly"],
        )],
        &[make_entry(
            "Garchomp",
            "Rough Skin",
            "Life Orb",
            &["Earthquake"],
        )],
    );
    let mut state = EffectState::default();
    state.duration = Some(5);
    battle
        .field
        .pseudo_weather
        .insert(Id::new("gravity"), state);

    let LegalActions::Singles(choices) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Singles");
    };
    assert_eq!(move_ids(&choices), vec!["bravebird"]);
    assert!(!has_move(&choices, "fly"));
}

#[test]
fn gravity_grounds_for_arena_trap() {
    let mut battle = setup_singles(
        &[
            make_entry("Corviknight", "Mirror Armor", "Leftovers", &["Brave Bird"]),
            make_entry("Charizard", "Blaze", "Leftovers", &["Flamethrower"]),
        ],
        &[make_entry(
            "Garchomp",
            "Arena Trap",
            "Life Orb",
            &["Earthquake"],
        )],
    );
    // Corviknight is Flying — normally not grounded, Arena Trap doesn't work
    let LegalActions::Singles(choices) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Singles");
    };
    assert_eq!(
        switch_targets(&choices).len(),
        1,
        "should be able to switch without gravity"
    );

    // Now enable Gravity — Corviknight becomes grounded, Arena Trap traps it
    let mut state = EffectState::default();
    state.duration = Some(5);
    battle
        .field
        .pseudo_weather
        .insert(Id::new("gravity"), state);

    let LegalActions::Singles(choices) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Singles");
    };
    assert_eq!(
        switch_targets(&choices).len(),
        0,
        "should be trapped by Arena Trap under Gravity"
    );
}

#[test]
fn commanding_passes() {
    let mut battle = setup_singles(
        &[make_entry(
            "Garchomp",
            "Rough Skin",
            "Life Orb",
            &["Earthquake", "Swords Dance"],
        )],
        &[make_entry(
            "Corviknight",
            "Mirror Armor",
            "Leftovers",
            &["Brave Bird"],
        )],
    );
    let pi = battle.sides[0].active[0].unwrap();
    let state = EffectState::default();
    battle.sides[0].pokemon[pi]
        .volatiles
        .insert(Id::new("commanding"), state);

    let LegalActions::Singles(choices) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Singles");
    };
    assert_eq!(choices.len(), 1);
    assert!(matches!(choices[0], ChoiceKind::Pass));
}

#[test]
fn stuff_cheeks_blocked_without_berry() {
    let battle = setup_singles(
        &[make_entry(
            "Simisage",
            "Gluttony",
            "Leftovers",
            &["Stuff Cheeks", "Round"],
        )],
        &[make_entry(
            "Corviknight",
            "Mirror Armor",
            "Leftovers",
            &["Brave Bird"],
        )],
    );

    let LegalActions::Singles(choices) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Singles");
    };
    assert_eq!(move_ids(&choices), vec!["round"]);
    assert!(!has_move(&choices, "stuffcheeks"));
}

#[test]
fn stuff_cheeks_allowed_with_berry() {
    let battle = setup_singles(
        &[make_entry(
            "Simisage",
            "Gluttony",
            "Sitrus Berry",
            &["Stuff Cheeks", "Round"],
        )],
        &[make_entry(
            "Corviknight",
            "Mirror Armor",
            "Leftovers",
            &["Brave Bird"],
        )],
    );

    let LegalActions::Singles(choices) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Singles");
    };
    let moves = move_ids(&choices);
    assert!(moves.contains(&"stuffcheeks".to_string()));
    assert!(moves.contains(&"round".to_string()));
}

#[test]
fn doubles_adjacent_ally_dead_gives_struggle() {
    let mut battle = setup_doubles(
        &[
            make_entry("Garchomp", "Rough Skin", "Life Orb", &["Helping Hand"]),
            make_entry("Charizard", "Blaze", "Leftovers", &["Flamethrower"]),
        ],
        &[
            make_entry("Corviknight", "Mirror Armor", "Leftovers", &["Brave Bird"]),
            make_entry("Toxapex", "Regenerator", "Black Sludge", &["Scald"]),
        ],
    );
    // Kill the ally (slot 1)
    let ally_idx = battle.sides[0].active[1].unwrap();
    battle.sides[0].pokemon[ally_idx].hp = 0;
    battle.sides[0].pokemon[ally_idx].fainted = true;
    battle.sides[0].active[1] = None;

    let LegalActions::Doubles(combos) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Doubles");
    };
    // Slot 0 (Garchomp) only has Helping Hand (adjacentAlly) — ally dead → no targets → Struggle
    let slot0_has_struggle = combos.iter().any(|combo| {
        matches!(&combo[0], SlotAction::Move { move_id, .. } if move_id.as_str() == "struggle")
    });
    assert!(
        slot0_has_struggle,
        "Garchomp should Struggle when only move is adjacentAlly with dead ally"
    );
}

#[test]
fn imprison_blocks_shared_moves() {
    let mut battle = setup_singles(
        &[make_entry(
            "Garchomp",
            "Rough Skin",
            "Life Orb",
            &["Earthquake", "Swords Dance"],
        )],
        &[make_entry(
            "Garchomp",
            "Rough Skin",
            "Life Orb",
            &["Earthquake", "Stone Edge"],
        )],
    );
    let pi = battle.sides[1].active[0].unwrap();
    battle.sides[1].pokemon[pi]
        .volatiles
        .insert(Id::new("imprison"), EffectState::default());

    let LegalActions::Singles(choices) = enumerate_legal_actions(&battle, 0) else {
        panic!("expected Singles");
    };
    assert_eq!(move_ids(&choices), vec!["swordsdance"]);
}
