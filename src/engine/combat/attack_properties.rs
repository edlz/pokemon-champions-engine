use super::*;

pub(crate) fn terrain_base_power_modifier(
    battle: &Battle,
    attacker: &Pokemon,
    defender: &Pokemon,
    move_type: PokemonType,
    move_id: &str,
) -> (u64, u64) {
    match battle.field.terrain {
        Terrain::ElectricTerrain => {
            if move_type == PokemonType::Electric && is_grounded(attacker) {
                (5325, 4096)
            } else {
                (1, 1)
            }
        }
        Terrain::GrassyTerrain => {
            if move_type == PokemonType::Grass && is_grounded(attacker) {
                (5325, 4096)
            } else if matches!(move_id, "earthquake" | "magnitude" | "bulldoze")
                && is_grounded(defender)
            {
                (2048, 4096)
            } else {
                (1, 1)
            }
        }
        Terrain::MistyTerrain => {
            if move_id == "mistyexplosion" && is_grounded(attacker) {
                (3, 2)
            } else if move_type == PokemonType::Dragon && is_grounded(defender) {
                (2048, 4096)
            } else {
                (1, 1)
            }
        }
        Terrain::PsychicTerrain => {
            if move_type == PokemonType::Psychic && is_grounded(attacker) {
                (5325, 4096)
            } else {
                (1, 1)
            }
        }
        Terrain::None => (1, 1),
    }
}

pub(crate) fn apply_stat_stage(raw: u32, stage: i8) -> u32 {
    let stage = stage.clamp(-6, 6);
    let (num, den): (u32, u32) = if stage >= 0 {
        ((2 + stage as u32), 2)
    } else {
        (2, (2 + (-stage) as u32))
    };
    raw * num / den
}

pub(crate) fn beat_up_ally_slots(battle: &Battle, source: PokemonHandle) -> Vec<usize> {
    let mut allies = Vec::new();
    for (idx, pokemon) in battle.sides[source.side].pokemon.iter().enumerate() {
        if idx == source.index {
            allies.push(idx);
        } else if !pokemon.fainted && pokemon.status == crate::types::StatusCondition::None {
            allies.push(idx);
        }
    }
    allies
}

pub(crate) fn beat_up_base_power_for_ally(ally: &Pokemon) -> u32 {
    5 + (ally.base_species.base_stats.atk as u32 / 10)
}

pub(crate) fn apply_move_specific_bp(
    move_id: &str,
    static_bp: u32,
    attacker: &Pokemon,
    defender: &Pokemon,
    battle: &Battle,
    attacker_handle: PokemonHandle,
    defender_handle: PokemonHandle,
) -> u32 {
    match move_id {
        "beatup" => beat_up_ally_slots(battle, attacker_handle)
            .first()
            .and_then(|ally_idx| battle.sides[attacker_handle.side].pokemon.get(*ally_idx))
            .map(beat_up_base_power_for_ally)
            .unwrap_or(static_bp),
        // Facade: not boosted while the user is asleep (sleep wakes pre-damage).
        "facade" => {
            if attacker.status != crate::types::StatusCondition::None
                && attacker.status != crate::types::StatusCondition::Slp
            {
                static_bp * 2
            } else {
                static_bp
            }
        }
        "round" => {
            if attacker.has_volatile(&ID_ROUND) {
                static_bp * 2
            } else {
                static_bp
            }
        }
        "knockoff" => {
            if item_can_be_taken_flat(battle, defender_handle) {
                (static_bp * 3 / 2).max(1)
            } else {
                static_bp
            }
        }
        "acrobatics" => {
            if attacker.item.as_str().is_empty() {
                static_bp * 2
            } else {
                static_bp
            }
        }
        "hex" => {
            if defender.status != crate::types::StatusCondition::None {
                static_bp * 2
            } else {
                static_bp
            }
        }
        // The Electric Terrain Electric-type boost is chained separately as a
        // terrain BasePower modifier; this is the on-top doubling vs grounded.
        "risingvoltage" => {
            if battle.field.terrain == Terrain::ElectricTerrain && is_grounded(defender) {
                static_bp * 2
            } else {
                static_bp
            }
        }
        "stompingtantrum" | "temperflare" => {
            if attacker.move_last_turn_result == Some(false) {
                static_bp * 2
            } else {
                static_bp
            }
        }
        "gravapple" => {
            if battle
                .field
                .has_pseudo_weather(&crate::engine::core::ids::ID_GRAVITY)
            {
                ((static_bp as u64 * 3 / 2) as u32).max(1)
            } else {
                static_bp
            }
        }
        "venoshock" => {
            if matches!(
                defender.status,
                crate::types::StatusCondition::Psn | crate::types::StatusCondition::Tox
            ) {
                static_bp * 2
            } else {
                static_bp
            }
        }
        "brine" => {
            if defender.hp * 2 <= defender.maxhp {
                static_bp * 2
            } else {
                static_bp
            }
        }
        "assurance" => {
            if defender.hurt_this_turn > 0 {
                static_bp * 2
            } else {
                static_bp
            }
        }
        "lashout" => {
            if attacker.stats_lowered_this_turn {
                static_bp * 2
            } else {
                static_bp
            }
        }
        "avalanche" | "revenge" => {
            if attacker.hurt_by_this_turn.contains(&defender_handle) {
                static_bp * 2
            } else {
                static_bp
            }
        }
        // Payback doubles only if the target has already moved this turn;
        // `move_this_turn_result.is_some()` is the post-move marker.
        "payback" => {
            if !defender.newly_switched && defender.move_this_turn_result.is_some() {
                static_bp * 2
            } else {
                static_bp
            }
        }
        "fishiousrend" | "boltbeak" => {
            let atk_spe = effective_speed(attacker);
            let def_spe = effective_speed(defender);
            if atk_spe >= def_spe {
                static_bp * 2
            } else {
                static_bp
            }
        }
        "wakeupslap" => {
            if defender.status == crate::types::StatusCondition::Slp {
                static_bp * 2
            } else {
                static_bp
            }
        }
        "smellingsalts" => {
            if defender.status == crate::types::StatusCondition::Par {
                static_bp * 2
            } else {
                static_bp
            }
        }
        // Weight thresholds in hectograms (1 kg = 10 hg).
        "lowkick" | "grassknot" => {
            let w = modified_weight_hg(battle, defender_handle, defender);
            if w >= 2000 {
                120
            } else if w >= 1000 {
                100
            } else if w >= 500 {
                80
            } else if w >= 250 {
                60
            } else if w >= 100 {
                40
            } else {
                20
            }
        }
        "heavyslam" | "heatcrash" => {
            let aw = modified_weight_hg(battle, attacker_handle, attacker);
            let dw = modified_weight_hg(battle, defender_handle, defender);
            let ratio = aw / dw;
            if ratio >= 5 {
                120
            } else if ratio >= 4 {
                100
            } else if ratio >= 3 {
                80
            } else if ratio >= 2 {
                60
            } else {
                40
            }
        }
        // Use live field-speed (Tailwind/weather abilities) for BP.
        "gyroball" => {
            let atk_spe = effective_speed_with_field(battle, attacker, attacker_handle.side).max(1);
            let def_spe = effective_speed_with_field(battle, defender, defender_handle.side).max(1);
            ((25 * def_spe / atk_spe) + 1).min(150)
        }
        "electroball" => {
            let atk_spe = effective_speed_with_field(battle, attacker, attacker_handle.side).max(1);
            let def_spe = effective_speed_with_field(battle, defender, defender_handle.side).max(1);
            let ratio = atk_spe / def_spe;
            if ratio >= 4 {
                150
            } else if ratio >= 3 {
                120
            } else if ratio >= 2 {
                80
            } else if ratio >= 1 {
                60
            } else {
                40
            }
        }
        "storedpower" | "powertrip" => {
            let b = &attacker.boosts;
            let positive: i32 = [b.atk, b.def, b.spa, b.spd, b.spe, b.accuracy, b.evasion]
                .iter()
                .map(|&v| (v as i32).max(0))
                .sum();
            (20 + 20 * positive as u32).min(860)
        }
        "spitup" => attacker
            .volatiles
            .get(&*ID_STOCKPILE)
            .and_then(|state| state.get_int("layers"))
            .map(|layers| layers.clamp(1, 3) as u32 * 100)
            .unwrap_or(0),
        "punishment" => {
            let b = &defender.boosts;
            let positive: i32 = [b.atk, b.def, b.spa, b.spd, b.spe, b.accuracy, b.evasion]
                .iter()
                .map(|&v| (v as i32).max(0))
                .sum();
            (60 + 20 * positive as u32).min(200)
        }
        // 48-step HP bucket per cartridge.
        "flail" | "reversal" => {
            let ratio = attacker.hp * 48 / attacker.maxhp.max(1);
            if ratio < 2 {
                200
            } else if ratio < 5 {
                150
            } else if ratio < 10 {
                100
            } else if ratio < 17 {
                80
            } else if ratio < 33 {
                40
            } else {
                20
            }
        }
        "eruption" | "waterspout" | "dragonenergy" => {
            ((150 * attacker.hp) / attacker.maxhp.max(1)).max(1)
        }
        "wringout" | "crushgrip" => ((120 * defender.hp) / defender.maxhp.max(1)).max(1),
        "hardpress" => ((100 * defender.hp) / defender.maxhp.max(1)).max(1),
        "lastrespects" => {
            let attacker_fainted = battle.sides[attacker_handle.side]
                .pokemon
                .iter()
                .filter(|pokemon| pokemon.fainted)
                .count() as u32;
            50 + 50 * attacker_fainted
        }
        "ragefist" => (50 + 50 * attacker.times_attacked).min(350),
        "weatherball" => {
            if effective_weather_for_pokemon(battle, attacker) == Weather::None {
                50
            } else {
                100
            }
        }
        "solarbeam" | "solarblade" => match effective_weather_for_pokemon(battle, attacker) {
            Weather::RainDance
            | Weather::PrimordialSea
            | Weather::Sandstorm
            | Weather::Hail
            | Weather::Snow => static_bp / 2,
            _ => static_bp,
        },
        // Grounded check is intentionally skipped here: even an ungrounded
        // user gets the BP bump while terrain is active.
        "terrainpulse" => {
            if battle.field.terrain == Terrain::None {
                50
            } else {
                100
            }
        }
        // 0 BP -> the caller treats the move as failing.
        "fling" => {
            if !fling_item_is_usable(battle, attacker_handle) {
                return 0;
            }
            let from_data = battle
                .dex
                .get_item(&attacker.item)
                .and_then(|i| i.fling.as_ref())
                .map(|f| f.base_power)
                .unwrap_or(0);
            if from_data > 0 {
                from_data
            } else if attacker.item.as_str().ends_with("plate") {
                90
            } else {
                0
            }
        }
        _ => static_bp,
    }
}

pub(crate) fn modified_weight_hg(battle: &Battle, handle: PokemonHandle, pokemon: &Pokemon) -> u32 {
    let mut weight = pokemon.weighthg.max(1);
    if pokemon_has_effective_ability(battle, handle, "heavymetal") {
        weight = weight.saturating_mul(2);
    }
    if pokemon_has_effective_ability(battle, handle, "lightmetal") {
        weight = (weight / 2).max(1);
    }
    if pokemon.item.as_str() == "floatstone" && !item_is_suppressed_now(battle, handle) {
        weight = (weight / 2).max(1);
    }
    weight
}

pub(crate) fn item_can_be_taken_flat(battle: &Battle, holder: PokemonHandle) -> bool {
    let holder_pkmn = battle.get_pokemon(holder);
    let item_id = holder_pkmn.item.clone();
    if item_id.is_empty() {
        return false;
    }
    let item = match battle.dex.get_item(&item_id) {
        Some(item) => item,
        None => return true,
    };
    let species_candidates = [
        holder_pkmn.species.name.as_str(),
        holder_pkmn.species.base_species_name(),
        holder_pkmn.base_species.name.as_str(),
    ];
    if let Some(ref mega_map) = item.mega_stone {
        if mega_map
            .keys()
            .any(|key| species_candidates.contains(&key.as_str()))
        {
            return false;
        }
        if mega_map
            .values()
            .any(|value| species_candidates.contains(&value.as_str()))
        {
            return false;
        }
    }
    if item.z_move.is_some() {
        return false;
    }
    true
}

pub(crate) fn item_can_be_taken_from_target_flat(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
) -> bool {
    item_can_be_taken_from_target_after(battle, None, source, target)
}

pub(crate) fn item_can_be_taken_from_target_after(
    battle: &Battle,
    si: Option<&StateInstructions>,
    source: PokemonHandle,
    target: PokemonHandle,
) -> bool {
    if !item_can_be_taken_flat(battle, target) {
        return false;
    }
    if source.side != target.side && pokemon_has_effective_ability(battle, target, "stickyhold") {
        // Sticky Hold does not block item removal when the holder is KO'd by
        // the same hit, so honour pending KO instructions in `si`.
        let target_kod_by_si = si
            .map(|s| {
                let (hp, _, fainted) =
                    crate::engine::state::state_after::simulate_hp_after(battle, s, target);
                fainted || hp == 0
            })
            .unwrap_or(false);
        if !target_kod_by_si {
            return false;
        }
    }
    true
}

pub(crate) fn fling_item_is_usable(battle: &Battle, source: PokemonHandle) -> bool {
    let src = battle.get_pokemon(source);
    if src.item.is_empty() || item_is_suppressed_now(battle, source) {
        return false;
    }
    if !item_can_be_taken_flat(battle, source) {
        return false;
    }
    battle
        .dex
        .get_item(&src.item)
        .is_some_and(|item| item.fling.is_some() || src.item.as_str().ends_with("plate"))
}

pub(crate) fn append_fling_item_consumption(
    battle: &Battle,
    source: PokemonHandle,
    move_id: &Id,
    si: &mut StateInstructions,
) {
    if move_id.as_str() != "fling" {
        return;
    }
    if !fling_item_is_usable(battle, source) {
        return;
    }
    let src = battle.get_pokemon(source);
    si.push(Instruction::consume_item(
        source,
        src.item.clone(),
        src.last_item.clone(),
    ));
}

fn item_is_forme_locked_for_pokemon(item: &crate::dex::items::ItemData, pokemon: &Pokemon) -> bool {
    let species_candidates = [
        pokemon.species.name.as_str(),
        pokemon.species.base_species_name(),
        pokemon.base_species.name.as_str(),
    ];
    let matches_species = |name: &str| {
        species_candidates
            .iter()
            .any(|candidate| candidate.eq_ignore_ascii_case(name))
    };
    if let Some(ref mega_map) = item.mega_stone {
        if mega_map.keys().any(|key| matches_species(key.as_str()))
            || mega_map
                .values()
                .any(|value| matches_species(value.as_str()))
        {
            return true;
        }
    }
    if item.z_move.is_some() {
        return true;
    }
    let looks_like_mega_stone = item.mega_stone.is_some();
    if looks_like_mega_stone
        && item
            .item_user
            .iter()
            .any(|user| matches_species(user.as_str()))
    {
        return true;
    }
    if item.on_plate.is_some() && matches_species("Arceus") {
        return true;
    }
    if item.on_memory.is_some() && matches_species("Silvally") {
        return true;
    }
    if item.on_drive.is_some() && matches_species("Genesect") {
        return true;
    }
    if item.is_primal_orb {
        if item.id.as_str() == "blueorb" && matches_species("Kyogre") {
            return true;
        }
        if item.id.as_str() == "redorb" && matches_species("Groudon") {
            return true;
        }
    }
    false
}

pub(crate) fn symbiosis_item_transfer_allowed(
    battle: &Battle,
    item_id: &Id,
    donor: PokemonHandle,
    recipient: PokemonHandle,
) -> bool {
    if item_id.is_empty() {
        return false;
    }
    let donor_pkmn = battle.get_pokemon(donor);
    let recipient_pkmn = battle.get_pokemon(recipient);
    let recipient_native_mega_fallback = item_id.as_str().ends_with("ite") && {
        let item_name = item_id.as_str();
        [
            recipient_pkmn.species.name.as_str(),
            recipient_pkmn.species.base_species_name(),
            recipient_pkmn.base_species.name.as_str(),
        ]
        .iter()
        .map(|species| Id::new(species))
        .any(|species_id| !species_id.is_empty() && item_name.starts_with(species_id.as_str()))
    };
    if recipient_native_mega_fallback {
        return false;
    }
    let Some(item) = battle.dex.get_item(item_id) else {
        return true;
    };
    !item_is_forme_locked_for_pokemon(item, donor_pkmn)
        && !item_is_forme_locked_for_pokemon(item, recipient_pkmn)
}

pub(crate) fn move_specific_type_override(
    move_id: &str,
    default_type: PokemonType,
    battle: &Battle,
    attacker: &Pokemon,
) -> PokemonType {
    if attacker.has_volatile(&ID_ELECTRIFY) && move_id != "struggle" {
        return PokemonType::Electric;
    }

    match move_id {
        // Struggle is typeless: ignores immunities and does not get
        // Normal-typed resistances.
        "struggle" => PokemonType::Unknown,
        "weatherball" => match effective_weather_for_pokemon(battle, attacker) {
            Weather::RainDance | Weather::PrimordialSea => PokemonType::Water,
            Weather::SunnyDay | Weather::DesolateLand => PokemonType::Fire,
            Weather::Sandstorm => PokemonType::Rock,
            Weather::Hail | Weather::Snow => PokemonType::Ice,
            _ => PokemonType::Normal,
        },
        // Type changes even for an ungrounded user; grounded check stays
        // in the BP branch.
        "terrainpulse" => match battle.field.terrain {
            Terrain::ElectricTerrain => PokemonType::Electric,
            Terrain::GrassyTerrain => PokemonType::Grass,
            Terrain::MistyTerrain => PokemonType::Fairy,
            Terrain::PsychicTerrain => PokemonType::Psychic,
            _ => PokemonType::Normal,
        },
        "ragingbull" => match attacker.species.name.as_str() {
            "Tauros-Paldea-Combat" => PokemonType::Fighting,
            "Tauros-Paldea-Blaze" => PokemonType::Fire,
            "Tauros-Paldea-Aqua" => PokemonType::Water,
            _ => default_type,
        },
        "ivycudgel" => match attacker.species.name.as_str() {
            "Ogerpon-Wellspring" | "Ogerpon-Wellspring-Tera" => PokemonType::Water,
            "Ogerpon-Hearthflame" | "Ogerpon-Hearthflame-Tera" => PokemonType::Fire,
            "Ogerpon-Cornerstone" | "Ogerpon-Cornerstone-Tera" => PokemonType::Rock,
            _ => default_type,
        },
        "aurawheel" => match attacker.species.id.as_str() {
            "morpekohangry" => PokemonType::Dark,
            _ => default_type,
        },
        "terablast" => attacker.terastallized.unwrap_or(default_type),
        _ => default_type,
    }
}

/// Returns (resolved_type, ate_bonus_applies). The boolean signals the
/// ×4915/4096 BP bump from -ate abilities.
pub(crate) fn override_move_type(
    attacker: &Pokemon,
    move_data: &crate::dex::moves::MoveData,
) -> (PokemonType, bool) {
    let ability = attacker.ability.as_str();
    let base_type = move_data.move_type;

    // Fast path for the dominant non-overriding-ability case.
    if !matches!(
        ability,
        "normalize"
            | "pixilate"
            | "refrigerate"
            | "aerilate"
            | "galvanize"
            | "dragonize"
            | "liquidvoice"
    ) {
        return (base_type, false);
    }

    let move_id = move_data.id.as_str();
    let no_ate_type_change = matches!(
        move_id,
        "judgment"
            | "multiattack"
            | "naturalgift"
            | "revelationdance"
            | "struggle"
            | "technoblast"
            | "terrainpulse"
            | "weatherball"
    );
    let no_normalize_type_change =
        no_ate_type_change || matches!(move_id, "hiddenpower" | "struggle");

    if ability == "normalize" {
        if !no_normalize_type_change {
            return (PokemonType::Normal, true);
        }
        return (base_type, false);
    }

    if base_type == PokemonType::Normal && !no_ate_type_change {
        match ability {
            "pixilate" => return (PokemonType::Fairy, true),
            "refrigerate" => return (PokemonType::Ice, true),
            "aerilate" => return (PokemonType::Flying, true),
            "galvanize" => return (PokemonType::Electric, true),
            "dragonize" => return (PokemonType::Dragon, true),
            _ => {}
        }
    }
    if ability == "liquidvoice" && move_data.flags.sound {
        return (PokemonType::Water, false);
    }

    (base_type, false)
}
