//! JSON snapshot/restore for `Battle`. Each runtime struct has a parallel `*State`
//! serializable mirror; conversion is via `From`/`to_state`/`to_battle` helpers.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::battle::Battle;
use crate::battle_queue::{
    Action, FieldAction, FieldActionType, MegaState, MoveAction, PokemonAction, PokemonActionType,
    SwitchAction, TeamAction,
};
use crate::effect::{EffectState, EffectValue};
use crate::field::Field;
use crate::id::Id;
use crate::pokemon::{MoveSlot, Pokemon, PokemonHandle};
use crate::pokemon_set::PokemonSet;
use crate::prng::PrngSeed;
use crate::side::{Choice, ChoiceAction, Side};
use crate::stats::{BoostsTable, StatsTable};
use crate::types::{
    GameType, Gender, PokemonType, RequestState, SideId, StatusCondition, Terrain, Weather,
};

/// Serializable snapshot of a `Battle`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BattleState {
    pub game_type: GameType,
    pub gen: u8,
    pub turn: u32,
    pub started: bool,
    pub ended: bool,
    pub winner: Option<SideId>,
    pub request_state: RequestState,
    pub mid_turn: bool,

    pub field: FieldState,
    pub sides: Vec<SideState>,
    pub prng: PrngSeedState,
    pub log: Vec<String>,
    pub queue: Vec<ActionState>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub force_random_chance: Option<bool>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub force_max_damage: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub force_random_zero: bool,
}

fn is_false(v: &bool) -> bool {
    !v
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum PrngSeedState {
    Sodium { hex: String },
    Gen5 { seed: [u16; 4] },
    U64 { seed: u64 },
}

impl From<&PrngSeed> for PrngSeedState {
    fn from(seed: &PrngSeed) -> Self {
        match seed {
            PrngSeed::Sodium(bytes) => PrngSeedState::Sodium {
                hex: bytes.iter().map(|b| format!("{:02x}", b)).collect(),
            },
            PrngSeed::Gen5(s) => PrngSeedState::Gen5 { seed: *s },
            PrngSeed::U64(s) => PrngSeedState::U64 { seed: *s },
        }
    }
}

impl PrngSeedState {
    pub fn to_prng_seed(&self) -> PrngSeed {
        match self {
            PrngSeedState::Sodium { hex } => {
                let bytes: Vec<u8> = (0..hex.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0))
                    .collect();
                PrngSeed::Sodium(bytes)
            }
            PrngSeedState::Gen5 { seed } => PrngSeed::Gen5(*seed),
            PrngSeedState::U64 { seed } => PrngSeed::U64(*seed),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FieldState {
    pub weather: Weather,
    pub weather_state: EffectStateSnapshot,
    pub terrain: Terrain,
    pub terrain_state: EffectStateSnapshot,
    pub pseudo_weather: HashMap<String, EffectStateSnapshot>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EffectStateSnapshot {
    pub id: Id,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub effect_order: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_id: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_position: Option<usize>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub data: HashMap<String, EffectValueSnapshot>,
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum EffectValueSnapshot {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SideState {
    pub id: SideId,
    pub name: String,
    pub avatar: String,
    /// Mapping from current pokemon order to original team order. Format matches the
    /// `/team` command (e.g. "213456" for 6-mon teams).
    pub team: String,
    pub pokemon: Vec<PokemonState>,
    pub active: Vec<Option<usize>>,
    pub active_slots: usize,
    pub side_conditions: HashMap<String, EffectStateSnapshot>,
    pub slot_conditions: Vec<HashMap<String, EffectStateSnapshot>>,
    pub choice: ChoiceState,
    /// `None` means the request should be recomputed; `Some(false)` means there is no request.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_request_null: Option<bool>,
    pub fainted_count: u32,
    pub fainted_last_turn: Option<usize>,
    pub zmoves_used: u32,
    pub dynamax_used: bool,
    /// Skip-serialized when false so older snapshots round-trip cleanly.
    #[serde(default, skip_serializing_if = "is_false")]
    pub mechanic_used: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChoiceState {
    pub done: bool,
    pub forced: bool,
    pub actions: Vec<ChoiceActionState>,
    pub mega: bool,
    pub tera: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ChoiceActionState {
    Move {
        move_index: usize,
        target_loc: i8,
        mega: bool,
        tera: bool,
    },
    Switch {
        target_index: usize,
    },
    Team {
        team_order: Vec<usize>,
    },
    Shift,
    Pass,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PokemonState {
    pub set: PokemonSetState,

    pub position: usize,
    pub details: String,

    pub hp: u32,
    pub maxhp: u32,
    pub stats: StatsTable,
    pub level: u8,
    pub gender: Gender,

    pub status: StatusCondition,
    pub status_state: EffectStateSnapshot,

    pub boosts: BoostsTable,

    pub types: Vec<PokemonType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added_type: Option<PokemonType>,

    pub move_slots: Vec<MoveSlotState>,
    pub base_moves: Vec<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_move: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub move_this_turn_result: Option<bool>,

    /// Only serialized if different from `move_slots`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_move_slots: Option<Vec<MoveSlotState>>,

    pub ability: Id,
    pub base_ability: Id,

    pub item: Id,
    pub last_item: Id,
    pub item_state: EffectStateSnapshot,

    pub volatiles: HashMap<String, EffectStateSnapshot>,

    pub fainted: bool,
    pub fainted_this_turn: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub moved_this_turn: bool,
    pub active_turn_started: u32,
    pub active_move_actions: u32,
    pub trapped: bool,
    pub maybe_trapped: bool,
    pub transformed: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub intrepid_sword_boosted: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub dauntless_shield_boosted: bool,
    pub is_active: bool,
    pub is_started: bool,
    pub speed: u32,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub terastallized: Option<PokemonType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub can_terastallize: Option<PokemonType>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stellar_boosted_types: Vec<PokemonType>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub can_mega_evo: Option<String>,

    pub species_id: Id,
    pub base_species_id: Id,

    pub hp_type: PokemonType,
    pub hp_power: u32,

    #[serde(default, skip_serializing_if = "is_false")]
    pub forme_regression: bool,

    /// Defaults to `true` so pre-team-preview snapshots hydrate to "bring everyone".
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub brought: bool,
}

fn default_true() -> bool {
    true
}

fn is_true(v: &bool) -> bool {
    *v
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PokemonSetState {
    pub name: String,
    pub species: String,
    pub item: String,
    pub ability: String,
    pub moves: Vec<String>,
    pub nature: String,
    pub evs: StatsTable,
    pub ivs: StatsTable,
    pub level: u8,
    pub gender: Gender,
    pub shiny: bool,
    pub happiness: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hp_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pokeball: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub gigantamax: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tera_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dynamax_level: Option<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MoveSlotState {
    pub id: Id,
    pub move_name: String,
    pub pp: u32,
    pub maxpp: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    pub disabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled_source: Option<String>,
    pub used: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ActionState {
    Move {
        order: u32,
        priority: i8,
        fractional_priority: f32,
        speed: u32,
        pokemon: PokemonRef,
        target_loc: i8,
        original_target: PokemonRef,
        move_id: Id,
        mega: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        zmove: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        max_move: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        source_effect: Option<Id>,
    },
    Switch {
        order: u32,
        priority: i8,
        speed: u32,
        pokemon: PokemonRef,
        target: PokemonRef,
        #[serde(skip_serializing_if = "Option::is_none")]
        source_effect: Option<Id>,
    },
    Team {
        priority: i8,
        speed: u32,
        pokemon: PokemonRef,
        index: usize,
    },
    Field {
        choice: String,
        priority: i8,
    },
    Pokemon {
        choice: String,
        priority: i8,
        speed: u32,
        pokemon: PokemonRef,
        #[serde(skip_serializing_if = "Option::is_none")]
        event: Option<String>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PokemonRef {
    pub side: usize,
    pub index: usize,
}

impl From<PokemonHandle> for PokemonRef {
    fn from(h: PokemonHandle) -> Self {
        PokemonRef {
            side: h.side,
            index: h.index,
        }
    }
}

impl From<&PokemonRef> for PokemonHandle {
    fn from(r: &PokemonRef) -> Self {
        PokemonHandle::new(r.side, r.index)
    }
}

impl BattleState {
    pub fn from_battle(battle: &Battle) -> Self {
        BattleState {
            game_type: battle.game_type,
            gen: battle.gen,
            turn: battle.turn,
            started: battle.started,
            ended: battle.ended,
            winner: battle.winner,
            request_state: battle.request_state,
            mid_turn: battle.mid_turn,
            field: FieldState::from_field(&battle.field),
            sides: battle.sides.iter().map(SideState::from_side).collect(),
            prng: PrngSeedState::from(&battle.prng.starting_seed),
            log: battle.log.to_protocol().lines().map(String::from).collect(),
            queue: battle
                .queue
                .list
                .iter()
                .map(ActionState::from_action)
                .collect(),
            force_random_chance: battle.force_random_chance,
            force_max_damage: battle.force_max_damage,
            force_random_zero: battle.force_random_zero,
        }
    }

    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }

    /// Strips timestamp protocol messages (`|t:|`) from the log so two snapshots of the
    /// same game state compare equal.
    pub fn normalize(&mut self) {
        self.log = self
            .log
            .iter()
            .map(|line| {
                if line.starts_with("|t:|") {
                    "|t:|".to_string()
                } else {
                    line.clone()
                }
            })
            .collect();
    }
}

impl FieldState {
    pub fn from_field(field: &Field) -> Self {
        FieldState {
            weather: field.weather,
            weather_state: EffectStateSnapshot::from_effect_state(&field.weather_state),
            terrain: field.terrain,
            terrain_state: EffectStateSnapshot::from_effect_state(&field.terrain_state),
            pseudo_weather: field
                .pseudo_weather
                .iter()
                .map(|(k, v)| {
                    (
                        k.as_str().to_string(),
                        EffectStateSnapshot::from_effect_state(v),
                    )
                })
                .collect(),
        }
    }

    pub fn apply_to(&self, field: &mut Field) {
        field.weather = self.weather;
        field.weather_state = self.weather_state.to_effect_state();
        field.terrain = self.terrain;
        field.terrain_state = self.terrain_state.to_effect_state();
        field.pseudo_weather = self
            .pseudo_weather
            .iter()
            .map(|(k, v)| (Id::new(k), v.to_effect_state()))
            .collect();
    }
}

impl EffectStateSnapshot {
    pub fn from_effect_state(es: &EffectState) -> Self {
        EffectStateSnapshot {
            id: es.id.clone(),
            effect_order: es.effect_order,
            duration: es.duration,
            source_id: es.source_id.clone(),
            source_position: es.source_position,
            data: es
                .data
                .as_deref()
                .into_iter()
                .flat_map(|m| m.iter())
                .map(|(k, v)| (k.clone(), EffectValueSnapshot::from_effect_value(v)))
                .collect(),
        }
    }

    pub fn to_effect_state(&self) -> EffectState {
        EffectState {
            id: self.id.clone(),
            effect_order: self.effect_order,
            duration: self.duration,
            source_id: self.source_id.clone(),
            source_position: self.source_position,
            data: if self.data.is_empty() {
                None
            } else {
                Some(Box::new(
                    self.data
                        .iter()
                        .map(|(k, v)| (k.clone(), v.to_effect_value()))
                        .collect(),
                ))
            },
        }
    }
}

impl EffectValueSnapshot {
    pub fn from_effect_value(ev: &EffectValue) -> Self {
        match ev {
            EffectValue::Bool(b) => EffectValueSnapshot::Bool(*b),
            EffectValue::Int(i) => EffectValueSnapshot::Int(*i),
            EffectValue::Float(f) => EffectValueSnapshot::Float(*f),
            EffectValue::Str(s) => EffectValueSnapshot::Str(s.clone()),
            EffectValue::Id(id) => EffectValueSnapshot::Str(id.as_str().to_string()),
        }
    }

    pub fn to_effect_value(&self) -> EffectValue {
        match self {
            EffectValueSnapshot::Bool(b) => EffectValue::Bool(*b),
            EffectValueSnapshot::Int(i) => EffectValue::Int(*i),
            EffectValueSnapshot::Float(f) => EffectValue::Float(*f),
            EffectValueSnapshot::Str(s) => EffectValue::Str(s.clone()),
        }
    }
}

impl SideState {
    pub fn from_side(side: &Side) -> Self {
        // 1-based indices match the `/team` command format.
        let team: Vec<String> = (0..side.pokemon.len())
            .map(|i| format!("{}", i + 1))
            .collect();
        let team_str = if team.len() > 9 {
            team.join(",")
        } else {
            team.join("")
        };

        let active_request_null = if side.request.is_none() {
            Some(true)
        } else {
            None
        };

        SideState {
            id: side.id,
            name: side.name.clone(),
            avatar: side.avatar.clone(),
            team: team_str,
            pokemon: side
                .pokemon
                .iter()
                .map(PokemonState::from_pokemon)
                .collect(),
            active: side.active.clone(),
            active_slots: side.active_slots,
            side_conditions: side
                .side_conditions
                .iter()
                .map(|(k, v)| {
                    (
                        k.as_str().to_string(),
                        EffectStateSnapshot::from_effect_state(v),
                    )
                })
                .collect(),
            slot_conditions: side
                .slot_conditions
                .iter()
                .map(|sc| {
                    sc.iter()
                        .map(|(k, v)| {
                            (
                                k.as_str().to_string(),
                                EffectStateSnapshot::from_effect_state(v),
                            )
                        })
                        .collect()
                })
                .collect(),
            choice: ChoiceState::from_choice(&side.choice),
            active_request_null,
            fainted_count: side.fainted_count,
            fainted_last_turn: side.fainted_last_turn,
            zmoves_used: side.zmoves_used,
            dynamax_used: side.dynamax_used,
            mechanic_used: side.mechanic_used,
        }
    }

    pub fn apply_to(&self, side: &mut Side) {
        side.name = self.name.clone();
        side.avatar = self.avatar.clone();
        side.active = self.active.clone();
        side.rebuild_active_slot_lookup();
        side.active_slots = self.active_slots;
        side.side_conditions = self
            .side_conditions
            .iter()
            .map(|(k, v)| (Id::new(k), v.to_effect_state()))
            .collect();
        side.slot_conditions = self
            .slot_conditions
            .iter()
            .map(|sc| {
                sc.iter()
                    .map(|(k, v)| (Id::new(k), v.to_effect_state()))
                    .collect()
            })
            .collect();
        side.choice = self.choice.to_choice();
        side.fainted_count = self.fainted_count;
        side.fainted_last_turn = self.fainted_last_turn;
        side.zmoves_used = self.zmoves_used;
        side.dynamax_used = self.dynamax_used;
        side.mechanic_used = self.mechanic_used;

        for (i, ps) in self.pokemon.iter().enumerate() {
            if i < side.pokemon.len() {
                ps.apply_to(&mut side.pokemon[i]);
            }
        }
    }
}

impl ChoiceState {
    pub fn from_choice(choice: &Choice) -> Self {
        ChoiceState {
            done: choice.done,
            forced: choice.forced,
            actions: choice
                .actions
                .iter()
                .map(ChoiceActionState::from_choice_action)
                .collect(),
            mega: choice.mega,
            tera: choice.tera,
        }
    }

    pub fn to_choice(&self) -> Choice {
        Choice {
            done: self.done,
            forced: self.forced,
            actions: self.actions.iter().map(|a| a.to_choice_action()).collect(),
            mega: self.mega,
            tera: self.tera,
            cant_undo: false,
            forced_switches_left: 0,
            forced_passes_left: 0,
            switch_ins: std::collections::HashSet::new(),
        }
    }
}

impl ChoiceActionState {
    pub fn from_choice_action(action: &ChoiceAction) -> Self {
        match action {
            ChoiceAction::Move {
                move_index,
                target_loc,
                mega,
                tera,
            } => ChoiceActionState::Move {
                move_index: *move_index,
                target_loc: *target_loc,
                mega: *mega,
                tera: *tera,
            },
            ChoiceAction::Switch { target_index } => ChoiceActionState::Switch {
                target_index: *target_index,
            },
            ChoiceAction::Team { team_order } => ChoiceActionState::Team {
                team_order: team_order.clone(),
            },
            ChoiceAction::Shift => ChoiceActionState::Shift,
            ChoiceAction::Pass => ChoiceActionState::Pass,
        }
    }

    pub fn to_choice_action(&self) -> ChoiceAction {
        match self {
            ChoiceActionState::Move {
                move_index,
                target_loc,
                mega,
                tera,
            } => ChoiceAction::Move {
                move_index: *move_index,
                target_loc: *target_loc,
                mega: *mega,
                tera: *tera,
            },
            ChoiceActionState::Switch { target_index } => ChoiceAction::Switch {
                target_index: *target_index,
            },
            ChoiceActionState::Team { team_order } => ChoiceAction::Team {
                team_order: team_order.clone(),
            },
            ChoiceActionState::Shift => ChoiceAction::Shift,
            ChoiceActionState::Pass => ChoiceAction::Pass,
        }
    }
}

impl PokemonState {
    pub fn from_pokemon(pokemon: &Pokemon) -> Self {
        // base_move_slots is left unpopulated; base_moves carries the reference list.
        let base_move_slots = if pokemon.base_moves.len() != pokemon.move_slots.len()
            || !pokemon
                .base_moves
                .iter()
                .zip(pokemon.move_slots.iter())
                .all(|(base_id, ms)| *base_id == ms.id)
        {
            None
        } else {
            None
        };

        PokemonState {
            set: PokemonSetState::from_set(&pokemon.set),
            position: pokemon.position,
            details: pokemon.details.clone(),
            hp: pokemon.hp,
            maxhp: pokemon.maxhp,
            stats: pokemon.stats,
            level: pokemon.level,
            gender: pokemon.gender,
            status: pokemon.status,
            status_state: EffectStateSnapshot::from_effect_state(&pokemon.status_state),
            boosts: pokemon.boosts,
            types: pokemon.types.iter().copied().collect(),
            added_type: pokemon.added_type,
            move_slots: pokemon
                .move_slots
                .iter()
                .map(MoveSlotState::from_move_slot)
                .collect(),
            base_moves: pokemon.base_moves.clone(),
            last_move: pokemon.last_move.clone(),
            move_this_turn_result: pokemon.move_this_turn_result,
            base_move_slots,
            ability: pokemon.ability.clone(),
            base_ability: pokemon.base_ability.clone(),
            item: pokemon.item.clone(),
            last_item: pokemon.last_item.clone(),
            item_state: EffectStateSnapshot::from_effect_state(&pokemon.item_state),
            volatiles: pokemon
                .volatiles
                .iter()
                .map(|(k, v)| {
                    (
                        k.as_str().to_string(),
                        EffectStateSnapshot::from_effect_state(v),
                    )
                })
                .collect(),
            fainted: pokemon.fainted,
            fainted_this_turn: pokemon.fainted_this_turn,
            moved_this_turn: pokemon.moved_this_turn,
            active_turn_started: pokemon.active_turn_started,
            active_move_actions: pokemon.active_move_actions,
            trapped: pokemon.trapped,
            maybe_trapped: pokemon.maybe_trapped,
            transformed: pokemon.transformed,
            intrepid_sword_boosted: pokemon.intrepid_sword_boosted,
            dauntless_shield_boosted: pokemon.dauntless_shield_boosted,
            is_active: pokemon.is_active,
            is_started: pokemon.is_started,
            speed: pokemon.speed,
            terastallized: pokemon.terastallized,
            can_terastallize: pokemon.can_terastallize,
            stellar_boosted_types: pokemon.stellar_boosted_types.iter().copied().collect(),
            can_mega_evo: pokemon.can_mega_evo.clone(),
            species_id: Id::new(&pokemon.species.name),
            base_species_id: Id::new(&pokemon.base_species.name),
            hp_type: pokemon.hp_type,
            hp_power: pokemon.hp_power,
            forme_regression: pokemon.forme_regression,
            brought: pokemon.brought,
        }
    }

    /// Updates mutable fields on an existing Pokemon. Species lookups remain the caller's job.
    pub fn apply_to(&self, pokemon: &mut Pokemon) {
        pokemon.position = self.position;
        pokemon.details = self.details.clone();
        pokemon.hp = self.hp;
        pokemon.maxhp = self.maxhp;
        pokemon.stats = self.stats;
        pokemon.level = self.level;
        pokemon.gender = self.gender;
        pokemon.status = self.status;
        pokemon.status_state = self.status_state.to_effect_state();
        pokemon.boosts = self.boosts;
        pokemon.types = self.types.iter().copied().collect();
        pokemon.added_type = self.added_type;
        pokemon.move_slots = self.move_slots.iter().map(|ms| ms.to_move_slot()).collect();
        pokemon.base_moves = self.base_moves.clone();
        pokemon.last_move = self.last_move.clone();
        pokemon.move_this_turn_result = self.move_this_turn_result;
        pokemon.ability = self.ability.clone();
        pokemon.base_ability = self.base_ability.clone();
        pokemon.item = self.item.clone();
        pokemon.last_item = self.last_item.clone();
        pokemon.item_state = self.item_state.to_effect_state();
        pokemon.volatiles = self
            .volatiles
            .iter()
            .map(|(k, v)| (Id::new(k), v.to_effect_state()))
            .collect();
        pokemon.fainted = self.fainted;
        pokemon.fainted_this_turn = self.fainted_this_turn;
        pokemon.moved_this_turn = self.moved_this_turn;
        pokemon.active_turn_started = self.active_turn_started;
        pokemon.active_move_actions = self.active_move_actions;
        pokemon.trapped = self.trapped;
        pokemon.maybe_trapped = self.maybe_trapped;
        pokemon.transformed = self.transformed;
        pokemon.intrepid_sword_boosted = self.intrepid_sword_boosted;
        pokemon.dauntless_shield_boosted = self.dauntless_shield_boosted;
        pokemon.is_active = self.is_active;
        pokemon.is_started = self.is_started;
        pokemon.speed = self.speed;
        pokemon.terastallized = self.terastallized;
        pokemon.can_terastallize = self.can_terastallize;
        pokemon.stellar_boosted_types = self.stellar_boosted_types.iter().copied().collect();
        pokemon.can_mega_evo = self.can_mega_evo.clone();
        pokemon.hp_type = self.hp_type;
        pokemon.hp_power = self.hp_power;
        pokemon.forme_regression = self.forme_regression;
        pokemon.brought = self.brought;
    }
}

impl PokemonSetState {
    pub fn from_set(set: &PokemonSet) -> Self {
        PokemonSetState {
            name: set.name.clone(),
            species: set.species.clone(),
            item: set.item.clone(),
            ability: set.ability.clone(),
            moves: set.moves.clone(),
            nature: format!("{:?}", set.nature),
            evs: set.evs,
            ivs: set.ivs,
            level: set.level,
            gender: set.gender,
            shiny: set.shiny,
            happiness: set.happiness,
            hp_type: set.hp_type.clone(),
            pokeball: set.pokeball.clone(),
            gigantamax: set.gigantamax,
            tera_type: set.tera_type.clone(),
            dynamax_level: set.dynamax_level,
        }
    }

    pub fn to_set(&self) -> PokemonSet {
        use crate::stats::Nature;
        let nature = match self.nature.as_str() {
            "Hardy" => Nature::Hardy,
            "Lonely" => Nature::Lonely,
            "Brave" => Nature::Brave,
            "Adamant" => Nature::Adamant,
            "Naughty" => Nature::Naughty,
            "Bold" => Nature::Bold,
            "Docile" => Nature::Docile,
            "Relaxed" => Nature::Relaxed,
            "Impish" => Nature::Impish,
            "Lax" => Nature::Lax,
            "Timid" => Nature::Timid,
            "Hasty" => Nature::Hasty,
            "Serious" => Nature::Serious,
            "Jolly" => Nature::Jolly,
            "Naive" => Nature::Naive,
            "Modest" => Nature::Modest,
            "Mild" => Nature::Mild,
            "Quiet" => Nature::Quiet,
            "Bashful" => Nature::Bashful,
            "Rash" => Nature::Rash,
            "Calm" => Nature::Calm,
            "Gentle" => Nature::Gentle,
            "Sassy" => Nature::Sassy,
            "Careful" => Nature::Careful,
            "Quirky" => Nature::Quirky,
            _ => Nature::default(),
        };

        PokemonSet {
            name: self.name.clone(),
            species: self.species.clone(),
            item: self.item.clone(),
            ability: self.ability.clone(),
            moves: self.moves.clone(),
            nature,
            evs: self.evs,
            ivs: self.ivs,
            level: self.level,
            gender: self.gender,
            shiny: self.shiny,
            happiness: self.happiness,
            hp_type: self.hp_type.clone(),
            pokeball: self.pokeball.clone(),
            gigantamax: self.gigantamax,
            tera_type: self.tera_type.clone(),
            dynamax_level: self.dynamax_level,
        }
    }
}

impl MoveSlotState {
    pub fn from_move_slot(ms: &MoveSlot) -> Self {
        MoveSlotState {
            id: ms.id.clone(),
            move_name: ms.move_name.clone(),
            pp: ms.pp,
            maxpp: ms.maxpp,
            target: ms.target.clone(),
            disabled: ms.disabled,
            disabled_source: ms.disabled_source.clone(),
            used: ms.used,
        }
    }

    pub fn to_move_slot(&self) -> MoveSlot {
        MoveSlot {
            id: self.id.clone(),
            move_index: None,
            move_name: self.move_name.clone(),
            pp: self.pp,
            maxpp: self.maxpp,
            target: self.target.clone(),
            disabled: self.disabled,
            disabled_source: self.disabled_source.clone(),
            used: self.used,
        }
    }
}

impl ActionState {
    pub fn from_action(action: &Action) -> Self {
        match action {
            Action::Move(a) => ActionState::Move {
                order: a.order,
                priority: a.priority,
                fractional_priority: a.fractional_priority,
                speed: a.speed,
                pokemon: a.pokemon.into(),
                target_loc: a.target_loc,
                original_target: a.original_target.into(),
                move_id: a.move_id.clone(),
                mega: match a.mega {
                    MegaState::None => "none".to_string(),
                    MegaState::Pending => "pending".to_string(),
                    MegaState::Done => "done".to_string(),
                },
                zmove: a.zmove.clone(),
                max_move: a.max_move.clone(),
                source_effect: a.source_effect.clone(),
            },
            Action::Switch(a) => ActionState::Switch {
                order: a.order,
                priority: a.priority,
                speed: a.speed,
                pokemon: a.pokemon.into(),
                target: a.target.into(),
                source_effect: a.source_effect.clone(),
            },
            Action::Team(a) => ActionState::Team {
                priority: a.priority,
                speed: a.speed,
                pokemon: a.pokemon.into(),
                index: a.index,
            },
            Action::Field(a) => ActionState::Field {
                choice: match a.choice {
                    FieldActionType::Start => "start".to_string(),
                    FieldActionType::Residual => "residual".to_string(),
                    FieldActionType::Pass => "pass".to_string(),
                    FieldActionType::BeforeTurn => "beforeTurn".to_string(),
                },
                priority: a.priority,
            },
            Action::Pokemon(a) => ActionState::Pokemon {
                choice: match a.choice {
                    PokemonActionType::MegaEvo => "megaEvo".to_string(),
                    PokemonActionType::MegaEvoX => "megaEvoX".to_string(),
                    PokemonActionType::MegaEvoY => "megaEvoY".to_string(),
                    PokemonActionType::Shift => "shift".to_string(),
                    PokemonActionType::RunSwitch => "runSwitch".to_string(),
                    PokemonActionType::Event => "event".to_string(),
                    PokemonActionType::RunDynamax => "runDynamax".to_string(),
                    PokemonActionType::Terastallize => "terastallize".to_string(),
                },
                priority: a.priority,
                speed: a.speed,
                pokemon: a.pokemon.into(),
                event: a.event.clone(),
            },
        }
    }

    pub fn to_action(&self) -> Action {
        match self {
            ActionState::Move {
                order,
                priority,
                fractional_priority,
                speed,
                pokemon,
                target_loc,
                original_target,
                move_id,
                mega,
                zmove,
                max_move,
                source_effect,
            } => Action::Move(MoveAction {
                order: *order,
                priority: *priority,
                fractional_priority: *fractional_priority,
                speed: *speed,
                pokemon: pokemon.into(),
                target_loc: *target_loc,
                original_target: original_target.into(),
                move_id: move_id.clone(),
                mega: match mega.as_str() {
                    "pending" => MegaState::Pending,
                    "done" => MegaState::Done,
                    _ => MegaState::None,
                },
                zmove: zmove.clone(),
                max_move: max_move.clone(),
                source_effect: source_effect.clone(),
            }),
            ActionState::Switch {
                order,
                priority,
                speed,
                pokemon,
                target,
                source_effect,
            } => Action::Switch(SwitchAction {
                order: *order,
                priority: *priority,
                speed: *speed,
                pokemon: pokemon.into(),
                target: target.into(),
                source_effect: source_effect.clone(),
            }),
            ActionState::Team {
                priority,
                speed,
                pokemon,
                index,
            } => Action::Team(TeamAction {
                priority: *priority,
                speed: *speed,
                pokemon: pokemon.into(),
                index: *index,
            }),
            ActionState::Field { choice, priority } => Action::Field(FieldAction {
                choice: match choice.as_str() {
                    "start" => FieldActionType::Start,
                    "residual" => FieldActionType::Residual,
                    "pass" => FieldActionType::Pass,
                    "beforeTurn" => FieldActionType::BeforeTurn,
                    _ => FieldActionType::Pass,
                },
                priority: *priority,
            }),
            ActionState::Pokemon {
                choice,
                priority,
                speed,
                pokemon,
                event,
            } => Action::Pokemon(PokemonAction {
                choice: match choice.as_str() {
                    "megaEvo" => PokemonActionType::MegaEvo,
                    "megaEvoX" => PokemonActionType::MegaEvoX,
                    "megaEvoY" => PokemonActionType::MegaEvoY,
                    "shift" => PokemonActionType::Shift,
                    "runSwitch" => PokemonActionType::RunSwitch,
                    "event" => PokemonActionType::Event,
                    "runDynamax" => PokemonActionType::RunDynamax,
                    "terastallize" => PokemonActionType::Terastallize,
                    _ => PokemonActionType::Event,
                },
                priority: *priority,
                speed: *speed,
                pokemon: pokemon.into(),
                event: event.clone(),
            }),
        }
    }
}

impl Battle {
    pub fn to_state(&self) -> BattleState {
        BattleState::from_battle(self)
    }

    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        self.to_state().to_json()
    }

    /// Caller supplies a `Dex` because `BattleState` carries only IDs, not metadata tables.
    /// Protocol log lines, the transient `active_move`, and `moves_used_this_turn` are NOT
    /// recovered — consumers shouldn't depend on them across a hydrate boundary.
    pub fn from_state(state: &BattleState, dex: crate::dex::Dex) -> Result<Self, String> {
        use crate::battle::BattleOptions;
        use crate::types::SideId;

        let mut battle = Battle::new(BattleOptions {
            game_type: state.game_type,
            gen: state.gen,
            seed: Some(state.prng.to_prng_seed()),
            force_random_chance: state.force_random_chance,
            dex,
        });

        battle.turn = state.turn;
        battle.started = state.started;
        battle.ended = state.ended;
        battle.winner = state.winner;
        battle.request_state = state.request_state;
        battle.mid_turn = state.mid_turn;
        battle.force_max_damage = state.force_max_damage;
        battle.force_random_zero = state.force_random_zero;

        // set_player constructs each Pokemon via dex species lookup; the apply_to calls
        // below then overlay HP/boosts/volatiles/etc.
        for (idx, side_state) in state.sides.iter().enumerate() {
            let team: Vec<PokemonSet> =
                side_state.pokemon.iter().map(|ps| ps.set.to_set()).collect();
            let side_id = match idx {
                0 => SideId::P1,
                1 => SideId::P2,
                _ => return Err(format!("unsupported side index {}", idx)),
            };
            battle.set_player(side_id, side_state.name.clone(), team);
        }

        state.field.apply_to(&mut battle.field);

        for (idx, side_state) in state.sides.iter().enumerate() {
            if idx >= battle.sides.len() {
                return Err(format!("side index {} out of range", idx));
            }
            side_state.apply_to(&mut battle.sides[idx]);
        }

        // Re-resolve species when the snapshot's species_id diverges from the set-derived
        // base (Aegislash blade, Mimikyu busted, Cherrim sunshine, etc.).
        for (s_idx, side_state) in state.sides.iter().enumerate() {
            for (p_idx, pkmn_state) in side_state.pokemon.iter().enumerate() {
                if p_idx >= battle.sides[s_idx].pokemon.len() {
                    continue;
                }
                let pokemon = &mut battle.sides[s_idx].pokemon[p_idx];
                if pkmn_state.species_id != pkmn_state.base_species_id {
                    let species = battle
                        .dex
                        .get_species(&pkmn_state.species_id)
                        .cloned()
                        .ok_or_else(|| {
                            format!("unknown species {}", pkmn_state.species_id.as_str())
                        })?;
                    pokemon.species = species;
                }
            }
        }

        battle.queue.list = state.queue.iter().map(|a| a.to_action()).collect();

        Ok(battle)
    }

    pub fn from_json(json: &str, dex: crate::dex::Dex) -> Result<Self, String> {
        let state = BattleState::from_json(json).map_err(|e| e.to_string())?;
        Self::from_state(&state, dex)
    }

    /// 16 non-crit damage rolls (85%..100%) from `attacker_move` against `target`. Returns
    /// an empty vec for status moves / immunities. Does not apply any "what the opponent does
    /// this turn" effects (Tailwind, screens that fire before the hit) — callers must apply
    /// those to the battle state first.
    pub fn calculate_damage_rolls(
        &self,
        attacker: PokemonHandle,
        target: PokemonHandle,
        attacker_move: &Id,
    ) -> Vec<u32> {
        let Some((max_no_crit, _max_crit)) =
            crate::engine::calc_damage_range(self, attacker, target, attacker_move)
        else {
            return Vec::new();
        };
        (85..=100u32)
            .map(|roll| (max_no_crit as u64 * roll as u64 / 100) as u32)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_prng_seed_roundtrip() {
        let seed = PrngSeed::Gen5([1, 2, 3, 4]);
        let state = PrngSeedState::from(&seed);
        let back = state.to_prng_seed();
        match back {
            PrngSeed::Gen5(s) => assert_eq!(s, [1, 2, 3, 4]),
            _ => panic!("expected Gen5 seed"),
        }

        let seed = PrngSeed::Sodium(vec![0xde, 0xad, 0xbe, 0xef]);
        let state = PrngSeedState::from(&seed);
        let back = state.to_prng_seed();
        match back {
            PrngSeed::Sodium(bytes) => assert_eq!(bytes, vec![0xde, 0xad, 0xbe, 0xef]),
            _ => panic!("expected Sodium seed"),
        }
    }

    #[test]
    fn test_effect_state_roundtrip() {
        let mut es = EffectState::default();
        es.id = Id::new("stealthrock");
        es.duration = Some(5);
        es.source_id = Some(Id::new("p1a"));
        es.data_mut()
            .insert("layers".to_string(), EffectValue::Int(2));
        es.data_mut()
            .insert("active".to_string(), EffectValue::Bool(true));

        let snapshot = EffectStateSnapshot::from_effect_state(&es);
        let back = snapshot.to_effect_state();

        assert_eq!(back.id, es.id);
        assert_eq!(back.duration, es.duration);
        assert_eq!(back.source_id, es.source_id);
        assert_eq!(back.data.as_deref().map(|m| m.len()).unwrap_or(0), 2);
    }

    #[test]
    fn test_normalize_log() {
        let mut state = BattleState {
            game_type: GameType::Singles,
            gen: 9,
            turn: 1,
            started: true,
            ended: false,
            winner: None,
            request_state: RequestState::None,
            mid_turn: false,
            field: FieldState {
                weather: Weather::None,
                weather_state: EffectStateSnapshot::from_effect_state(&EffectState::default()),
                terrain: Terrain::None,
                terrain_state: EffectStateSnapshot::from_effect_state(&EffectState::default()),
                pseudo_weather: HashMap::new(),
            },
            sides: vec![],
            prng: PrngSeedState::Gen5 { seed: [0; 4] },
            log: vec![
                "|start".to_string(),
                "|t:|1712345678".to_string(),
                "|turn|1".to_string(),
            ],
            queue: vec![],
            force_random_chance: None,
            force_max_damage: false,
            force_random_zero: false,
        };

        state.normalize();
        assert_eq!(state.log[0], "|start");
        assert_eq!(state.log[1], "|t:|");
        assert_eq!(state.log[2], "|turn|1");
    }

    #[test]
    fn test_choice_roundtrip() {
        let choice = Choice {
            done: true,
            forced: false,
            actions: vec![
                ChoiceAction::Move {
                    move_index: 0,
                    target_loc: 1,
                    mega: false,
                    tera: true,
                },
                ChoiceAction::Switch { target_index: 3 },
            ],
            mega: false,
            tera: true,
            ..Default::default()
        };

        let state = ChoiceState::from_choice(&choice);
        let back = state.to_choice();

        assert_eq!(back.done, choice.done);
        assert_eq!(back.forced, choice.forced);
        assert_eq!(back.mega, choice.mega);
        assert_eq!(back.tera, choice.tera);
        assert_eq!(back.actions.len(), 2);
    }

    #[test]
    fn test_battle_state_json_roundtrip() {
        let state = BattleState {
            game_type: GameType::Singles,
            gen: 9,
            turn: 5,
            started: true,
            ended: false,
            winner: None,
            request_state: RequestState::None,
            mid_turn: true,
            field: FieldState {
                weather: Weather::RainDance,
                weather_state: EffectStateSnapshot::from_effect_state(&EffectState::default()),
                terrain: Terrain::None,
                terrain_state: EffectStateSnapshot::from_effect_state(&EffectState::default()),
                pseudo_weather: HashMap::new(),
            },
            sides: vec![],
            prng: PrngSeedState::Gen5 {
                seed: [42, 0, 0, 0],
            },
            log: vec!["|start".to_string()],
            queue: vec![],
            force_random_chance: None,
            force_max_damage: false,
            force_random_zero: false,
        };

        let json = state.to_json().unwrap();
        let back = BattleState::from_json(&json).unwrap();

        assert_eq!(back.turn, 5);
        assert!(back.mid_turn);
        assert_eq!(back.field.weather, Weather::RainDance);
    }

    /// Build a real Champions battle, snapshot it, hydrate the snapshot
    /// back into a fresh battle, and assert the second snapshot matches
    /// the first. This is the foundational gate for any external client
    /// (Python wrappers, replay tools) that wants to ship state into the
    /// engine — if hydration drops or corrupts a field, downstream MCTS
    /// runs against the recovered battle would diverge silently.
    #[test]
    fn test_battle_hydration_roundtrip() {
        use crate::data_loader::{find_data_dir, load_champions_data};
        use crate::dex::Dex;
        use crate::pokemon::PokemonHandle;
        use crate::test_helpers::{build_singles_battle, default_pikachu_team};

        let mut battle1 =
            build_singles_battle(default_pikachu_team(), default_pikachu_team(), 12345);

        // Mutate runtime state so the test exercises the fields hydration
        // is actually responsible for: HP damage, volatiles, boosts, side
        // conditions, weather, and turn counter. A freshly-built battle
        // would survive even a no-op hydration.
        battle1.turn = 7;
        battle1.field.weather = Weather::RainDance;
        battle1.field.weather_state.duration = Some(5);

        let p1_lead = PokemonHandle::new(0, 0);
        let mon1 = battle1.get_pokemon_mut(p1_lead);
        mon1.hp = mon1.maxhp / 2;
        mon1.boosts.atk = 2;
        mon1.boosts.spe = -1;
        mon1.status = StatusCondition::Brn;
        mon1.volatiles.insert(
            Id::new("substitute"),
            EffectState {
                id: Id::new("substitute"),
                duration: None,
                source_id: Some(Id::new("p1a")),
                source_position: None,
                effect_order: 0,
                data: {
                    let mut d = HashMap::new();
                    d.insert("hp".to_string(), EffectValue::Int(25));
                    Some(Box::new(d))
                },
            },
        );

        let p2_lead = PokemonHandle::new(1, 0);
        let mon2 = battle1.get_pokemon_mut(p2_lead);
        mon2.hp = mon2.maxhp - 3;

        battle1.sides[1].side_conditions.insert(
            Id::new("stealthrock"),
            EffectState {
                id: Id::new("stealthrock"),
                duration: None,
                source_id: None,
                source_position: None,
                effect_order: 0,
                data: None,
            },
        );

        let mut state1 = battle1.to_state();

        let mut dex = Dex::new(9);
        let data_dir = find_data_dir().expect("data directory not found");
        load_champions_data(&mut dex, &data_dir);
        let battle2 = Battle::from_state(&state1, dex).expect("hydration succeeds");
        let mut state2 = battle2.to_state();

        // The protocol log is intentionally not preserved across the hydrate
        // boundary (see Battle::from_state docstring). Strip both logs before
        // comparing so log divergence doesn't drown out real mismatches.
        state1.log.clear();
        state2.log.clear();

        let json1 = state1.to_json().unwrap();
        let json2 = state2.to_json().unwrap();
        let v1: serde_json::Value = serde_json::from_str(&json1).unwrap();
        let v2: serde_json::Value = serde_json::from_str(&json2).unwrap();
        assert_eq!(v1, v2, "hydrated battle's snapshot diverged from original");
    }

    /// Same shape as the singles roundtrip but on a doubles battle.
    /// Doubles has 2 active slots per side, so both `set_active_slot` calls
    /// and slot conditions must survive hydration.
    #[test]
    fn test_doubles_battle_hydration_roundtrip() {
        use crate::data_loader::{find_data_dir, load_champions_data};
        use crate::dex::Dex;
        use crate::pokemon::PokemonHandle;
        use crate::test_helpers::{build_doubles_battle, default_pikachu_team};

        let mut battle1 =
            build_doubles_battle(default_pikachu_team(), default_pikachu_team(), 99);
        battle1.turn = 3;

        // Hit slot-1 actives so this exercises the doubles-specific path.
        let p1_slot1 = PokemonHandle::new(0, 1);
        battle1.get_pokemon_mut(p1_slot1).hp -= 7;
        battle1.get_pokemon_mut(p1_slot1).boosts.spa = 1;

        let mut state1 = battle1.to_state();

        let mut dex = Dex::new(9);
        let data_dir = find_data_dir().expect("data directory not found");
        load_champions_data(&mut dex, &data_dir);
        let battle2 = Battle::from_state(&state1, dex).expect("hydration succeeds");
        let mut state2 = battle2.to_state();

        state1.log.clear();
        state2.log.clear();

        let v1: serde_json::Value = serde_json::from_str(&state1.to_json().unwrap()).unwrap();
        let v2: serde_json::Value = serde_json::from_str(&state2.to_json().unwrap()).unwrap();
        assert_eq!(v1, v2, "doubles hydration diverged");

        // Sanity-check active slots are populated for both sides.
        assert_eq!(battle2.sides[0].active.len(), 2);
        assert_eq!(battle2.sides[1].active.len(), 2);
        assert_eq!(battle2.sides[0].active[0], Some(0));
        assert_eq!(battle2.sides[0].active[1], Some(1));
    }

    /// `calculate_damage_rolls` returns the 16 standard damage rolls when
    /// the move deals damage, and an empty vec for status moves / immunities.
    /// Foul-play uses this output to invert observed HP% and infer attacker
    /// stat ranges, so the contract — exactly 16 strictly-non-decreasing
    /// values — matters.
    #[test]
    fn test_calculate_damage_rolls() {
        use crate::pokemon::PokemonHandle;
        use crate::test_helpers::{build_singles_battle, default_pikachu_team};

        let battle = build_singles_battle(default_pikachu_team(), default_pikachu_team(), 7);
        let p1 = PokemonHandle::new(0, 0);
        let p2 = PokemonHandle::new(1, 0);
        let thunderbolt = Id::new("thunderbolt");

        let rolls = battle.calculate_damage_rolls(p1, p2, &thunderbolt);
        assert_eq!(rolls.len(), 16, "should produce 16 rolls");
        for window in rolls.windows(2) {
            assert!(
                window[0] <= window[1],
                "rolls must be non-decreasing: {} > {}",
                window[0],
                window[1]
            );
        }
        assert!(rolls[0] > 0, "thunderbolt vs pikachu should deal damage");

        // Status moves / non-damaging moves return empty — pikachu fixture
        // doesn't have one, so use a quick-attack-vs-self test (self-targeting
        // a damaging move on a non-self target through the existing handle
        // hits the immunity branch only if types align; instead use a
        // status volatile-move name that doesn't exist on this set).
        // Simpler check: an unknown move id returns an empty vec.
        let bogus = Id::new("notarealmove");
        assert_eq!(battle.calculate_damage_rolls(p1, p2, &bogus), Vec::<u32>::new());
    }
}
