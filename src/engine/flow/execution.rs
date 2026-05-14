use super::*;

pub(crate) fn weather_recovery_heal_amount(
    battle: &Battle,
    source: PokemonHandle,
    move_id: &str,
) -> Option<u32> {
    let pkmn = battle.get_pokemon(source);
    match move_id {
        "morningsun" | "moonlight" | "synthesis" => {
            let weather = battle.effective_weather_for(source);
            Some(match weather {
                Weather::SunnyDay | Weather::DesolateLand => battle.modify(pkmn.maxhp, 0.667),
                Weather::RainDance
                | Weather::PrimordialSea
                | Weather::Sandstorm
                | Weather::Hail
                | Weather::Snow => battle.modify(pkmn.maxhp, 0.25),
                _ => battle.modify(pkmn.maxhp, 0.5),
            })
        }
        "shoreup" => {
            if battle.is_weather(Weather::Sandstorm) {
                Some(battle.modify(pkmn.maxhp, 0.667))
            } else {
                Some(battle.modify(pkmn.maxhp, 0.5))
            }
        }
        _ => None,
    }
}

pub(crate) fn status_move_targets_individual_pokemon(target: crate::types::MoveTarget) -> bool {
    !matches!(
        target,
        crate::types::MoveTarget::Self_
            | crate::types::MoveTarget::Allies
            | crate::types::MoveTarget::AllyTeam
            | crate::types::MoveTarget::AllySide
            | crate::types::MoveTarget::FoeSide
            | crate::types::MoveTarget::All
            | crate::types::MoveTarget::AllAdjacent
            | crate::types::MoveTarget::AllAdjacentFoes
    )
}

/// Deterministic multi-hit count. Range moves use the distribution mode
/// (3 for 2-5) by default, or the min when `force_min_multihit=true`.
/// Skill Link forces max; Loaded Dice gives 4-5 (clamped).
pub(crate) fn determine_hit_count(
    move_data: &crate::dex::moves::MoveData,
    battle: &Battle,
    source: PokemonHandle,
    force_min_multihit: bool,
) -> u32 {
    if move_data.id.as_str() == "beatup" {
        return beat_up_ally_slots(battle, source).len() as u32;
    }

    let Some(mh) = &move_data.multihit else {
        return 1;
    };

    let attacker = battle.get_pokemon(source);
    let skill_link = attacker.ability.as_str() == "skilllink";
    let loaded_dice = attacker.item.as_str() == "loadeddice";

    match mh {
        crate::dex::moves::MultiHit::Fixed(n) => *n as u32,
        crate::dex::moves::MultiHit::Range([min, max]) => {
            if skill_link {
                *max as u32
            } else if loaded_dice && *max >= 4 {
                (*max as u32).min(5).max(*min as u32)
            } else {
                match move_data.id.as_str() {
                    "populationbomb" => 10,
                    _ => {
                        if force_min_multihit {
                            *min as u32
                        } else if *min == 2 && *max == 5 {
                            3
                        } else {
                            *min as u32
                        }
                    }
                }
            }
        }
    }
}

fn effective_multiaccuracy(
    move_data: &crate::dex::moves::MoveData,
    battle: &Battle,
    source: PokemonHandle,
) -> bool {
    let has_multiaccuracy = move_data.multiaccuracy
        || matches!(
            move_data.id.as_str(),
            "populationbomb" | "tripleaxel" | "triplekick"
        );
    if !has_multiaccuracy {
        return false;
    }
    let attacker = battle.get_pokemon(source);
    attacker.ability.as_str() != "skilllink" && attacker.item.as_str() != "loadeddice"
}

pub(crate) fn multiaccuracy_hit_count_variants(
    battle: &Battle,
    source: PokemonHandle,
    target: PokemonHandle,
    move_data: &crate::dex::moves::MoveData,
    hit_count: u32,
    force_max: bool,
) -> Vec<(u32, f32)> {
    if force_max || hit_count <= 1 || !effective_multiaccuracy(move_data, battle, source) {
        return vec![(hit_count, 1.0)];
    }

    let accuracy = modified_accuracy_percent(battle, source, target, move_data)
        .unwrap_or(100)
        .min(100) as f32
        / 100.0;
    if accuracy >= 1.0 {
        return vec![(hit_count, 1.0)];
    }

    let miss = 1.0 - accuracy;
    let mut variants = Vec::with_capacity(hit_count as usize);
    let mut prior_extra_hits_landed = 1.0;
    for successful_hits in 1..hit_count {
        variants.push((successful_hits, prior_extra_hits_landed * miss));
        prior_extra_hits_landed *= accuracy;
    }
    variants.push((hit_count, prior_extra_hits_landed));
    variants
}
