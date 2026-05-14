//! Runtime state and metadata for game-mechanic effects (moves, abilities, items, conditions).

use std::collections::HashMap;

use crate::id::Id;
use crate::pokemon_set::PokemonSet;
use crate::types::{EffectType, Nonstandard};

/// Runtime state for an active effect (status, volatile, side condition, etc.).
///
/// `data` is `Option<Box<HashMap>>` so that the no-entries case — the common one for
/// volatiles / status / item EffectStates — is an 8-byte pointer copy rather than a
/// full HashMap clone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EffectState {
    pub id: Id,
    /// Ordering tiebreaker when multiple effects of the same type are active.
    pub effect_order: u32,
    /// Remaining duration in turns. `None` means permanent.
    pub duration: Option<u32>,
    pub source_id: Option<Id>,
    /// Position of the source pokemon, tracked across switches.
    pub source_position: Option<usize>,
    /// Allocation is deferred until first insert.
    pub data: Option<Box<HashMap<String, EffectValue>>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EffectValue {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Id(Id),
}

impl EffectValue {
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            EffectValue::Bool(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i64> {
        match self {
            EffectValue::Int(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            EffectValue::Str(v) => Some(v),
            EffectValue::Id(v) => Some(v.as_str()),
            _ => None,
        }
    }
}

impl EffectState {
    pub fn new(id: Id) -> Self {
        EffectState {
            id,
            ..Default::default()
        }
    }

    pub fn get(&self, key: &str) -> Option<&EffectValue> {
        self.data.as_deref().and_then(|m| m.get(key))
    }

    pub fn set(&mut self, key: &str, value: EffectValue) {
        self.data
            .get_or_insert_with(|| Box::new(HashMap::new()))
            .insert(key.to_string(), value);
    }

    pub fn data_mut(&mut self) -> &mut HashMap<String, EffectValue> {
        self.data.get_or_insert_with(|| Box::new(HashMap::new()))
    }

    pub fn get_int(&self, key: &str) -> Option<i64> {
        self.data
            .as_deref()
            .and_then(|m| m.get(key))
            .and_then(|v| v.as_int())
    }

    pub fn get_bool(&self, key: &str) -> Option<bool> {
        self.data
            .as_deref()
            .and_then(|m| m.get(key))
            .and_then(|v| v.as_bool())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EffectRef {
    pub effect_type: EffectType,
    pub id: Id,
    pub name: String,
}

impl EffectRef {
    pub fn new(effect_type: EffectType, id: Id, name: &str) -> Self {
        EffectRef {
            effect_type,
            id,
            name: name.to_string(),
        }
    }

    pub fn none() -> Self {
        EffectRef {
            effect_type: EffectType::Condition,
            id: Id::none(),
            name: String::new(),
        }
    }
}

/// Static data shared by all effect types (moves, abilities, items, conditions) before specialization.
#[derive(Clone, Debug, Default)]
pub struct EffectData {
    pub name: String,
    pub desc: String,
    pub short_desc: String,
    pub duration: Option<u32>,
    pub effect_type: Option<String>,
    /// Whether this effect ignores Substitute.
    pub infiltrates: bool,
    pub is_nonstandard: Option<Nonstandard>,
}

/// Base data for `Move`, `Ability`, `Item`, `Condition`, etc.
#[derive(Clone, Debug)]
pub struct BasicEffect {
    pub id: Id,
    pub effect_type: EffectType,
    pub name: String,
    /// Full name with prefix (e.g. "move: Earthquake", "ability: Intimidate").
    pub fullname: String,
    pub exists: bool,
    pub gen: u8,
    pub source_effect: String,
    pub desc: String,
    pub short_desc: String,
    pub duration: Option<u32>,
    pub is_nonstandard: Option<Nonstandard>,
}

impl Default for BasicEffect {
    fn default() -> Self {
        BasicEffect {
            id: Id::none(),
            effect_type: EffectType::Condition,
            name: String::new(),
            fullname: String::new(),
            exists: true,
            gen: 0,
            source_effect: String::new(),
            desc: String::new(),
            short_desc: String::new(),
            duration: None,
            is_nonstandard: None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct PlayerOptions {
    pub name: Option<String>,
    pub avatar: Option<String>,
    pub rating: Option<u32>,
    /// `None` means random team.
    pub team: Option<Vec<PokemonSet>>,
    pub seed: Option<[u64; 4]>,
}
