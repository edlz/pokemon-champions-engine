use champions_engine::dex::species::SpeciesData;
use champions_engine::pokemon::Pokemon;
use champions_engine::pokemon_set::PokemonSet;
use champions_engine::side::Side;
use champions_engine::types::SideId;

fn test_species() -> SpeciesData {
    serde_json::from_value(serde_json::json!({
        "id": "pikachu",
        "name": "Pikachu",
        "num": 25,
        "types": ["Electric"],
        "baseStats": {
            "hp": 35,
            "atk": 55,
            "def": 40,
            "spa": 50,
            "spd": 50,
            "spe": 90
        },
        "abilities": {
            "0": "Static"
        }
    }))
    .unwrap()
}

fn test_pokemon(position: usize) -> Pokemon {
    let mut set = PokemonSet::default();
    set.name = format!("Mon{}", position + 1);
    set.species = "Pikachu".to_string();
    Pokemon::new(set, test_species(), position)
}

fn test_side(team_size: usize, active_slots: usize) -> Side {
    let pokemon = (0..team_size).map(test_pokemon).collect();
    Side::new(SideId::P1, "Tester".to_string(), pokemon, active_slots)
}

#[test]
fn set_active_slot_updates_reverse_lookup() {
    let mut side = test_side(3, 2);

    side.set_active_slot(0, Some(0));
    side.set_active_slot(1, Some(1));

    assert_eq!(side.active, vec![Some(0), Some(1)]);
    assert_eq!(side.current_slot(0), Some(0));
    assert_eq!(side.current_slot(1), Some(1));
    assert_eq!(side.current_slot(2), None);
}

#[test]
fn replace_and_swap_active_slots_keep_lookup_in_sync() {
    let mut side = test_side(4, 2);

    side.set_active_slot(0, Some(0));
    side.set_active_slot(1, Some(1));
    assert_eq!(side.replace_active(0, 3), Some(0));
    assert_eq!(side.current_slot(0), None);
    assert_eq!(side.current_slot(3), Some(0));

    side.swap_active_slots(0, 1);
    assert_eq!(side.active, vec![Some(1), Some(3)]);
    assert_eq!(side.current_slot(1), Some(0));
    assert_eq!(side.current_slot(3), Some(1));
}

#[test]
fn rebuild_active_slot_lookup_restores_consistency() {
    let mut side = test_side(4, 2);

    side.active[0] = Some(2);
    side.active[1] = Some(0);
    side.rebuild_active_slot_lookup();

    assert_eq!(side.current_slot(0), Some(1));
    assert_eq!(side.current_slot(2), Some(0));
    assert_eq!(side.current_slot(1), None);
    assert_eq!(side.current_slot(3), None);
}
