use super::*;

pub(crate) fn set_weather_on_switch_in(
    battle: &Battle,
    source: PokemonHandle,
    new_weather: Weather,
    weather_id: &str,
    holder_item: &str,
    si: &mut StateInstructions,
) {
    let (current_weather, current_state) = simulate_weather_after(battle, si);
    if current_weather == new_weather {
        return;
    }
    if weather_change_blocked_by_strong_weather(current_weather, new_weather) {
        return;
    }
    let state = weather_state_for(new_weather, weather_id, holder_item, Some(source));
    si.push(Instruction::SetWeather {
        old_weather: current_weather,
        new_weather,
        old_state: current_state,
        new_state: state,
    });
    apply_forecast_for_weather_change(battle, new_weather, si);
}

pub(crate) fn weather_source_position(handle: PokemonHandle) -> usize {
    handle.side * 1000 + handle.index
}

pub(crate) fn weather_state_source_matches(
    state: &crate::effect::EffectState,
    handle: PokemonHandle,
) -> bool {
    state.source_position == Some(weather_source_position(handle))
}

pub(crate) fn is_strong_weather(weather: Weather) -> bool {
    matches!(
        weather,
        Weather::PrimordialSea | Weather::DesolateLand | Weather::DeltaStream
    )
}

pub(crate) fn weather_change_blocked_by_strong_weather(
    current_weather: Weather,
    new_weather: Weather,
) -> bool {
    is_strong_weather(current_weather) && !is_strong_weather(new_weather)
}

pub(crate) fn weather_state_for(
    weather: Weather,
    weather_id: &str,
    holder_item: &str,
    source: Option<PokemonHandle>,
) -> crate::effect::EffectState {
    let mut state = crate::effect::EffectState::new(Id::new(weather_id));
    if let Some(source) = source {
        state.source_position = Some(weather_source_position(source));
    }
    // Primal/Delta Stream weather is permanent (cleared by the ability's onEnd).
    // Other weather lasts 5 turns, or 8 with the matching weather rock.
    state.duration = if is_strong_weather(weather) {
        None
    } else {
        let extended = weather_rock_extends(weather, holder_item);
        Some(if extended { 8 } else { 5 })
    };
    state
}

pub(crate) fn forecast_form_for_weather(weather: Weather) -> (&'static str, PokemonTypes) {
    use smallvec::smallvec;
    match weather {
        Weather::RainDance | Weather::PrimordialSea => {
            ("castformrainy", smallvec![PokemonType::Water])
        }
        Weather::SunnyDay | Weather::DesolateLand => {
            ("castformsunny", smallvec![PokemonType::Fire])
        }
        Weather::Hail | Weather::Snow => ("castformsnowy", smallvec![PokemonType::Ice]),
        _ => ("castform", smallvec![PokemonType::Normal]),
    }
}

pub(crate) fn apply_forecast_for_weather_change(
    battle: &Battle,
    _new_weather: Weather,
    si: &mut StateInstructions,
) {
    let new_weather = effective_weather_after(battle, si);
    let (new_species, new_types) = forecast_form_for_weather(new_weather);
    // Stack-collect handles so the body can hold &mut si during si.push().
    let mut handles: [Option<PokemonHandle>; 4] = [None; 4];
    let mut count = 0;
    for_each_active_after(battle, si, |handle| {
        if count < handles.len() {
            handles[count] = Some(handle);
            count += 1;
        }
    });
    for handle in handles.iter().take(count).filter_map(|h| *h) {
        let (hp, _, fainted) = simulate_hp_after(battle, si, handle);
        if hp == 0 || fainted {
            continue;
        }

        let pkmn = battle.get_pokemon(handle);
        let current_species = simulate_species_after(battle, si, handle);
        if pkmn.base_species.id.as_str() != "castform"
            && !current_species.as_str().starts_with("castform")
        {
            continue;
        }
        if simulate_ability_after(battle, si, handle).as_str() != "forecast" {
            continue;
        }

        if current_species.as_str() != new_species {
            si.push(Instruction::SetSpecies {
                pokemon: handle,
                old_species: current_species.clone(),
                new_species: Id::new(new_species),
            });
        }

        let old_types = simulate_types_after(battle, si, handle);
        if old_types != new_types {
            si.push(Instruction::SetTypes {
                pokemon: handle,
                old: old_types,
                new: new_types.clone(),
            });
        }
    }
}

pub(crate) fn set_terrain_on_switch_in(
    battle: &Battle,
    new_terrain: Terrain,
    terrain_id: &str,
    holder_item: &str,
    si: &mut StateInstructions,
) {
    if battle.field.terrain == new_terrain {
        return;
    }
    let mut state = crate::effect::EffectState::new(Id::new(terrain_id));
    state.duration = Some(if holder_item == "terrainextender" {
        8
    } else {
        5
    });
    si.push(Instruction::SetTerrain {
        old_terrain: battle.field.terrain,
        new_terrain,
        old_state: battle.field.terrain_state.clone(),
        new_state: state,
    });
}

pub(crate) fn weather_rock_extends(weather: Weather, item: &str) -> bool {
    matches!(
        (weather, item),
        (Weather::SunnyDay, "heatrock")
            | (Weather::RainDance, "damprock")
            | (Weather::Sandstorm, "smoothrock")
            | (Weather::Hail, "icyrock")
            | (Weather::Snow, "icyrock")
    )
}
