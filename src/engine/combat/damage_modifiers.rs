use super::*;

pub(crate) fn item_bp_modifier(
    battle: &Battle,
    source: PokemonHandle,
    attacker: &Pokemon,
    move_type: PokemonType,
    category: Category,
) -> (u64, u64) {
    if item_is_suppressed_now(battle, source) {
        return (1, 1);
    }
    let item = attacker.item.as_str();
    match item {
        "muscleband" if category == Category::Physical => return (4505, 4096),
        "wiseglasses" if category == Category::Special => return (4505, 4096),
        "cornerstonemask" if attacker.species.name.starts_with("Ogerpon-Cornerstone") => {
            return (4915, 4096);
        }
        "hearthflamemask" if attacker.species.name.starts_with("Ogerpon-Hearthflame") => {
            return (4915, 4096);
        }
        "wellspringmask" if attacker.species.name.starts_with("Ogerpon-Wellspring") => {
            return (4915, 4096);
        }
        _ => {}
    }
    if category != Category::Status {
        if let Some(gem_type) = gem_item_type(item) {
            if gem_type == move_type {
                return (5325, 4096);
            }
        }
        if matches!(item, "pinkbow" | "polkadotbow") && move_type == PokemonType::Normal {
            return (4505, 4096);
        }
    }
    if let Some(boosted) = type_boosting_item_type(item) {
        if boosted == move_type {
            return (4915, 4096);
        }
    }
    (1, 1)
}

pub(crate) fn attacker_item_damage_modifier(
    battle: &Battle,
    source: PokemonHandle,
    attacker: &Pokemon,
    _category: Category,
    _move_type: PokemonType,
) -> (u64, u64) {
    if item_is_suppressed_now(battle, source) {
        return (1, 1);
    }
    let item = attacker.item.as_str();
    match item {
        "lifeorb" => (5324, 4096),
        "metronome" => {
            let consecutive = attacker
                .volatiles
                .get(&ID_METRONOMEITEM)
                .and_then(|state| state.get("numConsecutive"))
                .and_then(crate::effect::EffectValue::as_int)
                .unwrap_or(0)
                .clamp(0, 5) as usize;
            const DMG_MOD: [(u64, u64); 6] = [
                (4096, 4096),
                (4915, 4096),
                (5734, 4096),
                (6553, 4096),
                (7372, 4096),
                (8192, 4096),
            ];
            DMG_MOD[consecutive]
        }
        _ => (1, 1),
    }
}

pub(crate) fn gem_item_type(item: &str) -> Option<PokemonType> {
    match item {
        "normalgem" => Some(PokemonType::Normal),
        "firegem" => Some(PokemonType::Fire),
        "watergem" => Some(PokemonType::Water),
        "electricgem" => Some(PokemonType::Electric),
        "grassgem" => Some(PokemonType::Grass),
        "icegem" => Some(PokemonType::Ice),
        "fightinggem" => Some(PokemonType::Fighting),
        "poisongem" => Some(PokemonType::Poison),
        "groundgem" => Some(PokemonType::Ground),
        "flyinggem" => Some(PokemonType::Flying),
        "psychicgem" => Some(PokemonType::Psychic),
        "buggem" => Some(PokemonType::Bug),
        "rockgem" => Some(PokemonType::Rock),
        "ghostgem" => Some(PokemonType::Ghost),
        "dragongem" => Some(PokemonType::Dragon),
        "darkgem" => Some(PokemonType::Dark),
        "steelgem" => Some(PokemonType::Steel),
        "fairygem" => Some(PokemonType::Fairy),
        _ => None,
    }
}

pub(crate) fn type_boosting_item_type(item: &str) -> Option<PokemonType> {
    match item {
        "silkscarf" => Some(PokemonType::Normal),
        "charcoal" | "flameplate" => Some(PokemonType::Fire),
        "mysticwater" | "splashplate" | "seaincense" | "waveincense" => Some(PokemonType::Water),
        "magnet" | "zapplate" => Some(PokemonType::Electric),
        "miracleseed" | "meadowplate" | "roseincense" => Some(PokemonType::Grass),
        "nevermeltice" | "icicleplate" => Some(PokemonType::Ice),
        "blackbelt" | "fistplate" => Some(PokemonType::Fighting),
        "poisonbarb" | "toxicplate" => Some(PokemonType::Poison),
        "softsand" | "earthplate" => Some(PokemonType::Ground),
        "sharpbeak" | "skyplate" => Some(PokemonType::Flying),
        "twistedspoon" | "mindplate" | "oddincense" => Some(PokemonType::Psychic),
        "silverpowder" | "insectplate" => Some(PokemonType::Bug),
        "hardstone" | "stoneplate" | "rockincense" => Some(PokemonType::Rock),
        "spelltag" | "spookyplate" => Some(PokemonType::Ghost),
        "dragonfang" | "dracoplate" => Some(PokemonType::Dragon),
        "blackglasses" | "dreadplate" => Some(PokemonType::Dark),
        "metalcoat" | "ironplate" => Some(PokemonType::Steel),
        "pixieplate" | "fairyfeather" => Some(PokemonType::Fairy),
        _ => None,
    }
}

pub(crate) fn move_hits_target_substitute(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_id: &Id,
    move_data: &crate::dex::moves::MoveData,
) -> bool {
    if source == target {
        return false;
    }
    let target_pkmn = battle.get_pokemon(target);
    if !target_pkmn.has_volatile(&ID_SUBSTITUTE) {
        return false;
    }
    if move_bypasses_target_substitute(battle, source, move_id, move_data) {
        return false;
    }
    true
}

pub(crate) fn move_bypasses_target_substitute(
    battle: &Battle,
    source: PokemonHandle,
    move_id: &Id,
    move_data: &crate::dex::moves::MoveData,
) -> bool {
    move_data.flags.bypasssub
        || move_data.flags.sound
        || matches!(move_id.as_str(), "perishsong" | "confideextra")
        || battle.get_pokemon(source).ability.as_str() == "infiltrator"
}

/// Whether the defender's resist berry triggers against this hit. A hit that
/// lands on a Substitute neither reduces damage nor consumes the berry.
pub(crate) fn resist_berry_triggered(
    battle: &Battle,
    handle: PokemonHandle,
    defender: &Pokemon,
    move_type: PokemonType,
    is_super_effective: bool,
    hit_goes_to_substitute: bool,
) -> bool {
    // Item-first check: this runs per damage roll; skip suppression/Unnerve
    // probes unless the defender actually holds a relevant berry.
    let item = defender.item.as_str();
    let berry_type = match item {
        "occaberry" => Some(PokemonType::Fire),
        "passhoberry" => Some(PokemonType::Water),
        "wacanberry" => Some(PokemonType::Electric),
        "rindoberry" => Some(PokemonType::Grass),
        "yacheberry" => Some(PokemonType::Ice),
        "chopleberry" => Some(PokemonType::Fighting),
        "kebiaberry" => Some(PokemonType::Poison),
        "shucaberry" => Some(PokemonType::Ground),
        "cobaberry" => Some(PokemonType::Flying),
        "payapaberry" => Some(PokemonType::Psychic),
        "tangaberry" => Some(PokemonType::Bug),
        "chartiberry" => Some(PokemonType::Rock),
        "kasibberry" => Some(PokemonType::Ghost),
        "habanberry" => Some(PokemonType::Dragon),
        "colburberry" => Some(PokemonType::Dark),
        "babiriberry" => Some(PokemonType::Steel),
        "roseliberry" => Some(PokemonType::Fairy),
        "chilanberry" => Some(PokemonType::Normal),
        _ => None,
    };
    let Some(t) = berry_type else {
        return false;
    };
    if t != move_type {
        return false;
    }
    // Chilan triggers on ANY Normal move, not just SE.
    if t != PokemonType::Normal && !is_super_effective {
        return false;
    }
    if hit_goes_to_substitute {
        return false;
    }
    if item_is_suppressed_now(battle, handle) {
        return false;
    }
    if opponent_has_unnerve(battle, handle.side) {
        return false;
    }
    true
}

pub(crate) fn resist_berry_damage_reduction_denominator(
    battle: &Battle,
    handle: PokemonHandle,
    defender: &Pokemon,
    move_type: PokemonType,
    is_super_effective: bool,
    hit_goes_to_substitute: bool,
) -> Option<u64> {
    if !resist_berry_triggered(
        battle,
        handle,
        defender,
        move_type,
        is_super_effective,
        hit_goes_to_substitute,
    ) {
        return None;
    }

    Some(if defender.ability.as_str() == "ripen" {
        4
    } else {
        2
    })
}

pub(crate) fn defender_item_damage_modifier(
    battle: &Battle,
    handle: PokemonHandle,
    defender: &Pokemon,
    move_type: PokemonType,
    is_super_effective: bool,
    hit_goes_to_substitute: bool,
) -> (u64, u64) {
    if let Some(denominator) = resist_berry_damage_reduction_denominator(
        battle,
        handle,
        defender,
        move_type,
        is_super_effective,
        hit_goes_to_substitute,
    ) {
        return (1, denominator);
    }
    (1, 1)
}

/// Returned as a (num, den) stat multiplier.
pub(crate) fn defender_item_def_stat_modifier(
    battle: &Battle,
    handle: PokemonHandle,
    defender: &Pokemon,
    defensive_stat: StatName,
) -> (u64, u64) {
    if item_is_suppressed_now(battle, handle) {
        return (1, 1);
    }
    let item = defender.item.as_str();
    let nfe = defender.species.nfe
        || !defender.species.evos.is_empty()
        // Species data may omit evo metadata; this narrow fallback prevents
        // Eviolite from applying to fully-evolved species like Gourgeist.
        || (item == "eviolite" && champions_eviolite_eligible(&defender.species.name));
    match (item, defensive_stat) {
        ("eviolite", StatName::Def | StatName::SpD) if nfe => (3, 2),
        ("assaultvest", StatName::SpD) => (3, 2),
        ("deepseascale", StatName::SpD) => {
            if defender.species.name.eq_ignore_ascii_case("Clamperl") {
                (2, 1)
            } else {
                (1, 1)
            }
        }
        ("metalpowder", StatName::Def) => {
            if defender.species.name.eq_ignore_ascii_case("Ditto") && !defender.transformed {
                (2, 1)
            } else {
                (1, 1)
            }
        }
        _ => (1, 1),
    }
}

fn champions_eviolite_eligible(species_name: &str) -> bool {
    matches!(species_name, "Floette" | "Patrat" | "Pikachu")
}

/// Rain/Sun damage multiplier for Water/Fire moves; other weathers boost
/// stats and residuals elsewhere.
pub(crate) fn weather_modifier(weather: Weather, move_type: PokemonType) -> (u64, u64) {
    match (weather, move_type) {
        (Weather::RainDance, PokemonType::Water)
        | (Weather::PrimordialSea, PokemonType::Water)
        | (Weather::SunnyDay, PokemonType::Fire)
        | (Weather::DesolateLand, PokemonType::Fire) => (3, 2),
        (Weather::RainDance, PokemonType::Fire) | (Weather::SunnyDay, PokemonType::Water) => (1, 2),
        _ => (1, 1),
    }
}
