use crate::battle_queue::BattleQueue;
use crate::dex::moves::ActiveMove;
use crate::dex::Dex;
use crate::engine::MechanicGates;
use crate::field::Field;
use crate::id::Id;
use crate::pokemon::{Pokemon, PokemonHandle};
use crate::pokemon_set::PokemonSet;
use crate::prng::{Prng, PrngSeed};
use crate::protocol::{BattleLog, BattleMessage};
use crate::side::Side;
use crate::types::{GameType, RequestState, SideId};

pub struct Battle {
    pub game_type: GameType,
    pub gen: u8,

    pub sides: Vec<Side>,
    pub field: Field,
    pub queue: BattleQueue,
    pub prng: Prng,
    pub turn: u32,
    pub started: bool,
    pub ended: bool,
    pub winner: Option<SideId>,
    pub request_state: RequestState,

    pub dex: Dex,
    pub log: BattleLog,

    pub force_random_chance: Option<bool>,
    pub force_max_damage: bool,
    pub force_random_zero: bool,
    pub use_vanilla_stats: bool,
    pub vanilla_level: u8,
    /// When true, randomized status durations (e.g. sleep) collapse to the minimum.
    pub mid_turn: bool,
    pub active_move: Option<ActiveMove>,
    pub moves_used_this_turn: Vec<Id>,

    /// Per-battle gates for once-per-battle format mechanics (Tera, Z-Move, Dynamax).
    /// Mega is gated only by holding the right Mega Stone, not by this struct.
    pub mechanic_gates: MechanicGates,
}

pub struct BattleOptions {
    pub game_type: GameType,
    pub gen: u8,
    pub seed: Option<PrngSeed>,
    pub force_random_chance: Option<bool>,
    pub dex: Dex,
}

pub fn create_champions_battle(game_type: GameType, seed: Option<PrngSeed>) -> Battle {
    Battle::new(BattleOptions {
        game_type,
        gen: 9,
        seed,
        force_random_chance: None,
        dex: Dex::new(9),
    })
}

impl Battle {
    pub fn new(options: BattleOptions) -> Self {
        let prng = match options.seed {
            Some(seed) => Prng::new(seed),
            None => Prng::new_random(),
        };

        Battle {
            game_type: options.game_type,
            gen: options.gen,
            sides: Vec::new(),
            field: Field::new(),
            queue: BattleQueue::new(),
            prng,
            turn: 0,
            started: false,
            ended: false,
            winner: None,
            request_state: RequestState::None,
            dex: options.dex,
            log: BattleLog::new(),
            force_random_chance: options.force_random_chance,
            force_max_damage: false,
            force_random_zero: false,
            use_vanilla_stats: false,
            vanilla_level: 50,
            mid_turn: false,
            active_move: None,
            moves_used_this_turn: Vec::new(),
            mechanic_gates: MechanicGates::default(),
        }
    }

    pub fn set_player(&mut self, side_id: SideId, name: String, team: Vec<PokemonSet>) {
        let active_slots = self.game_type.active_per_side();
        let pokemon: Vec<Pokemon> = team
            .into_iter()
            .enumerate()
            .map(|(i, set)| {
                let species_id = set.species_id();
                let species = self
                    .dex
                    .get_species(&species_id)
                    .cloned()
                    .unwrap_or_else(|| panic!("Unknown species: {}", species_id));
                Pokemon::new(set, species, i)
            })
            .collect();

        let side = Side::new(side_id, name, pokemon, active_slots);
        let idx = side_id.index();
        if idx >= self.sides.len() {
            self.sides.resize_with(idx + 1, || {
                Side::new(SideId::P1, String::new(), Vec::new(), 1)
            });
        }
        self.sides[idx] = side;
    }

    pub fn start(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        self.log.add(BattleMessage::Start);

        for side in &mut self.sides {
            for pokemon in &mut side.pokemon {
                pokemon.is_started = true;
            }
        }

        self.log.add(BattleMessage::TeamPreview);
        self.request_state = RequestState::TeamPreview;
    }

    pub fn win(&mut self, side: SideId) {
        if self.ended {
            return;
        }
        self.ended = true;
        self.winner = Some(side);
        let winner_name = self.sides[side.index()].name.clone();
        self.log.add(BattleMessage::Win(winner_name));
    }

    pub fn tie(&mut self) {
        if self.ended {
            return;
        }
        self.ended = true;
        self.log.add(BattleMessage::Tie);
    }

    pub fn active_foes(&self, handle: PokemonHandle) -> Vec<PokemonHandle> {
        let mut foes = Vec::new();
        for (side_idx, side) in self.sides.iter().enumerate() {
            if side_idx == handle.side {
                continue;
            }
            for slot in 0..side.active_slots {
                if let Some(pokemon_idx) = side.active[slot] {
                    if !side.pokemon[pokemon_idx].fainted {
                        foes.push(PokemonHandle::new(side_idx, pokemon_idx));
                    }
                }
            }
        }
        foes
    }

    pub fn active_allies(&self, handle: PokemonHandle) -> Vec<PokemonHandle> {
        let mut allies = Vec::new();
        let side = &self.sides[handle.side];
        for slot in 0..side.active_slots {
            if let Some(pokemon_idx) = side.active[slot] {
                if pokemon_idx != handle.index && !side.pokemon[pokemon_idx].fainted {
                    allies.push(PokemonHandle::new(handle.side, pokemon_idx));
                }
            }
        }
        allies
    }

    pub fn suppressing_weather(&self) -> bool {
        // Hardcoded list mirrors the ability data's `suppress_weather` flag,
        // avoiding a Dex lookup on the hot path.
        for side in &self.sides {
            for slot in 0..side.active_slots {
                if let Some(pi) = side.active[slot] {
                    let pokemon = &side.pokemon[pi];
                    if pokemon.fainted {
                        continue;
                    }
                    if matches!(pokemon.ability.as_str(), "airlock" | "cloudnine") {
                        return true;
                    }
                }
            }
        }
        false
    }

    pub fn effective_weather(&self) -> crate::types::Weather {
        if self.suppressing_weather() {
            crate::types::Weather::None
        } else {
            self.field.weather
        }
    }

    pub fn effective_weather_for(&self, pokemon: PokemonHandle) -> crate::types::Weather {
        let weather = self.effective_weather();
        let p = self.get_pokemon(pokemon);
        let adjusted = match weather {
            crate::types::Weather::SunnyDay
            | crate::types::Weather::RainDance
            | crate::types::Weather::DesolateLand
            | crate::types::Weather::PrimordialSea
                if p.item.as_str() == "utilityumbrella" =>
            {
                crate::types::Weather::None
            }
            _ => weather,
        };

        if p.has_ability(&Id::new("megasol"))
            && self.active_move.is_some()
            && !matches!(
                adjusted,
                crate::types::Weather::SunnyDay | crate::types::Weather::DesolateLand
            )
        {
            crate::types::Weather::SunnyDay
        } else {
            adjusted
        }
    }

    pub fn is_weather(&self, weather: crate::types::Weather) -> bool {
        self.effective_weather() == weather
    }

    pub fn effective_terrain(&self, target: Option<PokemonHandle>) -> crate::types::Terrain {
        let grounded =
            target.is_none_or(|handle| crate::battle_actions::is_grounded_public(self, handle));
        self.field.effective_terrain(grounded)
    }

    pub fn boost(
        &mut self,
        boosts: &crate::stats::BoostsTable,
        target: PokemonHandle,
        _source: Option<PokemonHandle>,
        _is_secondary: bool,
    ) -> bool {
        if self.get_pokemon(target).fainted || !self.get_pokemon(target).is_active {
            return false;
        }

        let mut modified = *boosts;
        match self.get_pokemon(target).ability.as_str() {
            "contrary" => {
                modified.atk = -modified.atk;
                modified.def = -modified.def;
                modified.spa = -modified.spa;
                modified.spd = -modified.spd;
                modified.spe = -modified.spe;
                modified.accuracy = -modified.accuracy;
                modified.evasion = -modified.evasion;
            }
            "simple" => {
                modified.atk *= 2;
                modified.def *= 2;
                modified.spa *= 2;
                modified.spd *= 2;
                modified.spe *= 2;
                modified.accuracy *= 2;
                modified.evasion *= 2;
            }
            _ => {}
        }

        let changed = self.get_pokemon_mut(target).boost_by(&modified);
        if changed {
            if [
                modified.atk,
                modified.def,
                modified.spa,
                modified.spd,
                modified.spe,
                modified.accuracy,
                modified.evasion,
            ]
            .iter()
            .any(|amount| *amount > 0)
            {
                self.get_pokemon_mut(target).stats_raised_this_turn = true;
            }
            if [
                modified.atk,
                modified.def,
                modified.spa,
                modified.spd,
                modified.spe,
                modified.accuracy,
                modified.evasion,
            ]
            .iter()
            .any(|amount| *amount < 0)
            {
                self.get_pokemon_mut(target).stats_lowered_this_turn = true;
            }
        }
        changed
    }

    pub fn random(&mut self, max: u32) -> u32 {
        if self.force_random_zero {
            return 0;
        }
        self.prng.random(max)
    }

    pub fn random_range(&mut self, min: u32, max: u32) -> u32 {
        self.prng.random_range(min, max)
    }

    pub fn random_chance(&mut self, numerator: u32, denominator: u32) -> bool {
        if let Some(forced) = self.force_random_chance {
            return forced;
        }
        self.prng.random_chance(numerator, denominator)
    }

    pub fn sample<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        if self.force_random_zero {
            return &items[0];
        }
        self.prng.sample(items)
    }

    pub fn modify(&self, value: u32, modifier: f64) -> u32 {
        let modifier_4096 = self.trunc((modifier * 4096.0) as i64, None) as u32;
        self.trunc(
            (self.trunc(value as i64 * modifier_4096 as i64, None) + 2048 - 1) / 4096,
            None,
        ) as u32
    }

    pub fn modify_rational(&self, value: u32, numerator: u32, denominator: u32) -> u32 {
        let modifier_4096 = self.trunc(numerator as i64 * 4096 / denominator as i64, None) as u32;
        self.trunc(
            (self.trunc(value as i64 * modifier_4096 as i64, None) + 2048 - 1) / 4096,
            None,
        ) as u32
    }

    pub fn trunc(&self, value: i64, bits: Option<u32>) -> i64 {
        crate::stats::trunc(value, bits)
    }

    pub fn randomizer(&mut self, damage: u32) -> u32 {
        if self.force_max_damage {
            return damage;
        }
        let roll = self.random(16);
        let factor = 100 - roll;
        self.trunc(self.trunc(damage as i64 * factor as i64, None) / 100, None) as u32
    }

    pub fn clamp_int_range(&self, value: i8, min: i8, max: i8) -> i8 {
        value.clamp(min, max)
    }

    pub fn debug(&mut self, message: &str) {
        self.log.add(BattleMessage::Debug(message.to_string()));
    }

    pub fn add(&mut self, message: BattleMessage) {
        self.log.add(message);
    }

    pub fn get_pokemon(&self, handle: PokemonHandle) -> &Pokemon {
        &self.sides[handle.side].pokemon[handle.index]
    }

    pub fn get_pokemon_mut(&mut self, handle: PokemonHandle) -> &mut Pokemon {
        &mut self.sides[handle.side].pokemon[handle.index]
    }

    pub fn get_debug_log(&self) -> String {
        self.log.to_protocol()
    }
}
