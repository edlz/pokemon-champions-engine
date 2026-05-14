//! Item data definitions.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::id::Id;
use crate::stats::BoostsTable;
use crate::types::Nonstandard;

use super::conditions::ConditionData;

/// `true` for a generic Z crystal, or a species-specific Z move name.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ZMove {
    Generic(bool),
    Specific(String),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NaturalGiftData {
    #[serde(rename = "basePower")]
    pub base_power: u32,
    #[serde(rename = "type")]
    pub gift_type: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FlingData {
    #[serde(rename = "basePower")]
    pub base_power: u32,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default, rename = "volatileStatus")]
    pub volatile_status: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ItemData {
    #[serde(default)]
    pub id: Id,
    pub name: String,
    #[serde(default)]
    pub num: i32,
    #[serde(default)]
    pub spritenum: Option<u32>,

    #[serde(default, rename = "isBerry")]
    pub is_berry: bool,
    #[serde(default, rename = "isGem")]
    pub is_gem: bool,
    #[serde(default, rename = "isPokeball")]
    pub is_pokeball: bool,
    /// Red/Blue Orb.
    #[serde(default, rename = "isPrimalOrb")]
    pub is_primal_orb: bool,
    /// Choice Band / Scarf / Specs.
    #[serde(default, rename = "isChoice")]
    pub is_choice: bool,
    #[serde(default, rename = "ignoreKlutz")]
    pub ignore_klutz: bool,

    #[serde(default)]
    pub fling: Option<FlingData>,

    /// For a mega stone: map from base species to mega species,
    /// e.g. {"Charizard": "Charizard-Mega-X"}.
    #[serde(default, rename = "megaStone")]
    pub mega_stone: Option<HashMap<String, String>>,
    #[serde(default, rename = "zMove")]
    pub z_move: Option<ZMove>,
    /// For a generic Z crystal: the type of the Z Move.
    #[serde(default, rename = "zMoveType")]
    pub z_move_type: Option<String>,
    /// For a species-specific Z crystal: the source move.
    #[serde(default, rename = "zMoveFrom")]
    pub z_move_from: Option<String>,
    /// For a species-specific Z crystal: the species that can use it.
    #[serde(default, rename = "itemUser")]
    pub item_user: Vec<String>,

    /// Arceus plate type.
    #[serde(default, rename = "onPlate")]
    pub on_plate: Option<String>,
    /// Drive: type Techno Blast becomes.
    #[serde(default, rename = "onDrive")]
    pub on_drive: Option<String>,
    /// Memory: type Multi-Attack becomes.
    #[serde(default, rename = "onMemory")]
    pub on_memory: Option<String>,
    /// Forced forme change when this item is held.
    #[serde(default, rename = "forcedForme")]
    pub forced_forme: Option<String>,

    #[serde(default, rename = "naturalGift")]
    pub natural_gift: Option<NaturalGiftData>,

    /// Inline condition data (Leftovers, Life Orb, etc.).
    #[serde(default)]
    pub condition: Option<ConditionData>,

    #[serde(default)]
    pub boosts: Option<BoostsTable>,

    #[serde(default, rename = "shortDesc")]
    pub short_desc: String,
    #[serde(default)]
    pub desc: String,
    #[serde(default)]
    pub gen: u8,
    #[serde(default, rename = "isNonstandard")]
    pub is_nonstandard: Option<Nonstandard>,
}
