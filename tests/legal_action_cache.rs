use champions_engine::battle::Battle;
use champions_engine::data_loader;
use champions_engine::legal_action_cache::{LegalActionCache, LegalActionCacheKey};
use champions_engine::legal_actions::LegalActions;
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

fn setup_singles() -> Battle {
    let mut battle = champions_engine::battle::create_champions_battle(GameType::Singles, None);
    let data_dir = data_loader::find_data_dir().expect("engine data dir");
    data_loader::load_champions_data(&mut battle.dex, &data_dir);

    let p1 = [make_entry("Pikachu", "Static", "", &["Thunderbolt", "Quick Attack"]),
        make_entry("Venusaur", "Overgrow", "", &["Pound"])];
    let p2 = [make_entry("Charizard", "Blaze", "", &["Flamethrower"]),
        make_entry("Blastoise", "Torrent", "", &["Pound"])];

    let p1_sets: Vec<_> = p1.iter().map(|e| build_set(e, &battle.dex, 50)).collect();
    let p2_sets: Vec<_> = p2.iter().map(|e| build_set(e, &battle.dex, 50)).collect();
    battle.set_player(SideId::P1, "P1".to_string(), p1_sets);
    battle.set_player(SideId::P2, "P2".to_string(), p2_sets);
    battle.start();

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
        battle.sides[side_idx].active = vec![Some(0)];
        let pkmn_count = battle.sides[side_idx].pokemon.len();
        for i in 0..pkmn_count {
            let pkmn = &mut battle.sides[side_idx].pokemon[i];
            pkmn.is_active = i == 0;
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
            pkmn.resolve_move_slot_indices(&battle.dex);
        }
    }

    battle
}

fn action_count(actions: &LegalActions) -> usize {
    match actions {
        LegalActions::Singles(choices) => choices.len(),
        LegalActions::Doubles(combos) => combos.len(),
        LegalActions::ForceSwitch(groups) => groups.iter().map(Vec::len).sum(),
        LegalActions::TeamPreview(actions) => actions.len(),
    }
}

#[test]
fn legal_action_cache_reuses_actions_for_same_state_and_side() {
    let battle = setup_singles();
    let mut cache = LegalActionCache::new();
    let key = LegalActionCacheKey {
        state_hash: 0xabc,
        side: 0,
    };

    let first_count = action_count(cache.get_or_insert(key, &battle, 0));
    assert!(first_count > 0);
    assert_eq!(cache.stats().misses, 1);
    assert_eq!(cache.stats().hits, 0);

    let second_count = action_count(cache.get_or_insert(key, &battle, 0));
    assert_eq!(second_count, first_count);
    assert_eq!(cache.stats().misses, 1);
    assert_eq!(cache.stats().hits, 1);
    assert_eq!(cache.stats().entries, 1);
}

#[test]
fn legal_action_cache_keys_include_side_and_can_clear() {
    let battle = setup_singles();
    let mut cache = LegalActionCache::new();

    let p1_key = LegalActionCacheKey {
        state_hash: 0xdef,
        side: 0,
    };
    let p2_key = LegalActionCacheKey {
        state_hash: 0xdef,
        side: 1,
    };

    let _ = cache.get_or_insert(p1_key, &battle, 0);
    let _ = cache.get_or_insert(p2_key, &battle, 1);
    assert_eq!(cache.stats().entries, 2);
    assert_eq!(cache.stats().misses, 2);

    cache.clear();
    assert_eq!(cache.stats().entries, 0);
    assert_eq!(cache.stats().hits, 0);
    assert_eq!(cache.stats().misses, 0);
}

#[test]
fn move_slots_can_cache_dex_move_indices() {
    let battle = setup_singles();
    let pokemon = &battle.sides[0].pokemon[0];

    for slot in &pokemon.move_slots {
        let index = slot.move_index.expect("move slot should have dex index");
        let move_data = battle
            .dex
            .get_move_by_index(index)
            .expect("indexed move should exist");
        assert_eq!(move_data.id, slot.id);
    }
}
