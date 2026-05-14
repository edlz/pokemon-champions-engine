//! JSON data loader for the Dex. Functions are silent on missing/unparseable input.

use std::collections::HashMap;
use std::path::Path;

use crate::dex::abilities::AbilityData;
use crate::dex::items::ItemData;
use crate::dex::moves::MoveData;
use crate::dex::species::SpeciesData;
use crate::dex::Dex;

pub fn load_species_file(dex: &mut Dex, path: &Path) -> usize {
    if !path.exists() {
        return 0;
    }
    let Ok(content) = std::fs::read_to_string(path) else {
        return 0;
    };
    let Ok(species_map) = serde_json::from_str::<HashMap<String, SpeciesData>>(&content) else {
        return 0;
    };
    let mut count = 0;
    for (_, mut species) in species_map {
        if let Some(existing) = dex.get_species(&species.id) {
            if species.gender.is_none() {
                species.gender = existing.gender.clone();
            }
            if species.gender_ratio.is_none() {
                species.gender_ratio = existing.gender_ratio;
            }
        }
        dex.register_species(species);
        count += 1;
    }
    count
}

pub fn load_moves_file(dex: &mut Dex, path: &Path) -> usize {
    if !path.exists() {
        return 0;
    }
    let Ok(content) = std::fs::read_to_string(path) else {
        return 0;
    };
    let Ok(map) = serde_json::from_str::<HashMap<String, serde_json::Value>>(&content) else {
        return 0;
    };
    let mut count = 0;
    for val in map.values() {
        if let Ok(md) = serde_json::from_value::<MoveData>(val.clone()) {
            dex.register_move(md);
            count += 1;
        }
    }
    count
}

pub fn load_items_file(dex: &mut Dex, path: &Path) -> usize {
    if !path.exists() {
        return 0;
    }
    let Ok(content) = std::fs::read_to_string(path) else {
        return 0;
    };
    let Ok(map) = serde_json::from_str::<HashMap<String, serde_json::Value>>(&content) else {
        return 0;
    };
    let mut count = 0;
    for val in map.values() {
        if let Ok(item) = serde_json::from_value::<ItemData>(val.clone()) {
            dex.register_item(item);
            count += 1;
        }
    }
    count
}

pub fn load_abilities_file(dex: &mut Dex, path: &Path) -> usize {
    if !path.exists() {
        return 0;
    }
    let Ok(content) = std::fs::read_to_string(path) else {
        return 0;
    };
    let Ok(map) = serde_json::from_str::<HashMap<String, serde_json::Value>>(&content) else {
        return 0;
    };
    let mut count = 0;
    for val in map.values() {
        if let Ok(ability) = serde_json::from_value::<AbilityData>(val.clone()) {
            dex.register_ability(ability);
            count += 1;
        }
    }
    count
}

/// Loads the base `gen9/` layer first, then overlays `formats/{format}/`. `format` is
/// currently `"m-a"` (Champions) or `"all"` (full Gen 9 dex with every mechanic enabled).
pub fn load_format_data(dex: &mut Dex, base_dir: &Path, format: &str) {
    let gen9 = base_dir.join("gen9");
    load_species_file(dex, &gen9.join("pokemon.json"));
    load_moves_file(dex, &gen9.join("moves.json"));

    let format_dir = base_dir.join("formats").join(format);
    load_species_file(dex, &format_dir.join("pokemon.json"));
    load_moves_file(dex, &format_dir.join("moves.json"));
    load_items_file(dex, &format_dir.join("items.json"));
    load_abilities_file(dex, &format_dir.join("abilities.json"));
    crate::dex::conditions::register_conditions(dex);
}

/// Alias for `load_format_data(dex, base_dir, "m-a")`.
pub fn load_champions_data(dex: &mut Dex, data_dir: &Path) {
    load_format_data(dex, data_dir, "m-a");
}

/// Honors `CHAMPIONS_DATA_DIR`, then falls back to `./data` and `../data`.
pub fn find_data_dir() -> Option<std::path::PathBuf> {
    if let Ok(p) = std::env::var("CHAMPIONS_DATA_DIR") {
        let path = std::path::PathBuf::from(p);
        if path.exists() {
            return Some(path);
        }
    }
    [
        std::path::PathBuf::from("data"),
        std::path::PathBuf::from("../data"),
    ]
    .into_iter()
    .find(|p| p.exists())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::create_champions_battle;
    use crate::id::Id;
    use crate::types::GameType;

    #[test]
    fn load_format_all_includes_full_gen9_dex_and_mechanic_moves() {
        let mut battle = create_champions_battle(GameType::Singles, None);
        let dir = find_data_dir().expect("engine data dir");
        load_format_data(&mut battle.dex, &dir, "all");

        // Species outside the Champions OU subset must be present.
        assert!(battle.dex.get_species(&Id::new("groudon")).is_some());
        assert!(battle.dex.get_species(&Id::new("charizard")).is_some());

        // Z-crystal items must carry the z_move marker the legal-action
        // gate keys off.
        let firiumz = battle
            .dex
            .get_item(&Id::new("firiumz"))
            .expect("firiumz item");
        assert!(firiumz.z_move.is_some());

        // Z-Move and Max-Move base move ids the engine's derived-move
        // helpers expect to exist.
        assert!(battle.dex.get_move(&Id::new("breakneckblitz")).is_some());
        assert!(battle.dex.get_move(&Id::new("maxflare")).is_some());
    }
}

