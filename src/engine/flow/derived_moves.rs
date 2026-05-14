//! Z-Move and Max-Move derivation. Status moves are not handled here:
//! status-move Z-effects (boosts, resets) are not modeled.

use crate::battle::Battle;
use crate::dex::moves::{BoolOrString, MoveData, SecondaryEffect};
use crate::id::Id;
use crate::stats::BoostsTable;
use crate::types::{Category, PokemonType};

/// Register a generic Z-Move keyed off `base_move_id`. Returns `None`
/// for status moves and types without a generic Z-Move (Stellar / Unknown).
pub fn register_basic_z_move(battle: &mut Battle, base_move_id: &Id) -> Option<Id> {
    let base_move = battle.dex.get_move(base_move_id)?.clone();
    if base_move.category == Category::Status {
        return None;
    }
    let z_move_id = generic_z_move_id_for_type(base_move.move_type)?;
    let mut z_move = battle.dex.get_move(&z_move_id)?.clone();
    z_move.base_power = base_move
        .z_move
        .as_ref()
        .and_then(|z| z.base_power)
        .unwrap_or_else(|| z_move_base_power(base_move.base_power));
    z_move.category = base_move.category;
    z_move.move_type = base_move.move_type;
    // Z-Moves derived from spread bases become single-target so the
    // 0.75 spread reduction doesn't apply.
    z_move.target = match base_move.target {
        crate::types::MoveTarget::AllAdjacentFoes
        | crate::types::MoveTarget::AllAdjacent => crate::types::MoveTarget::Normal,
        other => other,
    };
    z_move.is_z = BoolOrString::Bool(true);
    z_move.status = None;
    z_move.boosts = None;
    z_move.secondary = None;
    z_move.secondaries = None;
    z_move.derived_from_base = Some(base_move_id.clone());
    battle.dex.register_move(z_move);
    Some(z_move_id)
}

/// Register a generic Max Move keyed off `base_move_id`. Status moves
/// convert to `maxguard`; types without a generic Max Move (Stellar /
/// Unknown) yield `None`.
pub fn register_basic_max_move(battle: &mut Battle, base_move_id: &Id) -> Option<Id> {
    let base_move = battle.dex.get_move(base_move_id)?.clone();
    if base_move.category == Category::Status {
        let maxguard_id = Id::new("maxguard");
        if battle.dex.get_move(&maxguard_id).is_some() {
            return Some(maxguard_id);
        }
        return None;
    }
    let template_id = generic_max_move_id_for_type(base_move.move_type)?;
    let mut max_move = battle.dex.get_move(&template_id)?.clone();
    let table_bp = max_move_base_power(base_move.base_power, base_move.move_type);
    let override_bp = base_move.max_move.as_ref().map(|m| m.base_power).filter(|bp| *bp > 0);
    max_move.base_power = override_bp.unwrap_or(table_bp);
    max_move.category = base_move.category;
    max_move.move_type = base_move.move_type;
    max_move.is_max = BoolOrString::Bool(true);
    max_move.status = None;
    max_move.boosts = None;
    max_move.secondary = None;
    max_move.secondaries = None;
    max_move.self_effect = None;
    apply_basic_max_move_field_effect(&mut max_move);
    apply_basic_max_move_stat_effect(&mut max_move);
    max_move.derived_from_base = Some(base_move_id.clone());
    // Encode the base move into the registered id so two attackers using
    // different bases (e.g. Close Combat and Body Press → Max Knuckle)
    // don't clobber each other's BP/category in the dex.
    let max_move_id = Id::new(&format!(
        "{}__{}",
        template_id.as_str(),
        base_move_id.as_str()
    ));
    max_move.id = max_move_id.clone();
    battle.dex.register_move(max_move);
    Some(max_move_id)
}

fn generic_z_move_id_for_type(move_type: PokemonType) -> Option<Id> {
    let id = match move_type {
        PokemonType::Normal => "breakneckblitz",
        PokemonType::Fire => "infernooverdrive",
        PokemonType::Water => "hydrovortex",
        PokemonType::Electric => "gigavolthavoc",
        PokemonType::Grass => "bloomdoom",
        PokemonType::Ice => "subzeroslammer",
        PokemonType::Fighting => "alloutpummeling",
        PokemonType::Poison => "aciddownpour",
        PokemonType::Ground => "tectonicrage",
        PokemonType::Flying => "supersonicskystrike",
        PokemonType::Psychic => "shatteredpsyche",
        PokemonType::Bug => "savagespinout",
        PokemonType::Rock => "continentalcrush",
        PokemonType::Ghost => "neverendingnightmare",
        PokemonType::Dragon => "devastatingdrake",
        PokemonType::Dark => "blackholeeclipse",
        PokemonType::Steel => "corkscrewcrash",
        PokemonType::Fairy => "twinkletackle",
        PokemonType::Stellar | PokemonType::Unknown => return None,
    };
    Some(Id::new(id))
}

fn generic_max_move_id_for_type(move_type: PokemonType) -> Option<Id> {
    let id = match move_type {
        PokemonType::Normal => "maxstrike",
        PokemonType::Fire => "maxflare",
        PokemonType::Water => "maxgeyser",
        PokemonType::Electric => "maxlightning",
        PokemonType::Grass => "maxovergrowth",
        PokemonType::Ice => "maxhailstorm",
        PokemonType::Fighting => "maxknuckle",
        PokemonType::Poison => "maxooze",
        PokemonType::Ground => "maxquake",
        PokemonType::Flying => "maxairstream",
        PokemonType::Psychic => "maxmindstorm",
        PokemonType::Bug => "maxflutterby",
        PokemonType::Rock => "maxrockfall",
        PokemonType::Ghost => "maxphantasm",
        PokemonType::Dragon => "maxwyrmwind",
        PokemonType::Dark => "maxdarkness",
        PokemonType::Steel => "maxsteelspike",
        PokemonType::Fairy => "maxstarfall",
        PokemonType::Stellar | PokemonType::Unknown => return None,
    };
    Some(Id::new(id))
}

fn z_move_base_power(base_power: u32) -> u32 {
    if base_power == 0 {
        return 100;
    }
    if base_power >= 140 {
        return 200;
    }
    if base_power >= 130 {
        return 195;
    }
    if base_power >= 120 {
        return 190;
    }
    if base_power >= 110 {
        return 185;
    }
    if base_power >= 100 {
        return 180;
    }
    if base_power >= 90 {
        return 175;
    }
    if base_power >= 80 {
        return 160;
    }
    if base_power >= 70 {
        return 140;
    }
    if base_power >= 60 {
        return 120;
    }
    100
}

fn max_move_base_power(base_power: u32, move_type: PokemonType) -> u32 {
    let bp = base_power;
    match move_type {
        PokemonType::Fighting | PokemonType::Poison => match bp {
            0..=39 => 70,
            40..=49 => 75,
            50..=59 => 80,
            60..=69 => 85,
            70..=99 => 90,
            100..=139 => 95,
            _ => 100,
        },
        _ => match bp {
            0..=39 => 90,
            40..=49 => 100,
            50..=59 => 110,
            60..=69 => 120,
            70..=99 => 130,
            100..=139 => 140,
            _ => 150,
        },
    }
}

fn apply_basic_max_move_stat_effect(move_data: &mut MoveData) {
    let mut self_boost = BoostsTable::default();
    let mut foe_boost = BoostsTable::default();
    let mut user_boost = false;
    let mut target_boost = false;
    match move_data.id.as_str() {
        "maxknuckle" => {
            self_boost.atk = 1;
            user_boost = true;
        }
        "maxairstream" => {
            self_boost.spe = 1;
            user_boost = true;
        }
        "maxooze" => {
            self_boost.spa = 1;
            user_boost = true;
        }
        "maxquake" => {
            self_boost.spd = 1;
            user_boost = true;
        }
        "maxsteelspike" => {
            self_boost.def = 1;
            user_boost = true;
        }
        "maxstrike" => {
            foe_boost.spe = -1;
            target_boost = true;
        }
        "maxflutterby" => {
            foe_boost.spa = -1;
            target_boost = true;
        }
        "maxphantasm" => {
            foe_boost.def = -1;
            target_boost = true;
        }
        "maxwyrmwind" => {
            foe_boost.atk = -1;
            target_boost = true;
        }
        "maxdarkness" => {
            foe_boost.spd = -1;
            target_boost = true;
        }
        _ => {}
    }
    if user_boost {
        // Route via `self_effect` (move.self) rather than `secondaries`
        // so Sheer Force (which strips `secondaries`) doesn't suppress
        // these user-side boosts.
        move_data.self_effect = Some(SecondaryEffect {
            chance: None,
            boosts: Some(self_boost),
            apply_to_allies_and_self: true,
            ..SecondaryEffect::default()
        });
    }
    if target_boost {
        // Foe debuffs are routed through `self_effect` with
        // `apply_to_foes` so the boost lands on every live foe (both
        // adjacent foes in doubles) and Sheer Force can't strip it.
        move_data.self_effect = Some(SecondaryEffect {
            chance: None,
            boosts: Some(foe_boost),
            apply_to_foes: true,
            ..SecondaryEffect::default()
        });
    }
}

fn apply_basic_max_move_field_effect(move_data: &mut MoveData) {
    move_data.weather = None;
    move_data.terrain = None;
    match move_data.id.as_str() {
        "maxflare" => move_data.weather = Some("SunnyDay".to_string()),
        "maxgeyser" => move_data.weather = Some("RainDance".to_string()),
        "maxrockfall" => move_data.weather = Some("Sandstorm".to_string()),
        "maxhailstorm" => move_data.weather = Some("Hail".to_string()),
        "maxlightning" => move_data.terrain = Some("ElectricTerrain".to_string()),
        "maxovergrowth" => move_data.terrain = Some("GrassyTerrain".to_string()),
        "maxmindstorm" => move_data.terrain = Some("PsychicTerrain".to_string()),
        "maxstarfall" => move_data.terrain = Some("MistyTerrain".to_string()),
        _ => {}
    }
}
