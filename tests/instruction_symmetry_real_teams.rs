//! Apply/reverse round-trip tests using REAL Champions team data.
//!
//! The other symmetry suites use a stub Pikachu fixture (no item, no
//! abilities that emit instructions on switch-in, identical move slots
//! on every test). MCTS in production walks trees from the middle of
//! actual battles where state is rich: items get consumed, volatiles
//! carry payload data, abilities modify boosts on entry, statuses
//! tick at end of turn, etc. These tests load real team JSON,
//! initialize stats the way the harness binary does, and run several
//! turns of varied move pairs through full apply/reverse cycles using
//! a full BattleState JSON oracle.

use champions_engine::battle::Battle;
use champions_engine::engine::{
    generate_end_of_turn_instructions, generate_instructions_from_choices, BranchConfig,
    ChoiceKind,
};
use champions_engine::id::Id;
use champions_engine::instruction::Instruction;
use champions_engine::pokemon::PokemonHandle;
use champions_engine::prng::PrngSeed;
use champions_engine::stats::{calc_all_stats, calc_pp};
use champions_engine::state::BattleState;
use champions_engine::types::{GameType, SideId};

fn snapshot(battle: &Battle) -> String {
    let mut state = BattleState::from_battle(battle);
    state.normalize();
    state
        .to_json()
        .expect("normalized BattleState should serialize")
}

/// Build a battle from inline TeamEntry-shaped JSON and bring it into
/// a turn-1-ready state with calculated stats and PP. Mirrors the
/// initialization that `replay`'s `init_battle_flat` performs but
/// stays inside the test crate so we don't depend on the binary.
fn build_real_battle(p1_team_json: &str, p2_team_json: &str, seed: PrngSeed) -> Battle {
    let p1_entries: Vec<champions_engine::test_helpers::TeamEntry> =
        serde_json::from_str(p1_team_json).expect("p1 team JSON parses");
    let p2_entries: Vec<champions_engine::test_helpers::TeamEntry> =
        serde_json::from_str(p2_team_json).expect("p2 team JSON parses");

    let mut battle = champions_engine::battle::create_champions_battle(GameType::Singles, Some(seed));
    let data_dir = champions_engine::data_loader::find_data_dir()
        .expect("data directory not found — run tests from repo root");
    champions_engine::data_loader::load_champions_data(&mut battle.dex, &data_dir);

    let p1_sets: Vec<_> = p1_entries
        .iter()
        .map(|e| champions_engine::test_helpers::build_set(e, &battle.dex, 50))
        .collect();
    let p2_sets: Vec<_> = p2_entries
        .iter()
        .map(|e| champions_engine::test_helpers::build_set(e, &battle.dex, 50))
        .collect();

    battle.set_player(SideId::P1, "P1".to_string(), p1_sets);
    battle.set_player(SideId::P2, "P2".to_string(), p2_sets);
    battle.start();

    for side_idx in 0..battle.sides.len() {
        let active_count = battle.sides[side_idx]
            .active_slots
            .min(battle.sides[side_idx].pokemon.len());
        for slot in 0..active_count {
            battle.sides[side_idx].set_active_slot(slot, Some(slot));
            battle.sides[side_idx].pokemon[slot].is_active = true;
        }
        for pi in 0..battle.sides[side_idx].pokemon.len() {
            let pokemon = &mut battle.sides[side_idx].pokemon[pi];
            let stats = calc_all_stats(
                &pokemon.species.base_stats,
                &pokemon.set.evs,
                pokemon.set.nature,
                false,
            );
            pokemon.stats = stats;
            pokemon.maxhp = pokemon.stats.hp as u32;
            pokemon.hp = pokemon.maxhp;
            pokemon.speed = pokemon.stats.spe as u32;
            let move_ids = pokemon.set.move_ids();
            let move_data: Vec<_> = move_ids
                .iter()
                .filter_map(|id| battle.dex.get_move(id).cloned())
                .collect();
            pokemon.init_move_slots(&move_data, calc_pp);
        }
    }
    battle
}

fn p1_handle() -> PokemonHandle {
    PokemonHandle::new(0, 0)
}
fn p2_handle() -> PokemonHandle {
    PokemonHandle::new(1, 0)
}

/// Generate move-pair instructions and pick the highest-percentage
/// branch as the canonical "applied" sequence.
fn move_pair_branch(
    battle: &mut Battle,
    p1_choice: &ChoiceKind,
    p2_choice: &ChoiceKind,
) -> Vec<Instruction> {
    let config = BranchConfig::compressed();
    let branches = generate_instructions_from_choices(
        battle,
        p1_handle(),
        p1_choice,
        p2_handle(),
        p2_choice,
        &config,
    );
    branches
        .into_iter()
        .filter(|b| b.percentage > 0.0)
        .max_by(|a, b| {
            a.percentage
                .partial_cmp(&b.percentage)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .expect("expected at least one non-empty branch")
        .instruction_list
}

/// Apply a turn (move pair + end-of-turn) and stash both layers in
/// apply order. End-of-turn must reverse first, then the move pair.
fn apply_turn(
    battle: &mut Battle,
    p1: &ChoiceKind,
    p2: &ChoiceKind,
    layers: &mut Vec<Vec<Instruction>>,
) -> bool {
    let move_insts = move_pair_branch(battle, p1, p2);
    battle.apply_instructions(&move_insts);
    layers.push(move_insts);

    let mut eot = champions_engine::instruction::StateInstructions::new();
    generate_end_of_turn_instructions(battle, &mut eot);
    battle.apply_instructions(&eot.instruction_list);
    layers.push(eot.instruction_list);

    !battle.ended
}

fn unwind_to_baseline(battle: &mut Battle, mut layers: Vec<Vec<Instruction>>) {
    while let Some(layer) = layers.pop() {
        battle.reverse_instructions(&layer);
    }
}

const HEATRAN_VS_GARCHOMP_P1: &str = r#"[
    {
        "species": "Heatran",
        "ability": "flashfire",
        "item": "leftovers",
        "moves": ["lavaplume", "earthpower", "stealthrock", "willowisp"],
        "nature": "Calm",
        "evs": {"hp": 252, "atk": 0, "def": 4, "spa": 0, "spd": 252, "spe": 0}
    },
    {
        "species": "Slowking",
        "ability": "regenerator",
        "item": "twistedspoon",
        "moves": ["scald", "psychic", "trickroom", "chillyreception"],
        "nature": "Modest",
        "evs": {"hp": 252, "atk": 0, "def": 0, "spa": 252, "spd": 4, "spe": 0}
    }
]"#;

const HEATRAN_VS_GARCHOMP_P2: &str = r#"[
    {
        "species": "Garchomp",
        "ability": "roughskin",
        "item": "yacheberry",
        "moves": ["earthquake", "dragonclaw", "stoneedge", "swordsdance"],
        "nature": "Jolly",
        "evs": {"hp": 0, "atk": 252, "def": 0, "spa": 0, "spd": 4, "spe": 252}
    },
    {
        "species": "Corviknight",
        "ability": "pressure",
        "item": "rockyhelmet",
        "moves": ["bravebird", "ironhead", "bulkup", "roost"],
        "nature": "Impish",
        "evs": {"hp": 252, "atk": 0, "def": 252, "spa": 0, "spd": 4, "spe": 0}
    }
]"#;

#[test]
fn real_team_single_turn_round_trips() {
    let mut battle = build_real_battle(
        HEATRAN_VS_GARCHOMP_P1,
        HEATRAN_VS_GARCHOMP_P2,
        PrngSeed::Gen5([1, 2, 3, 4]),
    );
    let baseline = snapshot(&battle);

    let p1 = ChoiceKind::move_simple(Id::new("lavaplume"));
    let p2 = ChoiceKind::move_simple(Id::new("earthquake"));
    let insts = move_pair_branch(&mut battle, &p1, &p2);
    battle.apply_instructions(&insts);
    let mid = snapshot(&battle);
    assert_ne!(baseline, mid, "real-team turn should mutate state");

    battle.reverse_instructions(&insts);
    assert_eq!(
        baseline,
        snapshot(&battle),
        "real-team round trip diverged"
    );
}

#[test]
fn real_team_multi_turn_with_status_round_trips() {
    let mut battle = build_real_battle(
        HEATRAN_VS_GARCHOMP_P1,
        HEATRAN_VS_GARCHOMP_P2,
        PrngSeed::Gen5([5, 6, 7, 8]),
    );
    let baseline = snapshot(&battle);
    let mut layers = Vec::new();

    // Burn, hazard chip, status moves, item interactions.
    let plan = [
        (
            ChoiceKind::move_simple(Id::new("willowisp")),
            ChoiceKind::move_simple(Id::new("swordsdance")),
        ),
        (
            ChoiceKind::move_simple(Id::new("stealthrock")),
            ChoiceKind::move_simple(Id::new("dragonclaw")),
        ),
        (
            ChoiceKind::move_simple(Id::new("lavaplume")),
            ChoiceKind::move_simple(Id::new("earthquake")),
        ),
        (
            ChoiceKind::move_simple(Id::new("earthpower")),
            ChoiceKind::move_simple(Id::new("stoneedge")),
        ),
    ];

    for (p1, p2) in &plan {
        if !apply_turn(&mut battle, p1, p2, &mut layers) {
            break;
        }
    }
    let mid = snapshot(&battle);
    assert_ne!(
        baseline, mid,
        "multi-turn real sequence should mutate state"
    );

    unwind_to_baseline(&mut battle, layers);
    assert_eq!(
        baseline,
        snapshot(&battle),
        "real-team multi-turn unwind didn't return to baseline"
    );
}

#[test]
fn real_team_switch_chain_round_trips() {
    let mut battle = build_real_battle(
        HEATRAN_VS_GARCHOMP_P1,
        HEATRAN_VS_GARCHOMP_P2,
        PrngSeed::Gen5([9, 10, 11, 12]),
    );
    let baseline = snapshot(&battle);
    let mut layers = Vec::new();

    let plan = [
        // Heatran switches out → Slowking (Regenerator restores HP).
        (
            ChoiceKind::Switch(1),
            ChoiceKind::move_simple(Id::new("dragonclaw")),
        ),
        // Slowking sets Trick Room.
        (
            ChoiceKind::move_simple(Id::new("trickroom")),
            ChoiceKind::move_simple(Id::new("swordsdance")),
        ),
        // Garchomp switches into Corviknight (Rocky Helmet on switch in).
        (
            ChoiceKind::move_simple(Id::new("psychic")),
            ChoiceKind::Switch(1),
        ),
        // Corviknight Roosts; Slowking attacks.
        (
            ChoiceKind::move_simple(Id::new("scald")),
            ChoiceKind::move_simple(Id::new("roost")),
        ),
    ];

    for (p1, p2) in &plan {
        if !apply_turn(&mut battle, p1, p2, &mut layers) {
            break;
        }
    }

    unwind_to_baseline(&mut battle, layers);
    assert_eq!(
        baseline,
        snapshot(&battle),
        "real-team switch chain unwind didn't return to baseline"
    );
}

const PARADOX_BOOSTER_P1: &str = r#"[
    {
        "species": "Roaring Moon",
        "ability": "protosynthesis",
        "item": "boosterenergy",
        "moves": ["knockoff", "earthquake", "dragondance", "ironhead"],
        "nature": "Jolly",
        "evs": {"hp": 0, "atk": 252, "def": 0, "spa": 0, "spd": 4, "spe": 252}
    },
    {
        "species": "Iron Valiant",
        "ability": "quarkdrive",
        "item": "boosterenergy",
        "moves": ["closecombat", "knockoff", "swordsdance", "spiritbreak"],
        "nature": "Jolly",
        "evs": {"hp": 0, "atk": 252, "def": 0, "spa": 0, "spd": 4, "spe": 252}
    }
]"#;

const PARADOX_BOOSTER_P2: &str = r#"[
    {
        "species": "Heatran",
        "ability": "flashfire",
        "item": "leftovers",
        "moves": ["magmastorm", "earthpower", "stealthrock", "taunt"],
        "nature": "Modest",
        "evs": {"hp": 252, "atk": 0, "def": 4, "spa": 252, "spd": 0, "spe": 0}
    },
    {
        "species": "Garchomp",
        "ability": "roughskin",
        "item": "rockyhelmet",
        "moves": ["earthquake", "stealthrock", "stoneedge", "scaleshot"],
        "nature": "Jolly",
        "evs": {"hp": 252, "atk": 0, "def": 4, "spa": 0, "spd": 0, "spe": 252}
    }
]"#;

#[test]
fn booster_energy_consumption_round_trips() {
    // Booster Energy + Protosynthesis / Quark Drive consumes the item
    // on switch-in if the field condition isn't already up. Ensures
    // the SetItem + AddVolatile chain reverses cleanly.
    let mut battle = build_real_battle(
        PARADOX_BOOSTER_P1,
        PARADOX_BOOSTER_P2,
        PrngSeed::Gen5([13, 14, 15, 16]),
    );
    let baseline = snapshot(&battle);
    let mut layers = Vec::new();

    let plan = [
        (
            ChoiceKind::move_simple(Id::new("dragondance")),
            ChoiceKind::move_simple(Id::new("stealthrock")),
        ),
        (
            ChoiceKind::move_simple(Id::new("knockoff")),
            ChoiceKind::move_simple(Id::new("magmastorm")),
        ),
        (
            ChoiceKind::move_simple(Id::new("earthquake")),
            ChoiceKind::move_simple(Id::new("taunt")),
        ),
    ];

    for (p1, p2) in &plan {
        if !apply_turn(&mut battle, p1, p2, &mut layers) {
            break;
        }
    }

    unwind_to_baseline(&mut battle, layers);
    assert_eq!(
        baseline,
        snapshot(&battle),
        "Booster Energy + Paradox ability sequence should round-trip"
    );
}

const VOLATILES_RICH_P1: &str = r#"[
    {
        "species": "Slowking",
        "ability": "regenerator",
        "item": "leftovers",
        "moves": ["psychic", "thunderwave", "calmmind", "yawn"],
        "nature": "Bold",
        "evs": {"hp": 252, "atk": 0, "def": 252, "spa": 0, "spd": 4, "spe": 0}
    },
    {
        "species": "Toxapex",
        "ability": "regenerator",
        "item": "blacksludge",
        "moves": ["scald", "toxic", "recover", "haze"],
        "nature": "Bold",
        "evs": {"hp": 252, "atk": 0, "def": 252, "spa": 0, "spd": 4, "spe": 0}
    }
]"#;

const VOLATILES_RICH_P2: &str = r#"[
    {
        "species": "Sableye",
        "ability": "prankster",
        "item": "leftovers",
        "moves": ["taunt", "willowisp", "encore", "knockoff"],
        "nature": "Impish",
        "evs": {"hp": 252, "atk": 0, "def": 252, "spa": 0, "spd": 4, "spe": 0}
    },
    {
        "species": "Tyranitar",
        "ability": "sandstream",
        "item": "choiceband",
        "moves": ["earthquake", "stoneedge", "crunch", "icepunch"],
        "nature": "Adamant",
        "evs": {"hp": 0, "atk": 252, "def": 4, "spa": 0, "spd": 0, "spe": 252}
    }
]"#;

#[test]
fn rich_volatiles_round_trip() {
    // Encore, Taunt, Yawn, Toxic — these volatiles carry effect-state
    // payload (move id, duration, source, counter) that has to round
    // trip exactly. Sand Stream weather + Black Sludge / Leftovers
    // residual healing also stress the EoT path.
    let mut battle = build_real_battle(
        VOLATILES_RICH_P1,
        VOLATILES_RICH_P2,
        PrngSeed::Gen5([17, 18, 19, 20]),
    );
    let baseline = snapshot(&battle);
    let mut layers = Vec::new();

    let plan = [
        (
            ChoiceKind::move_simple(Id::new("calmmind")),
            ChoiceKind::move_simple(Id::new("taunt")),
        ),
        (
            ChoiceKind::move_simple(Id::new("yawn")),
            ChoiceKind::move_simple(Id::new("encore")),
        ),
        (
            ChoiceKind::move_simple(Id::new("psychic")),
            ChoiceKind::move_simple(Id::new("willowisp")),
        ),
        (
            ChoiceKind::Switch(1),
            ChoiceKind::move_simple(Id::new("knockoff")),
        ),
        (
            ChoiceKind::move_simple(Id::new("toxic")),
            ChoiceKind::Switch(1),
        ),
    ];

    for (p1, p2) in &plan {
        if !apply_turn(&mut battle, p1, p2, &mut layers) {
            break;
        }
    }

    unwind_to_baseline(&mut battle, layers);
    assert_eq!(
        baseline,
        snapshot(&battle),
        "rich-volatile sequence didn't unwind to baseline"
    );
}

const KINGAMBIT_P1: &str = r#"[
    {
        "species": "Kingambit",
        "ability": "supremeoverlord",
        "item": "blackglasses",
        "moves": ["kowtowcleave", "ironhead", "swordsdance", "suckerpunch"],
        "nature": "Adamant",
        "evs": {"hp": 252, "atk": 252, "def": 0, "spa": 0, "spd": 0, "spe": 4}
    },
    {
        "species": "Garchomp",
        "ability": "roughskin",
        "item": "yacheberry",
        "moves": ["earthquake", "dragonclaw", "stoneedge", "swordsdance"],
        "nature": "Jolly",
        "evs": {"hp": 0, "atk": 252, "def": 0, "spa": 0, "spd": 4, "spe": 252}
    }
]"#;

const KINGAMBIT_P2: &str = r#"[
    {
        "species": "Pelipper",
        "ability": "drizzle",
        "item": "damprock",
        "moves": ["hurricane", "scald", "uturn", "tailwind"],
        "nature": "Bold",
        "evs": {"hp": 252, "atk": 0, "def": 252, "spa": 0, "spd": 4, "spe": 0}
    },
    {
        "species": "Corviknight",
        "ability": "pressure",
        "item": "rockyhelmet",
        "moves": ["bravebird", "ironhead", "bulkup", "roost"],
        "nature": "Impish",
        "evs": {"hp": 252, "atk": 0, "def": 252, "spa": 0, "spd": 4, "spe": 0}
    }
]"#;

#[test]
fn switch_in_ability_chains_round_trip() {
    // Drizzle on switch-in (rain weather), Supreme Overlord (currently
    // doesn't surface a volatile per our recent fix unless allies fall),
    // Sucker Punch priority interaction. Two switches + a hazard +
    // weather flip exercises the chained switch-in ability code path.
    let mut battle = build_real_battle(
        KINGAMBIT_P1,
        KINGAMBIT_P2,
        PrngSeed::Gen5([21, 22, 23, 24]),
    );
    let baseline = snapshot(&battle);
    let mut layers = Vec::new();

    let plan = [
        (
            ChoiceKind::move_simple(Id::new("swordsdance")),
            ChoiceKind::move_simple(Id::new("scald")),
        ),
        (
            ChoiceKind::move_simple(Id::new("kowtowcleave")),
            ChoiceKind::move_simple(Id::new("uturn")),
        ),
        // Pelipper U-turn → Corviknight switch-in. Rocky Helmet eligible.
        (
            ChoiceKind::move_simple(Id::new("ironhead")),
            ChoiceKind::move_simple(Id::new("bulkup")),
        ),
        (
            ChoiceKind::Switch(1),
            ChoiceKind::move_simple(Id::new("bravebird")),
        ),
    ];

    for (p1, p2) in &plan {
        if !apply_turn(&mut battle, p1, p2, &mut layers) {
            break;
        }
    }

    unwind_to_baseline(&mut battle, layers);
    assert_eq!(
        baseline,
        snapshot(&battle),
        "switch-in ability chain didn't unwind to baseline"
    );
}
