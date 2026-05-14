//! Harvest end-of-turn berry-restore tests.
//!
//! Harvest restores a consumed berry deterministically in sun (Sunny
//! Day or Desolate Land), and skips the restore otherwise. (The real
//! ability also restores at 50% outside sun, but the engine's
//! end-of-turn pipeline is single-branch, so we collapse the roll to
//! "no restore" out of sun.)

use champions_engine::battle::Battle;
use champions_engine::engine::generate_end_of_turn_instructions;
use champions_engine::id::Id;
use champions_engine::instruction::{Instruction, StateInstructions};
use champions_engine::pokemon_set::PokemonSet;
use champions_engine::prng::PrngSeed;
use champions_engine::stats::{Nature, StatsTable};
use champions_engine::types::{GameType, SideId, Weather};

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

fn make_battle(weather: Weather) -> Battle {
    let mut battle = champions_engine::battle::create_champions_battle(
        GameType::Singles,
        Some(PrngSeed::Gen5([1, 2, 3, 4])),
    );
    let data_dir = champions_engine::data_loader::find_data_dir()
        .expect("data directory not found — run tests from repo root");
    champions_engine::data_loader::load_champions_data(&mut battle.dex, &data_dir);

    let p1 = make_set("Tropius", "harvest", "", &["growth"]);
    let p2 = make_set("Blissey", "naturalcure", "", &["pound"]);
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
            pokemon.hp = 150;
        }
    }

    // Set the Tropius's last_item to a berry, no current item — i.e.
    // it just consumed a Sitrus Berry. Harvest restores it at EoT.
    battle.sides[0].pokemon[0].item = Id::none();
    battle.sides[0].pokemon[0].last_item = Id::new("sitrusberry");

    if weather != Weather::None {
        battle.field.set_weather(weather, None);
    }

    battle
}

fn restored_berry(si: &StateInstructions) -> bool {
    si.instruction_list.iter().any(|i| {
        matches!(i, Instruction::SetItem { new_item, .. } if new_item.as_str() == "sitrusberry")
    })
}

#[test]
fn harvest_in_sun_restores_berry() {
    let battle = make_battle(Weather::SunnyDay);
    let mut si = StateInstructions::new();
    generate_end_of_turn_instructions(&battle, &mut si);
    assert!(
        restored_berry(&si),
        "Harvest in sun must restore the consumed berry"
    );
}

#[test]
fn harvest_in_desolate_land_restores_berry() {
    let battle = make_battle(Weather::DesolateLand);
    let mut si = StateInstructions::new();
    generate_end_of_turn_instructions(&battle, &mut si);
    assert!(
        restored_berry(&si),
        "Harvest in Desolate Land must restore the consumed berry"
    );
}

#[test]
fn harvest_outside_sun_skips_restore() {
    let battle = make_battle(Weather::None);
    let mut si = StateInstructions::new();
    generate_end_of_turn_instructions(&battle, &mut si);
    assert!(
        !restored_berry(&si),
        "Harvest outside sun must not restore in the single-branch end-of-turn pipeline"
    );
}

#[test]
fn harvest_in_rain_skips_restore() {
    let battle = make_battle(Weather::RainDance);
    let mut si = StateInstructions::new();
    generate_end_of_turn_instructions(&battle, &mut si);
    assert!(
        !restored_berry(&si),
        "Harvest in rain (non-sun weather) must NOT restore in the single-branch EoT pipeline"
    );
}
