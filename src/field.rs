use rustc_hash::FxHashMap;

use crate::effect::EffectState;
use crate::id::Id;
use crate::types::{Terrain, Weather};

#[derive(Clone, Debug)]
pub struct Field {
    pub weather: Weather,
    pub weather_state: EffectState,

    pub terrain: Terrain,
    pub terrain_state: EffectState,

    /// Trick Room, Magic Room, Wonder Room, etc.
    pub pseudo_weather: FxHashMap<Id, EffectState>,
}

impl Default for Field {
    fn default() -> Self {
        Field {
            weather: Weather::None,
            weather_state: EffectState::default(),
            terrain: Terrain::None,
            terrain_state: EffectState::default(),
            pseudo_weather: FxHashMap::default(),
        }
    }
}

impl Field {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns false (without re-announcing or resetting duration) if `weather` is already active.
    /// Callers must check the return value before updating duration.
    pub fn set_weather(&mut self, weather: Weather, source: Option<Id>) -> bool {
        if self.weather == weather && weather != Weather::None {
            return false;
        }
        self.weather = weather;
        self.weather_state = EffectState::new(Id::new(&format!("{:?}", weather)));
        if let Some(source) = source {
            self.weather_state.source_id = Some(source);
        }
        true
    }

    pub fn clear_weather(&mut self) {
        self.weather = Weather::None;
        self.weather_state = EffectState::default();
    }

    pub fn effective_weather(&self, suppressed: bool) -> Weather {
        if suppressed || self.weather == Weather::None {
            Weather::None
        } else {
            self.weather
        }
    }

    pub fn is_weather(&self, weather: Weather, suppressed: bool) -> bool {
        self.effective_weather(suppressed) == weather
    }

    /// Allows same-terrain refresh. Duration defaults to 5.
    pub fn set_terrain(
        &mut self,
        terrain: Terrain,
        source: Option<Id>,
        duration: Option<u32>,
    ) -> bool {
        self.terrain = terrain;
        self.terrain_state = EffectState::new(Id::new(&format!("{:?}", terrain)));
        self.terrain_state.duration = Some(duration.unwrap_or(5));
        if let Some(source) = source {
            self.terrain_state.source_id = Some(source);
        }
        true
    }

    pub fn clear_terrain(&mut self) {
        self.terrain = Terrain::None;
        self.terrain_state = EffectState::default();
    }

    /// Non-grounded pokemon don't benefit from terrain.
    pub fn effective_terrain(&self, grounded: bool) -> Terrain {
        if !grounded || self.terrain == Terrain::None {
            Terrain::None
        } else {
            self.terrain
        }
    }

    pub fn add_pseudo_weather(&mut self, id: Id, duration: Option<u32>) -> bool {
        if self.pseudo_weather.contains_key(&id) {
            return false;
        }
        let mut state = EffectState::new(id.clone());
        state.duration = duration;
        self.pseudo_weather.insert(id, state);
        true
    }

    pub fn remove_pseudo_weather(&mut self, id: &Id) -> bool {
        self.pseudo_weather.remove(id).is_some()
    }

    pub fn has_pseudo_weather(&self, id: &Id) -> bool {
        self.pseudo_weather.contains_key(id)
    }

    pub fn get_pseudo_weather(&self, id: &Id) -> Option<&EffectState> {
        self.pseudo_weather.get(id)
    }

    /// Decrements durations for weather, terrain, and pseudo-weather. Returns IDs that expired.
    pub fn tick_durations(&mut self) -> Vec<Id> {
        let mut expired = Vec::new();

        if let Some(ref mut dur) = self.weather_state.duration {
            *dur = dur.saturating_sub(1);
            if *dur == 0 {
                expired.push(self.weather_state.id.clone());
                self.clear_weather();
            }
        }

        if let Some(ref mut dur) = self.terrain_state.duration {
            *dur = dur.saturating_sub(1);
            if *dur == 0 {
                expired.push(self.terrain_state.id.clone());
                self.clear_terrain();
            }
        }

        let mut pw_expired = Vec::new();
        for (id, state) in &mut self.pseudo_weather {
            if let Some(ref mut dur) = state.duration {
                *dur = dur.saturating_sub(1);
                if *dur == 0 {
                    pw_expired.push(id.clone());
                }
            }
        }
        for id in &pw_expired {
            self.pseudo_weather.remove(id);
            expired.push(id.clone());
        }

        expired
    }
}
