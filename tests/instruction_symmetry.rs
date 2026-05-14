//! Apply/reverse symmetry tests for every Instruction variant.
//!
//! Each test mutates a field via `apply_one`, then calls `reverse_one`,
//! then asserts the field returned to its pre-apply value. The flat generator
//! relies on apply/reverse being exact inverses.

use champions_engine::battle::Battle;
use champions_engine::effect::{EffectState, EffectValue};
use champions_engine::engine::{
    generate_end_of_turn_instructions, generate_hit_outcomes,
    generate_instructions_from_doubles_choices, generate_switch_instructions, BranchConfig,
    SlotAction,
};
use champions_engine::id::Id;
use champions_engine::instruction::{AbilityStartFlag, Instruction};
use champions_engine::pokemon::PokemonHandle;
use champions_engine::pokemon_set::PokemonSet;
use champions_engine::prng::PrngSeed;
use champions_engine::state::BattleState;
use champions_engine::stats::{BoostsTable, Nature, StatsTable};
use champions_engine::types::{GameType, PokemonType, SideId, StatusCondition, Terrain, Weather};

fn make_set() -> PokemonSet {
    PokemonSet {
        name: "Pikachu".to_string(),
        species: "Pikachu".to_string(),
        ability: "static".to_string(),
        moves: vec![
            "pound".to_string(),
            "thunderbolt".to_string(),
            "babydolleyes".to_string(),
            "nobleroar".to_string(),
            "breakingswipe".to_string(),
        ],
        level: 50,
        nature: Nature::Hardy,
        evs: StatsTable::default(),
        ivs: champions_engine::stats::default_ivs(),
        ..Default::default()
    }
}

/// Build a minimal two-pokemon-per-side battle usable for symmetry tests.
fn make_battle() -> Battle {
    let mut battle = champions_engine::battle::create_champions_battle(
        GameType::Singles,
        Some(PrngSeed::Gen5([1, 2, 3, 4])),
    );
    let data_dir = champions_engine::data_loader::find_data_dir()
        .expect("data directory not found — run tests from repo root");
    champions_engine::data_loader::load_champions_data(&mut battle.dex, &data_dir);

    battle.set_player(SideId::P1, "P1".to_string(), vec![make_set(), make_set()]);
    battle.set_player(SideId::P2, "P2".to_string(), vec![make_set(), make_set()]);
    battle.start();
    battle.sides[0].active = vec![Some(0)];
    battle.sides[1].active = vec![Some(0)];
    battle.sides[0].pokemon[0].is_active = true;
    battle.sides[1].pokemon[0].is_active = true;

    // Populate per-pokemon fields that `start()` doesn't fill (no request
    // flow, no stat calc in the simple construction path). Tests don't
    // care about accurate stats — just that hp/maxhp are nonzero and
    // move slots exist.
    for side in &mut battle.sides {
        for pokemon in &mut side.pokemon {
            // hp below maxhp so Heal tests don't trigger the maxhp cap.
            // The flat generator always pre-computes effective deltas, so
            // Heal with amount > (maxhp - hp) never actually gets emitted.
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

fn make_doubles_battle() -> Battle {
    let mut battle = champions_engine::battle::create_champions_battle(
        GameType::Doubles,
        Some(PrngSeed::Gen5([1, 2, 3, 4])),
    );
    let data_dir = champions_engine::data_loader::find_data_dir()
        .expect("data directory not found — run tests from repo root");
    champions_engine::data_loader::load_champions_data(&mut battle.dex, &data_dir);

    battle.set_player(SideId::P1, "P1".to_string(), vec![make_set(), make_set()]);
    battle.set_player(SideId::P2, "P2".to_string(), vec![make_set(), make_set()]);
    battle.start();
    battle.sides[0].active = vec![Some(0), Some(1)];
    battle.sides[1].active = vec![Some(0), Some(1)];
    battle.sides[0].pokemon[0].is_active = true;
    battle.sides[0].pokemon[1].is_active = true;
    battle.sides[1].pokemon[0].is_active = true;
    battle.sides[1].pokemon[1].is_active = true;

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

fn handle() -> PokemonHandle {
    PokemonHandle::new(0, 0)
}

fn normalized_state_json(battle: &Battle) -> String {
    let mut state = BattleState::from_battle(battle);
    state.normalize();
    state.to_json().expect("battle state should serialize")
}

fn normalized_state_value(battle: &Battle) -> serde_json::Value {
    serde_json::from_str(&normalized_state_json(battle))
        .expect("normalized battle state should parse as json")
}

macro_rules! symmetry_test {
    ($name:ident, $battle:ident, $inst:expr, $probe:expr) => {
        #[test]
        fn $name() {
            let mut $battle = make_battle();
            let before = $probe(&$battle);
            let inst = $inst;
            $battle.apply_one(&inst);
            $battle.reverse_one(&inst);
            let after = $probe(&$battle);
            assert_eq!(before, after, "state not restored after apply+reverse");
        }
    };
}

// HP ----------------------------------------------------------------
symmetry_test!(
    damage_roundtrips,
    b,
    Instruction::Damage {
        pokemon: handle(),
        amount: 42
    },
    |b: &Battle| b.get_pokemon(handle()).hp
);

symmetry_test!(
    heal_roundtrips,
    b,
    Instruction::Heal {
        pokemon: handle(),
        amount: 17
    },
    |b: &Battle| b.get_pokemon(handle()).hp
);

symmetry_test!(
    set_hp_roundtrips,
    b,
    Instruction::SetHp {
        pokemon: handle(),
        old: b.get_pokemon(handle()).hp,
        new: 1
    },
    |b: &Battle| b.get_pokemon(handle()).hp
);

// Faint -------------------------------------------------------------
symmetry_test!(
    set_fainted_roundtrips,
    b,
    Instruction::SetFainted {
        pokemon: handle(),
        old_fainted: false,
        new_fainted: true,
        old_active_slot: Some(0),
        old_boosts: BoostsTable::default(),
    },
    |b: &Battle| (
        b.get_pokemon(handle()).fainted,
        b.get_pokemon(handle()).boosts
    )
);

// Boosts ------------------------------------------------------------
symmetry_test!(
    set_boosts_roundtrips,
    b,
    Instruction::SetBoosts {
        pokemon: handle(),
        old: BoostsTable::default(),
        new: BoostsTable {
            atk: 2,
            spe: -1,
            ..Default::default()
        },
    },
    |b: &Battle| b.get_pokemon(handle()).boosts
);

// Status ------------------------------------------------------------
symmetry_test!(
    set_status_roundtrips,
    b,
    Instruction::SetStatus {
        pokemon: handle(),
        old_status: StatusCondition::None,
        new_status: StatusCondition::Brn,
        old_status_state: EffectState::default(),
        new_status_state: {
            let mut s = EffectState::default();
            s.id = Id::new("brn");
            s
        },
    },
    |b: &Battle| (
        b.get_pokemon(handle()).status,
        b.get_pokemon(handle()).status_state.id.clone()
    )
);

// Types -------------------------------------------------------------
symmetry_test!(
    set_types_roundtrips,
    b,
    Instruction::SetTypes {
        pokemon: handle(),
        old: b.get_pokemon(handle()).types.clone(),
        new: smallvec::SmallVec::<[champions_engine::types::PokemonType; 2]>::from_slice(&[PokemonType::Water]),
    },
    |b: &Battle| b.get_pokemon(handle()).types.clone()
);

symmetry_test!(
    set_added_type_roundtrips,
    b,
    Instruction::SetAddedType {
        pokemon: handle(),
        old: None,
        new: Some(PokemonType::Grass),
    },
    |b: &Battle| b.get_pokemon(handle()).added_type
);

// Ability / item ----------------------------------------------------
symmetry_test!(
    set_ability_roundtrips,
    b,
    Instruction::SetAbility {
        pokemon: handle(),
        old: b.get_pokemon(handle()).ability.clone(),
        new: Id::new("intimidate"),
    },
    |b: &Battle| b.get_pokemon(handle()).ability.clone()
);

symmetry_test!(
    set_ability_start_flag_roundtrips,
    b,
    Instruction::SetAbilityStartFlag {
        pokemon: handle(),
        flag: AbilityStartFlag::IntrepidSword,
        old: false,
        new: true,
    },
    |b: &Battle| b.get_pokemon(handle()).intrepid_sword_boosted
);

symmetry_test!(
    set_item_roundtrips,
    b,
    Instruction::SetItem {
        pokemon: handle(),
        old_item: b.get_pokemon(handle()).item.clone(),
        new_item: Id::new("lifeorb"),
        old_last_item: b.get_pokemon(handle()).last_item.clone(),
        new_last_item: Id::new("sitrusberry"),
    },
    |b: &Battle| (
        b.get_pokemon(handle()).item.clone(),
        b.get_pokemon(handle()).last_item.clone()
    )
);

symmetry_test!(
    set_species_roundtrips,
    b,
    Instruction::SetSpecies {
        pokemon: handle(),
        old_species: b.get_pokemon(handle()).species.id.clone(),
        new_species: Id::new("venusaur"),
    },
    |b: &Battle| b.get_pokemon(handle()).species.id.clone()
);

// Stats -------------------------------------------------------------
symmetry_test!(
    set_stats_roundtrips,
    b,
    Instruction::SetStats {
        pokemon: handle(),
        old: b.get_pokemon(handle()).stats,
        new: StatsTable {
            atk: 500,
            ..b.get_pokemon(handle()).stats
        },
    },
    |b: &Battle| b.get_pokemon(handle()).stats
);

symmetry_test!(
    set_speed_roundtrips,
    b,
    Instruction::SetSpeed {
        pokemon: handle(),
        old: b.get_pokemon(handle()).speed,
        new: 999,
    },
    |b: &Battle| b.get_pokemon(handle()).speed
);

// Tera --------------------------------------------------------------
symmetry_test!(
    set_terastallized_roundtrips,
    b,
    Instruction::SetTerastallized {
        pokemon: handle(),
        old: None,
        new: Some(PokemonType::Fire),
    },
    |b: &Battle| b.get_pokemon(handle()).terastallized
);

// Transform ---------------------------------------------------------
symmetry_test!(
    set_transformed_roundtrips,
    b,
    Instruction::SetTransformed {
        pokemon: handle(),
        old: false,
        new: true,
    },
    |b: &Battle| b.get_pokemon(handle()).transformed
);

symmetry_test!(
    set_can_mega_evo_roundtrips,
    b,
    Instruction::SetCanMegaEvo {
        pokemon: handle(),
        old: b
            .get_pokemon(handle())
            .can_mega_evo
            .as_ref()
            .map(|s| Id::new(s)),
        new: None,
    },
    |b: &Battle| b.get_pokemon(handle()).can_mega_evo.clone()
);

// Volatiles ---------------------------------------------------------
symmetry_test!(
    add_volatile_roundtrips,
    b,
    Instruction::AddVolatile {
        pokemon: handle(),
        id: Id::new("confusion"),
        state: {
            let mut s = EffectState::default();
            s.id = Id::new("confusion");
            s.duration = Some(3);
            s
        },
    },
    |b: &Battle| b
        .get_pokemon(handle())
        .volatiles
        .contains_key(&Id::new("confusion"))
);

#[test]
fn remove_volatile_roundtrips() {
    let mut b = make_battle();
    let vol_id = Id::new("substitute");
    let mut state = EffectState::default();
    state.id = vol_id.clone();
    state.data_mut().insert("hp".to_string(), EffectValue::Int(25));
    b.get_pokemon_mut(handle())
        .volatiles
        .insert(vol_id.clone(), state.clone());

    let inst = Instruction::RemoveVolatile {
        pokemon: handle(),
        id: vol_id.clone(),
        state: state.clone(),
    };
    b.apply_one(&inst);
    assert!(!b.get_pokemon(handle()).volatiles.contains_key(&vol_id));
    b.reverse_one(&inst);
    let got = b
        .get_pokemon(handle())
        .volatiles
        .get(&vol_id)
        .expect("restored");
    assert_eq!(got.get("hp").and_then(|v| v.as_int()), Some(25));
}

#[test]
fn clear_volatiles_roundtrips() {
    let mut b = make_battle();
    b.get_pokemon_mut(handle())
        .volatiles
        .insert(Id::new("confusion"), EffectState::default());
    b.get_pokemon_mut(handle())
        .volatiles
        .insert(Id::new("leechseed"), EffectState::default());
    let snap = b.get_pokemon(handle()).volatiles.clone();

    let inst = Instruction::ClearVolatiles {
        pokemon: handle(),
        old: snap.clone(),
    };
    b.apply_one(&inst);
    assert!(b.get_pokemon(handle()).volatiles.is_empty());
    b.reverse_one(&inst);
    assert_eq!(b.get_pokemon(handle()).volatiles.len(), snap.len());
    assert!(b
        .get_pokemon(handle())
        .volatiles
        .contains_key(&Id::new("confusion")));
    assert!(b
        .get_pokemon(handle())
        .volatiles
        .contains_key(&Id::new("leechseed")));
}

#[test]
fn set_volatile_data_roundtrips() {
    let mut b = make_battle();
    let vol_id = Id::new("stockpile");
    b.get_pokemon_mut(handle())
        .volatiles
        .insert(vol_id.clone(), EffectState::default());
    let key = "layers".to_string();

    let inst = Instruction::SetVolatileData {
        pokemon: handle(),
        volatile_id: vol_id.clone(),
        key: key.clone(),
        old_val: None,
        new_val: Some(EffectValue::Int(3)),
    };
    b.apply_one(&inst);
    assert_eq!(
        b.get_pokemon(handle())
            .volatiles
            .get(&vol_id)
            .unwrap()
            .get(&key)
            .and_then(|v| v.as_int()),
        Some(3),
    );
    b.reverse_one(&inst);
    assert!(b
        .get_pokemon(handle())
        .volatiles
        .get(&vol_id)
        .unwrap()
        .get(&key)
        .is_none());
}

// Side conditions ---------------------------------------------------
#[test]
fn set_side_condition_insert_roundtrips() {
    let mut b = make_battle();
    let before = b.sides[0].side_conditions.clone();
    let id = Id::new("stealthrock");
    let mut state = EffectState::default();
    state.id = id.clone();

    let inst = Instruction::SetSideCondition {
        side: 0,
        id: id.clone(),
        old: None,
        new: Some(state),
    };
    b.apply_one(&inst);
    assert!(b.sides[0].side_conditions.contains_key(&id));
    b.reverse_one(&inst);
    assert_eq!(b.sides[0].side_conditions.len(), before.len());
}

#[test]
fn set_side_condition_remove_roundtrips() {
    let mut b = make_battle();
    let id = Id::new("tailwind");
    let mut state = EffectState::default();
    state.id = id.clone();
    state.duration = Some(4);
    b.sides[0].side_conditions.insert(id.clone(), state.clone());

    let inst = Instruction::SetSideCondition {
        side: 0,
        id: id.clone(),
        old: Some(state.clone()),
        new: None,
    };
    b.apply_one(&inst);
    assert!(!b.sides[0].side_conditions.contains_key(&id));
    b.reverse_one(&inst);
    assert_eq!(
        b.sides[0].side_conditions.get(&id).map(|s| s.duration),
        Some(Some(4)),
    );
}

#[test]
fn set_slot_condition_insert_roundtrips() {
    let mut b = make_battle();
    let before_len = b.sides[0].slot_conditions[0].len();
    let id = Id::new("wish");
    let mut state = EffectState::default();
    state.id = id.clone();
    state.duration = Some(2);

    let inst = Instruction::SetSlotCondition {
        side: 0,
        slot: 0,
        id: id.clone(),
        old: None,
        new: Some(state),
    };
    b.apply_one(&inst);
    assert!(b.sides[0].slot_conditions[0].contains_key(&id));
    b.reverse_one(&inst);
    assert_eq!(b.sides[0].slot_conditions[0].len(), before_len);
    assert!(!b.sides[0].slot_conditions[0].contains_key(&id));
}

#[test]
fn set_slot_condition_remove_roundtrips() {
    let mut b = make_battle();
    let id = Id::new("futuremove");
    let mut state = EffectState::default();
    state.id = id.clone();
    state.duration = Some(3);
    b.sides[0].slot_conditions[0].insert(id.clone(), state.clone());

    let inst = Instruction::SetSlotCondition {
        side: 0,
        slot: 0,
        id: id.clone(),
        old: Some(state.clone()),
        new: None,
    };
    b.apply_one(&inst);
    assert!(!b.sides[0].slot_conditions[0].contains_key(&id));
    b.reverse_one(&inst);
    assert_eq!(
        b.sides[0].slot_conditions[0].get(&id).map(|s| s.duration),
        Some(Some(3)),
    );
}

// Field -------------------------------------------------------------
symmetry_test!(
    set_weather_roundtrips,
    b,
    Instruction::SetWeather {
        old_weather: b.field.weather,
        new_weather: Weather::Sandstorm,
        old_state: b.field.weather_state.clone(),
        new_state: {
            let mut s = EffectState::default();
            s.id = Id::new("sandstorm");
            s.duration = Some(5);
            s
        },
    },
    |b: &Battle| (b.field.weather, b.field.weather_state.duration)
);

symmetry_test!(
    set_terrain_roundtrips,
    b,
    Instruction::SetTerrain {
        old_terrain: b.field.terrain,
        new_terrain: Terrain::ElectricTerrain,
        old_state: b.field.terrain_state.clone(),
        new_state: {
            let mut s = EffectState::default();
            s.id = Id::new("electricterrain");
            s.duration = Some(5);
            s
        },
    },
    |b: &Battle| (b.field.terrain, b.field.terrain_state.duration)
);

#[test]
fn set_pseudo_weather_roundtrips() {
    let mut b = make_battle();
    let id = Id::new("trickroom");
    let mut state = EffectState::default();
    state.id = id.clone();
    state.duration = Some(5);

    let inst = Instruction::SetPseudoWeather {
        id: id.clone(),
        old: None,
        new: Some(state),
    };
    b.apply_one(&inst);
    assert!(b.field.pseudo_weather.contains_key(&id));
    b.reverse_one(&inst);
    assert!(!b.field.pseudo_weather.contains_key(&id));
}

// PP / move slots ---------------------------------------------------
symmetry_test!(
    deduct_pp_roundtrips,
    b,
    Instruction::DeductPP {
        pokemon: handle(),
        move_index: 0,
        amount: 1
    },
    |b: &Battle| b
        .get_pokemon(handle())
        .move_slots
        .first()
        .map(|s| s.pp)
        .unwrap_or(0)
);

symmetry_test!(
    set_move_slot_disabled_roundtrips,
    b,
    Instruction::SetMoveSlotDisabled {
        pokemon: handle(),
        move_index: 0,
        old_disabled: false,
        new_disabled: true,
        old_source: None,
        new_source: Some("disable".to_string()),
    },
    |b: &Battle| b
        .get_pokemon(handle())
        .move_slots
        .first()
        .map(|s| (s.disabled, s.disabled_source.clone()))
        .unwrap_or((false, None))
);

symmetry_test!(
    set_move_slot_used_roundtrips,
    b,
    Instruction::SetMoveSlotUsed {
        pokemon: handle(),
        move_index: 0,
        old: false,
        new: true,
    },
    |b: &Battle| b
        .get_pokemon(handle())
        .move_slots
        .first()
        .map(|s| s.used)
        .unwrap_or(false)
);

symmetry_test!(
    set_move_slots_roundtrips,
    b,
    {
        let old_move_slots = b.get_pokemon(handle()).move_slots.clone();
        let old_base_moves = b.get_pokemon(handle()).base_moves.clone();
        let mut new_move_slots = old_move_slots.clone();
        new_move_slots[0].id = Id::new("flamethrower");
        new_move_slots[0].move_name = "flamethrower".to_string();
        new_move_slots[0].pp = 5;
        new_move_slots[0].maxpp = 5;
        Instruction::SetMoveSlots {
            pokemon: handle(),
            old_move_slots,
            new_move_slots,
            old_base_moves,
            new_base_moves: vec![Id::new("flamethrower")],
        }
    },
    |b: &Battle| {
        let pokemon = b.get_pokemon(handle());
        (
            pokemon
                .move_slots
                .iter()
                .map(|slot| (slot.id.clone(), slot.pp, slot.maxpp))
                .collect::<Vec<_>>(),
            pokemon.base_moves.clone(),
        )
    }
);

// Switching ---------------------------------------------------------
symmetry_test!(
    set_active_slot_roundtrips,
    b,
    Instruction::SetActiveSlot {
        side: 0,
        slot: 0,
        old: b.sides[0].active.first().copied().flatten(),
        new: Some(5),
        old_outgoing_state: None,
        old_incoming_state: None,
        set_switch_state: false,
    },
    |b: &Battle| b.sides[0].active.first().copied().flatten()
);

symmetry_test!(
    set_fainted_count_roundtrips,
    b,
    Instruction::SetFaintedCount {
        side: 0,
        old: 0,
        new: 3
    },
    |b: &Battle| b.sides[0].fainted_count
);

symmetry_test!(
    set_fainted_last_turn_roundtrips,
    b,
    Instruction::SetFaintedLastTurn {
        side: 0,
        old: None,
        new: Some(1)
    },
    |b: &Battle| b.sides[0].fainted_last_turn
);

symmetry_test!(
    set_fainted_this_turn_roundtrips,
    b,
    Instruction::SetFaintedThisTurn {
        side: 0,
        old: None,
        new: Some(1)
    },
    |b: &Battle| b.sides[0].fainted_this_turn
);

// Per-turn fields that cross turn boundaries -----------------------
symmetry_test!(
    set_move_this_turn_result_roundtrips,
    b,
    Instruction::SetMoveThisTurnResult {
        pokemon: handle(),
        old: None,
        new: Some(true),
    },
    |b: &Battle| b.get_pokemon(handle()).move_this_turn_result
);

symmetry_test!(
    set_last_move_roundtrips,
    b,
    Instruction::SetLastMove {
        pokemon: handle(),
        old: None,
        new: Some(Id::new("pound")),
    },
    |b: &Battle| b.get_pokemon(handle()).last_move.clone()
);

symmetry_test!(
    set_last_move_target_loc_roundtrips,
    b,
    Instruction::SetLastMoveTargetLoc {
        pokemon: handle(),
        old: None,
        new: Some(-1),
    },
    |b: &Battle| b.get_pokemon(handle()).last_move_target_loc
);

symmetry_test!(
    set_stats_raised_this_turn_roundtrips,
    b,
    Instruction::SetStatsRaisedThisTurn {
        pokemon: handle(),
        old: false,
        new: true,
    },
    |b: &Battle| b.get_pokemon(handle()).stats_raised_this_turn
);

symmetry_test!(
    set_stats_lowered_this_turn_roundtrips,
    b,
    Instruction::SetStatsLoweredThisTurn {
        pokemon: handle(),
        old: false,
        new: true,
    },
    |b: &Battle| b.get_pokemon(handle()).stats_lowered_this_turn
);

symmetry_test!(
    set_move_last_turn_result_roundtrips,
    b,
    Instruction::SetMoveLastTurnResult {
        pokemon: handle(),
        old: None,
        new: Some(false),
    },
    |b: &Battle| b.get_pokemon(handle()).move_last_turn_result
);

// Battle scalars ----------------------------------------------------
symmetry_test!(
    set_turn_roundtrips,
    b,
    Instruction::SetTurn {
        old: b.turn,
        new: 42
    },
    |b: &Battle| b.turn
);

symmetry_test!(
    set_ended_roundtrips,
    b,
    Instruction::SetEnded {
        old: false,
        new: true
    },
    |b: &Battle| b.ended
);

symmetry_test!(
    set_winner_roundtrips,
    b,
    Instruction::SetWinner {
        old: None,
        new: Some(SideId::P1)
    },
    |b: &Battle| b.winner
);

// Instruction list (forward + reverse) ------------------------------
#[test]
fn apply_then_reverse_list_restores_state() {
    let mut b = make_battle();
    let h = handle();
    let orig_hp = b.get_pokemon(h).hp;
    let orig_boosts = b.get_pokemon(h).boosts;

    let insts = vec![
        Instruction::Damage {
            pokemon: h,
            amount: 10,
        },
        Instruction::SetBoosts {
            pokemon: h,
            old: orig_boosts,
            new: BoostsTable {
                atk: 2,
                ..Default::default()
            },
        },
        Instruction::Damage {
            pokemon: h,
            amount: 5,
        },
    ];
    b.apply_instructions(&insts);
    assert_eq!(b.get_pokemon(h).hp, orig_hp - 15);
    assert_eq!(b.get_pokemon(h).boosts.atk, 2);

    b.reverse_instructions(&insts);
    assert_eq!(b.get_pokemon(h).hp, orig_hp);
    assert_eq!(b.get_pokemon(h).boosts, orig_boosts);
}

#[test]
fn generated_switch_instruction_list_roundtrips_full_state() {
    let mut b = make_battle();
    let before = normalized_state_json(&b);

    let mut si = champions_engine::instruction::StateInstructions::new();
    generate_switch_instructions(&b, 0, 0, 1, &mut si);

    b.apply_instructions(&si.instruction_list);
    b.reverse_instructions(&si.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_damage_branch_roundtrips_full_state() {
    let mut b = make_battle();
    let before = normalized_state_json(&b);
    let p1 = handle();
    let p2 = PokemonHandle::new(1, 0);

    let branches =
        generate_hit_outcomes(&b, p1, p2, &Id::new("pound"), &BranchConfig::compressed());
    let branch = branches
        .iter()
        .find(|branch| !branch.instruction_list.is_empty())
        .expect("expected at least one damaging branch");

    b.apply_instructions(&branch.instruction_list);
    b.reverse_instructions(&branch.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_end_of_turn_instruction_list_roundtrips_full_state() {
    let mut b = make_battle();
    let p1 = handle();

    b.get_pokemon_mut(p1).hp = 100;
    b.get_pokemon_mut(p1).status = StatusCondition::Brn;
    b.get_pokemon_mut(p1).item = Id::new("leftovers");
    let before = normalized_state_json(&b);

    let mut si = champions_engine::instruction::StateInstructions::new();
    generate_end_of_turn_instructions(&b, &mut si);
    assert!(
        !si.instruction_list.is_empty(),
        "expected at least one end-of-turn instruction"
    );

    b.apply_instructions(&si.instruction_list);
    b.reverse_instructions(&si.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_doubles_choice_branch_roundtrips_full_state() {
    let mut b = make_doubles_battle();
    b.get_pokemon_mut(PokemonHandle::new(0, 0)).speed = 200;
    let before = normalized_state_json(&b);

    let branches = generate_instructions_from_doubles_choices(
        &mut b,
        [
            &SlotAction::Move {
                move_id: Id::new("pound"),
                target_loc: 1,
            mechanic: None,
            },
            &SlotAction::Pass,
        ],
        [&SlotAction::Pass, &SlotAction::Pass],
        &BranchConfig::compressed(),
    );
    let branch = branches
        .iter()
        .find(|branch| !branch.instruction_list.is_empty())
        .expect("expected at least one non-empty doubles branch");

    b.apply_instructions(&branch.instruction_list);
    b.reverse_instructions(&branch.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_reactive_hit_branch_roundtrips_full_state() {
    let mut b = make_battle();
    let p1 = handle();
    let p2 = PokemonHandle::new(1, 0);
    b.get_pokemon_mut(p2).ability = Id::new("cursedbody");
    let before = normalized_state_json(&b);

    let branches = generate_hit_outcomes(
        &b,
        p1,
        p2,
        &Id::new("thunderbolt"),
        &BranchConfig::deterministic(),
    );
    let branch = branches
        .iter()
        .find(|branch| {
            branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::AddVolatile { pokemon, id, .. }
                        if *pokemon == p1 && id.as_str() == "disable"
                )
            })
        })
        .expect("expected a reactive disable branch");

    b.apply_instructions(&branch.instruction_list);
    b.reverse_instructions(&branch.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_status_move_mental_herb_roundtrips_full_state() {
    let mut b = make_battle();
    let p1 = handle();
    let p2 = PokemonHandle::new(1, 0);
    b.get_pokemon_mut(p2).item = Id::new("mentalherb");
    let before = normalized_state_json(&b);

    let branches =
        generate_hit_outcomes(&b, p1, p2, &Id::new("taunt"), &BranchConfig::compressed());
    let branch = branches
        .iter()
        .find(|branch| {
            let consumed = branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetItem { pokemon, old_item, new_item, .. }
                        if *pokemon == p2
                            && old_item.as_str() == "mentalherb"
                            && new_item.as_str().is_empty()
                )
            });
            let removed = branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::RemoveVolatile { pokemon, id, .. }
                        if *pokemon == p2 && id.as_str() == "taunt"
                )
            });
            consumed && removed
        })
        .expect("expected a taunt branch where Mental Herb cures the volatile");

    b.apply_instructions(&branch.instruction_list);
    b.reverse_instructions(&branch.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_status_move_mental_herb_clears_multiple_restrictions_roundtrips_full_state() {
    let mut b = make_battle();
    let p1 = handle();
    let p2 = PokemonHandle::new(1, 0);
    b.get_pokemon_mut(p2).item = Id::new("mentalherb");
    b.get_pokemon_mut(p2).add_volatile(Id::new("disable"));
    b.get_pokemon_mut(p2).add_volatile(Id::new("encore"));
    let before = normalized_state_value(&b);

    let branches =
        generate_hit_outcomes(&b, p1, p2, &Id::new("taunt"), &BranchConfig::compressed());
    let branch = branches
        .iter()
        .find(|branch| {
            let consumed = branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetItem { pokemon, old_item, new_item, .. }
                        if *pokemon == p2
                            && old_item.as_str() == "mentalherb"
                            && new_item.as_str().is_empty()
                )
            });
            let removed_disable = branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::RemoveVolatile { pokemon, id, .. }
                        if *pokemon == p2 && id.as_str() == "disable"
                )
            });
            let removed_encore = branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::RemoveVolatile { pokemon, id, .. }
                        if *pokemon == p2 && id.as_str() == "encore"
                )
            });
            let removed_taunt = branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::RemoveVolatile { pokemon, id, .. }
                        if *pokemon == p2 && id.as_str() == "taunt"
                )
            });
            consumed && removed_disable && removed_encore && removed_taunt
        })
        .expect("expected a taunt branch where Mental Herb clears multiple restrictions");

    b.apply_instructions(&branch.instruction_list);
    b.reverse_instructions(&branch.instruction_list);

    assert_eq!(normalized_state_value(&b), before);
}

#[test]
fn generated_doubles_redirect_branch_roundtrips_full_state() {
    let mut b = make_doubles_battle();
    let redirector = PokemonHandle::new(1, 1);
    b.get_pokemon_mut(redirector).ability = Id::new("lightningrod");
    let before = normalized_state_json(&b);

    let branches = generate_instructions_from_doubles_choices(
        &mut b,
        [
            &SlotAction::Move {
                move_id: Id::new("thunderbolt"),
                target_loc: 1,
            mechanic: None,
            },
            &SlotAction::Pass,
        ],
        [&SlotAction::Pass, &SlotAction::Pass],
        &BranchConfig::compressed(),
    );
    let branch = branches
        .iter()
        .find(|branch| {
            branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetBoosts { pokemon, old, new }
                        if *pokemon == redirector && new.spa == old.spa + 1
                )
            })
        })
        .expect("expected a redirected absorb branch");

    b.apply_instructions(&branch.instruction_list);
    b.reverse_instructions(&branch.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_self_drop_white_herb_roundtrips_full_state() {
    let mut b = make_battle();
    let p1 = handle();
    let p2 = PokemonHandle::new(1, 0);
    b.get_pokemon_mut(p1).item = Id::new("whiteherb");
    let before = normalized_state_json(&b);

    let branches = generate_hit_outcomes(
        &b,
        p1,
        p2,
        &Id::new("closecombat"),
        &BranchConfig::compressed(),
    );
    let branch = branches
        .iter()
        .find(|branch| {
            branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetItem { pokemon, old_item, new_item, .. }
                        if *pokemon == p1
                            && old_item.as_str() == "whiteherb"
                            && new_item.as_str().is_empty()
                )
            })
        })
        .expect("expected a close combat branch where White Herb is consumed");

    b.apply_instructions(&branch.instruction_list);
    b.reverse_instructions(&branch.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_self_drop_eject_pack_roundtrips_full_state() {
    let mut b = make_battle();
    let p1 = handle();
    let p2 = PokemonHandle::new(1, 0);
    b.get_pokemon_mut(p1).item = Id::new("ejectpack");
    let before = normalized_state_json(&b);

    let branches = generate_hit_outcomes(
        &b,
        p1,
        p2,
        &Id::new("closecombat"),
        &BranchConfig::compressed(),
    );
    let branch = branches
        .iter()
        .find(|branch| {
            branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetItem { pokemon, old_item, new_item, .. }
                        if *pokemon == p1
                            && old_item.as_str() == "ejectpack"
                            && new_item.as_str().is_empty()
                )
            })
        })
        .expect("expected a close combat branch where Eject Pack is consumed");

    b.apply_instructions(&branch.instruction_list);
    b.reverse_instructions(&branch.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_doubles_flower_veil_branch_roundtrips_full_state() {
    let mut b = make_doubles_battle();
    let attacker = PokemonHandle::new(0, 0);
    let protected = PokemonHandle::new(1, 0);
    let ally = PokemonHandle::new(1, 1);
    b.get_pokemon_mut(attacker).speed = 200;
    b.get_pokemon_mut(protected).types = smallvec::SmallVec::<[champions_engine::types::PokemonType; 2]>::from_slice(&[PokemonType::Grass]);
    b.get_pokemon_mut(ally).ability = Id::new("flowerveil");
    let before = normalized_state_json(&b);

    let branches = generate_instructions_from_doubles_choices(
        &mut b,
        [
            &SlotAction::Move {
                move_id: Id::new("breakingswipe"),
                target_loc: -1,
            mechanic: None,
            },
            &SlotAction::Pass,
        ],
        [&SlotAction::Pass, &SlotAction::Pass],
        &BranchConfig::compressed(),
    );
    let branch = branches
        .iter()
        .find(|branch| {
            let protected_unchanged = !branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetBoosts { pokemon, .. } if *pokemon == protected
                )
            });
            let ally_dropped = branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetBoosts { pokemon, old, new }
                        if *pokemon == ally && new.atk == old.atk - 1
                )
            });
            protected_unchanged && ally_dropped
        })
        .expect(
            "expected a doubles Breaking Swipe branch with Flower Veil protecting only the Grass ally",
        );

    b.apply_instructions(&branch.instruction_list);
    b.reverse_instructions(&branch.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_switch_intimidate_defiant_roundtrips_full_state() {
    let mut b = make_battle();
    b.sides[0].pokemon[1].ability = Id::new("intimidate");
    b.sides[1].pokemon[0].ability = Id::new("defiant");
    let before = normalized_state_json(&b);

    let mut si = champions_engine::instruction::StateInstructions::new();
    generate_switch_instructions(&b, 0, 0, 1, &mut si);
    assert!(
        si.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                Instruction::SetBoosts { pokemon, new, .. }
                    if *pokemon == PokemonHandle::new(1, 0) && new.atk == 1
            )
        }),
        "expected intimidate to trigger a defiant boost chain"
    );

    b.apply_instructions(&si.instruction_list);
    b.reverse_instructions(&si.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_switch_sticky_web_defiant_roundtrips_full_state() {
    let mut b = make_battle();
    b.sides[0].pokemon[1].ability = Id::new("defiant");
    let mut state = EffectState::default();
    state.id = Id::new("stickyweb");
    b.sides[0]
        .side_conditions
        .insert(Id::new("stickyweb"), state);
    let before = normalized_state_json(&b);

    let mut si = champions_engine::instruction::StateInstructions::new();
    generate_switch_instructions(&b, 0, 0, 1, &mut si);
    assert!(
        si.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                Instruction::SetBoosts { pokemon, old, new }
                    if *pokemon == PokemonHandle::new(0, 1)
                        && new.spe == old.spe - 1
            )
        }),
        "expected sticky web speed drop on switch-in"
    );
    assert!(
        si.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                Instruction::SetBoosts { pokemon, old, new }
                    if *pokemon == PokemonHandle::new(0, 1)
                        && new.atk == old.atk + 2
            )
        }),
        "expected defiant reaction to sticky web"
    );

    b.apply_instructions(&si.instruction_list);
    b.reverse_instructions(&si.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_switch_sticky_web_competitive_roundtrips_full_state() {
    let mut b = make_battle();
    b.sides[0].pokemon[1].ability = Id::new("competitive");
    let mut state = EffectState::default();
    state.id = Id::new("stickyweb");
    b.sides[0]
        .side_conditions
        .insert(Id::new("stickyweb"), state);
    let before = normalized_state_json(&b);

    let mut si = champions_engine::instruction::StateInstructions::new();
    generate_switch_instructions(&b, 0, 0, 1, &mut si);
    assert!(
        si.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                Instruction::SetBoosts { pokemon, old, new }
                    if *pokemon == PokemonHandle::new(0, 1)
                        && new.spe == old.spe - 1
            )
        }),
        "expected sticky web speed drop on switch-in"
    );
    assert!(
        si.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                Instruction::SetBoosts { pokemon, old, new }
                    if *pokemon == PokemonHandle::new(0, 1)
                        && new.spa == old.spa + 2
            )
        }),
        "expected competitive reaction to sticky web"
    );

    b.apply_instructions(&si.instruction_list);
    b.reverse_instructions(&si.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_switch_intimidate_mirror_armor_roundtrips_full_state() {
    let mut b = make_battle();
    b.sides[0].pokemon[1].ability = Id::new("intimidate");
    b.sides[1].pokemon[0].ability = Id::new("mirrorarmor");
    let before = normalized_state_json(&b);

    let mut si = champions_engine::instruction::StateInstructions::new();
    generate_switch_instructions(&b, 0, 0, 1, &mut si);
    assert!(
        si.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                Instruction::SetBoosts { pokemon, old, new }
                    if *pokemon == PokemonHandle::new(0, 1)
                        && new.atk == old.atk - 1
            )
        }),
        "expected mirror armor to reflect intimidate back to the switch-in source"
    );
    assert!(
        !si.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                Instruction::SetBoosts { pokemon, .. } if *pokemon == PokemonHandle::new(1, 0)
            )
        }),
        "expected mirror armor holder to avoid the reflected drop"
    );

    b.apply_instructions(&si.instruction_list);
    b.reverse_instructions(&si.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_switch_sticky_web_mirror_armor_roundtrips_full_state() {
    let mut b = make_battle();
    b.sides[0].pokemon[1].ability = Id::new("mirrorarmor");
    let mut state = EffectState::default();
    state.id = Id::new("stickyweb");
    b.sides[0]
        .side_conditions
        .insert(Id::new("stickyweb"), state);
    let before = normalized_state_json(&b);

    let mut si = champions_engine::instruction::StateInstructions::new();
    generate_switch_instructions(&b, 0, 0, 1, &mut si);
    assert!(
        si.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                Instruction::SetBoosts { pokemon, old, new }
                    if *pokemon == PokemonHandle::new(1, 0)
                        && new.spe == old.spe - 1
            )
        }),
        "expected mirror armor to reflect sticky web's speed drop to the opposing source"
    );
    assert!(
        !si.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                Instruction::SetBoosts { pokemon, .. } if *pokemon == PokemonHandle::new(0, 1)
            )
        }),
        "expected switch-in target to avoid the sticky web drop under mirror armor"
    );

    b.apply_instructions(&si.instruction_list);
    b.reverse_instructions(&si.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_switch_sticky_web_mist_roundtrips_full_state() {
    let mut b = make_battle();
    b.sides[0].pokemon[1].ability = Id::new("competitive");
    let mut web = EffectState::default();
    web.id = Id::new("stickyweb");
    b.sides[0].side_conditions.insert(Id::new("stickyweb"), web);
    let mut mist = EffectState::default();
    mist.id = Id::new("mist");
    b.sides[0].side_conditions.insert(Id::new("mist"), mist);
    let before = normalized_state_value(&b);

    let mut si = champions_engine::instruction::StateInstructions::new();
    generate_switch_instructions(&b, 0, 0, 1, &mut si);
    assert!(
        !si.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                Instruction::SetBoosts { pokemon, .. } if *pokemon == PokemonHandle::new(0, 1)
            )
        }),
        "expected Mist to block sticky web and any competitive reaction on switch-in"
    );

    b.apply_instructions(&si.instruction_list);
    b.reverse_instructions(&si.instruction_list);

    assert_eq!(normalized_state_value(&b), before);
}

#[test]
fn generated_switch_intimidate_eject_pack_roundtrips_full_state() {
    let mut b = make_battle();
    b.sides[0].pokemon[1].ability = Id::new("intimidate");
    b.sides[1].pokemon[0].item = Id::new("ejectpack");
    let before = normalized_state_json(&b);

    let mut si = champions_engine::instruction::StateInstructions::new();
    generate_switch_instructions(&b, 0, 0, 1, &mut si);
    assert!(
        si.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                Instruction::SetItem { pokemon, old_item, new_item, .. }
                    if *pokemon == PokemonHandle::new(1, 0)
                        && old_item.as_str() == "ejectpack"
                        && new_item.as_str().is_empty()
            )
        }),
        "expected Intimidate to consume the defender's Eject Pack"
    );

    b.apply_instructions(&si.instruction_list);
    b.reverse_instructions(&si.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_switch_intimidate_clear_body_eject_pack_roundtrips_full_state() {
    let mut b = make_battle();
    b.sides[0].pokemon[1].ability = Id::new("intimidate");
    b.sides[1].pokemon[0].ability = Id::new("clearbody");
    b.sides[1].pokemon[0].item = Id::new("ejectpack");
    let before = normalized_state_value(&b);

    let mut si = champions_engine::instruction::StateInstructions::new();
    generate_switch_instructions(&b, 0, 0, 1, &mut si);
    assert!(
        !si.instruction_list.iter().any(|inst| {
            matches!(
                inst,
                Instruction::SetItem { pokemon, old_item, new_item, .. }
                    if *pokemon == PokemonHandle::new(1, 0)
                        && old_item.as_str() == "ejectpack"
                        && new_item.as_str().is_empty()
            )
        }),
        "expected Clear Body to block the Intimidate drop and preserve Eject Pack"
    );

    b.apply_instructions(&si.instruction_list);
    b.reverse_instructions(&si.instruction_list);

    assert_eq!(normalized_state_value(&b), before);
}

#[test]
fn generated_status_move_parting_shot_preserves_eject_pack_roundtrips_full_state() {
    let mut b = make_battle();
    let p1 = handle();
    let p2 = PokemonHandle::new(1, 0);
    b.get_pokemon_mut(p1).move_slots[0].id = Id::new("partingshot");
    b.get_pokemon_mut(p1).move_slots[0].move_name = "partingshot".to_string();
    b.get_pokemon_mut(p2).item = Id::new("ejectpack");
    let before = normalized_state_value(&b);

    let branches = generate_hit_outcomes(
        &b,
        p1,
        p2,
        &Id::new("partingshot"),
        &BranchConfig::compressed(),
    );
    let branch = branches
        .iter()
        .find(|branch| {
            let dropped_stats = branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetBoosts { pokemon, new, .. }
                        if *pokemon == p2 && new.atk == -1 && new.spa == -1
                )
            });
            let consumed = branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetItem { pokemon, old_item, new_item, .. }
                        if *pokemon == p2
                            && old_item.as_str() == "ejectpack"
                            && new_item.as_str().is_empty()
                )
            });
            dropped_stats && !consumed
        })
        .expect("expected a Parting Shot branch where Eject Pack stays held");

    b.apply_instructions(&branch.instruction_list);
    b.reverse_instructions(&branch.instruction_list);

    assert_eq!(normalized_state_value(&b), before);
}

#[test]
fn generated_status_move_defiant_roundtrips_full_state() {
    let mut b = make_battle();
    let p1 = handle();
    let p2 = PokemonHandle::new(1, 0);
    b.get_pokemon_mut(p2).ability = Id::new("defiant");
    let before = normalized_state_json(&b);

    let branches = generate_hit_outcomes(
        &b,
        p1,
        p2,
        &Id::new("babydolleyes"),
        &BranchConfig::compressed(),
    );
    let branch = branches
        .iter()
        .find(|branch| {
            branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetBoosts { pokemon, new, .. }
                        if *pokemon == p2 && new.atk == 1
                )
            })
        })
        .expect("expected a defiant-reactive status-move branch");

    b.apply_instructions(&branch.instruction_list);
    b.reverse_instructions(&branch.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_status_move_mirror_armor_roundtrips_full_state() {
    let mut b = make_battle();
    let p1 = handle();
    let p2 = PokemonHandle::new(1, 0);
    b.get_pokemon_mut(p2).ability = Id::new("mirrorarmor");
    let before = normalized_state_json(&b);

    let branches = generate_hit_outcomes(
        &b,
        p1,
        p2,
        &Id::new("babydolleyes"),
        &BranchConfig::compressed(),
    );
    let branch = branches
        .iter()
        .find(|branch| {
            let reflected = branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetBoosts { pokemon, old, new }
                        if *pokemon == p1 && new.atk == old.atk - 1
                )
            });
            let target_unchanged = !branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetBoosts { pokemon, .. } if *pokemon == p2
                )
            });
            reflected && target_unchanged
        })
        .expect("expected a mirror-armor-reflected status-move branch");

    b.apply_instructions(&branch.instruction_list);
    b.reverse_instructions(&branch.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_status_move_mist_roundtrips_full_state() {
    let mut b = make_battle();
    let p1 = handle();
    let p2 = PokemonHandle::new(1, 0);
    b.get_pokemon_mut(p2).ability = Id::new("defiant");
    let mut mist = EffectState::default();
    mist.id = Id::new("mist");
    b.sides[1].side_conditions.insert(Id::new("mist"), mist);
    let before = normalized_state_json(&b);

    let branches = generate_hit_outcomes(
        &b,
        p1,
        p2,
        &Id::new("babydolleyes"),
        &BranchConfig::compressed(),
    );
    let branch = branches
        .iter()
        .find(|branch| {
            !branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetBoosts { pokemon, .. } if *pokemon == p2
                )
            })
        })
        .expect("expected a status-move branch where Mist blocks the drop and defiant reaction");

    b.apply_instructions(&branch.instruction_list);
    b.reverse_instructions(&branch.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_self_drop_clear_body_roundtrips_full_state() {
    let mut b = make_battle();
    let p1 = handle();
    let p2 = PokemonHandle::new(1, 0);
    b.get_pokemon_mut(p1).ability = Id::new("clearbody");
    let before = normalized_state_json(&b);

    let branches = generate_hit_outcomes(
        &b,
        p1,
        p2,
        &Id::new("closecombat"),
        &BranchConfig::compressed(),
    );
    let branch = branches
        .iter()
        .find(|branch| {
            branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetBoosts { pokemon, old, new }
                        if *pokemon == p1
                            && new.def == old.def - 1
                            && new.spd == old.spd - 1
                )
            })
        })
        .expect("expected a close combat branch with self-inflicted drops");

    b.apply_instructions(&branch.instruction_list);
    b.reverse_instructions(&branch.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_self_drop_contrary_roundtrips_full_state() {
    let mut b = make_battle();
    let p1 = handle();
    let p2 = PokemonHandle::new(1, 0);
    b.get_pokemon_mut(p1).ability = Id::new("contrary");
    let before = normalized_state_json(&b);

    let branches = generate_hit_outcomes(
        &b,
        p1,
        p2,
        &Id::new("closecombat"),
        &BranchConfig::compressed(),
    );
    let branch = branches
        .iter()
        .find(|branch| {
            branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetBoosts { pokemon, old, new }
                        if *pokemon == p1
                            && new.def == old.def + 1
                            && new.spd == old.spd + 1
                )
            })
        })
        .expect("expected a close combat branch with contrary-flipped self boosts");

    b.apply_instructions(&branch.instruction_list);
    b.reverse_instructions(&branch.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_status_move_competitive_roundtrips_full_state() {
    let mut b = make_battle();
    let p1 = handle();
    let p2 = PokemonHandle::new(1, 0);
    b.get_pokemon_mut(p2).ability = Id::new("competitive");
    let before = normalized_state_json(&b);

    let branches = generate_hit_outcomes(
        &b,
        p1,
        p2,
        &Id::new("babydolleyes"),
        &BranchConfig::compressed(),
    );
    let branch = branches
        .iter()
        .find(|branch| {
            let atk_drop = branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetBoosts { pokemon, old, new }
                        if *pokemon == p2 && new.atk == old.atk - 1
                )
            });
            let spa_raise = branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetBoosts { pokemon, old, new }
                        if *pokemon == p2 && new.spa == old.spa + 2
                )
            });
            atk_drop && spa_raise
        })
        .expect("expected a competitive-reactive status-move branch");

    b.apply_instructions(&branch.instruction_list);
    b.reverse_instructions(&branch.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_status_move_lightning_rod_roundtrips_full_state() {
    let mut b = make_battle();
    let p1 = handle();
    let p2 = PokemonHandle::new(1, 0);
    b.get_pokemon_mut(p2).ability = Id::new("lightningrod");
    let before = normalized_state_json(&b);

    let branches = generate_hit_outcomes(
        &b,
        p1,
        p2,
        &Id::new("thunderwave"),
        &BranchConfig::compressed(),
    );
    let branch = branches
        .iter()
        .find(|branch| {
            let spa_raise = branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetBoosts { pokemon, old, new }
                        if *pokemon == p2 && new.spa == old.spa + 1
                )
            });
            let no_status = !branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetStatus { pokemon, .. } if *pokemon == p2
                )
            });
            spa_raise && no_status
        })
        .expect("expected a Lightning Rod branch that absorbs Thunder Wave and boosts SpA");

    b.apply_instructions(&branch.instruction_list);
    b.reverse_instructions(&branch.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_status_move_multi_drop_competitive_roundtrips_full_state() {
    let mut b = make_battle();
    let p1 = handle();
    let p2 = PokemonHandle::new(1, 0);
    b.get_pokemon_mut(p2).ability = Id::new("competitive");
    let before = normalized_state_json(&b);

    let branches = generate_hit_outcomes(
        &b,
        p1,
        p2,
        &Id::new("nobleroar"),
        &BranchConfig::compressed(),
    );
    let branch = branches
        .iter()
        .find(|branch| {
            let atk_drop = branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetBoosts { pokemon, old, new }
                        if *pokemon == p2 && new.atk == old.atk - 1
                )
            });
            let spa_net = branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetBoosts { pokemon, new, .. }
                        if *pokemon == p2 && new.spa == 1
                )
            });
            atk_drop && spa_net
        })
        .expect("expected a competitive-reactive multi-drop status branch");

    b.apply_instructions(&branch.instruction_list);
    b.reverse_instructions(&branch.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}

#[test]
fn generated_strength_sap_defiant_roundtrips_full_state() {
    let mut b = make_battle();
    let p1 = handle();
    let p2 = PokemonHandle::new(1, 0);
    b.get_pokemon_mut(p1).hp = 1;
    b.get_pokemon_mut(p2).ability = Id::new("defiant");
    b.get_pokemon_mut(p2).stats.atk = 100;
    let before = normalized_state_json(&b);

    let branches = generate_hit_outcomes(
        &b,
        p1,
        p2,
        &Id::new("strengthsap"),
        &BranchConfig::compressed(),
    );
    let branch = branches
        .iter()
        .find(|branch| {
            let healed = branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::Heal { pokemon, amount }
                        if *pokemon == p1 && *amount > 0
                )
            });
            let reacted = branch.instruction_list.iter().any(|inst| {
                matches!(
                    inst,
                    Instruction::SetBoosts { pokemon, new, .. }
                        if *pokemon == p2 && new.atk == 1
                )
            });
            healed && reacted
        })
        .expect("expected a Strength Sap branch with heal and defiant reaction");

    b.apply_instructions(&branch.instruction_list);
    b.reverse_instructions(&branch.instruction_list);

    assert_eq!(normalized_state_json(&b), before);
}
