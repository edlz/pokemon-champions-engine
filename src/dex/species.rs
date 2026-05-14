//! Pokemon species data.

use serde::{Deserialize, Serialize};

use crate::id::Id;
use crate::stats::StatsTable;
use crate::types::{Nonstandard, PokemonType};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpeciesTag {
    Mythical,
    #[serde(rename = "Restricted Legendary")]
    RestrictedLegendary,
    #[serde(rename = "Sub-Legendary")]
    SubLegendary,
    #[serde(rename = "Ultra Beast")]
    UltraBeast,
    Paradox,
}

/// `false`, `true`, or `"Past"`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum UnreleasedHidden {
    Bool(bool),
    Past(String),
}

impl Default for UnreleasedHidden {
    fn default() -> Self {
        UnreleasedHidden::Bool(false)
    }
}

impl UnreleasedHidden {
    pub fn is_truthy(&self) -> bool {
        match self {
            UnreleasedHidden::Bool(b) => *b,
            UnreleasedHidden::Past(_) => true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EventInfo {
    pub generation: u8,
    #[serde(default)]
    pub level: Option<u8>,
    /// `true`: always shiny, `1`: sometimes shiny, falsy: never shiny.
    #[serde(default)]
    pub shiny: Option<serde_json::Value>,
    #[serde(default)]
    pub gender: Option<String>,
    #[serde(default)]
    pub nature: Option<String>,
    #[serde(default)]
    pub ivs: Option<std::collections::HashMap<String, u8>>,
    #[serde(default, rename = "perfectIVs")]
    pub perfect_ivs: Option<u8>,
    #[serde(default, rename = "isHidden")]
    pub is_hidden: Option<bool>,
    #[serde(default)]
    pub abilities: Option<Vec<String>>,
    #[serde(default, rename = "maxEggMoves")]
    pub max_egg_moves: Option<u8>,
    #[serde(default)]
    pub moves: Option<Vec<String>>,
    #[serde(default)]
    pub pokeball: Option<String>,
    #[serde(default)]
    pub from: Option<String>,
    /// Gen 1: Japan-only events can't be transferred internationally.
    #[serde(default)]
    pub japan: Option<bool>,
    /// Emerald event eggs allow Pomeg glitched moves.
    #[serde(default, rename = "emeraldEventEgg")]
    pub emerald_event_egg: Option<bool>,
    #[serde(default)]
    pub source: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SpeciesData {
    #[serde(default)]
    pub id: Id,
    pub name: String,
    pub num: i32,

    pub types: Vec<PokemonType>,
    #[serde(rename = "baseStats")]
    pub base_stats: StatsTable,

    /// Slot 0, slot 1, Hidden, Special.
    pub abilities: AbilitySlots,

    #[serde(default)]
    pub heightm: f64,
    #[serde(default)]
    pub weightkg: f64,
    /// Integer multiples of 0.1kg.
    #[serde(default)]
    pub weighthg: f64,
    #[serde(default)]
    pub color: String,
    #[serde(default, rename = "eggGroups")]
    pub egg_groups: Vec<String>,

    /// `None` = genderless.
    #[serde(default, rename = "genderRatio")]
    pub gender_ratio: Option<GenderRatio>,
    /// Overrides gender_ratio. M/F/N for fixed; "" for variable.
    #[serde(default)]
    pub gender: Option<String>,

    #[serde(default)]
    pub prevo: Option<String>,
    #[serde(default)]
    pub evos: Vec<String>,
    #[serde(default, rename = "evoLevel")]
    pub evo_level: Option<u16>,
    #[serde(default, rename = "evoType")]
    pub evo_type: Option<String>,
    #[serde(default, rename = "evoItem")]
    pub evo_item: Option<String>,
    #[serde(default, rename = "evoMove")]
    pub evo_move: Option<String>,
    #[serde(default, rename = "evoCondition")]
    pub evo_condition: Option<String>,
    /// Region required for evolution, e.g. "Alola", "Galar".
    #[serde(default, rename = "evoRegion")]
    pub evo_region: Option<String>,

    /// e.g. "Charizard" for "Charizard-Mega-X".
    #[serde(default, rename = "baseSpecies")]
    pub base_species: Option<String>,
    /// e.g. "Mega-X".
    #[serde(default)]
    pub forme: Option<String>,
    /// e.g. "Altered" for Giratina.
    #[serde(default, rename = "baseForme")]
    pub base_forme: Option<String>,
    #[serde(default, rename = "otherFormes")]
    pub other_formes: Vec<String>,
    #[serde(default, rename = "cosmeticFormes")]
    pub cosmetic_formes: Vec<String>,
    #[serde(default, rename = "formeOrder")]
    pub forme_order: Option<Vec<String>>,
    #[serde(default, rename = "isCosmeticForme")]
    pub is_cosmetic_forme: bool,
    /// ID with a dash between species and forme.
    #[serde(default)]
    pub spriteid: Option<String>,

    /// Trick-Or-Treat / Forest's Curse.
    #[serde(default, rename = "addedType")]
    pub added_type: Option<String>,

    /// Not-fully-evolved. Mega evolution doesn't count.
    #[serde(default)]
    pub nfe: bool,
    #[serde(default, rename = "canHatch")]
    pub can_hatch: bool,

    /// Shedinja.
    #[serde(default, rename = "maxHP")]
    pub max_hp: Option<u16>,
    #[serde(default, rename = "isMega")]
    pub is_mega: bool,
    #[serde(default, rename = "isPrimal")]
    pub is_primal: bool,
    #[serde(default, rename = "cannotDynamax")]
    pub cannot_dynamax: bool,
    #[serde(default, rename = "canGigantamax")]
    pub can_gigantamax: Option<String>,
    #[serde(default, rename = "gmaxUnreleased")]
    pub gmax_unreleased: bool,
    #[serde(default, rename = "requiredTeraType")]
    pub required_tera_type: Option<String>,
    /// Held item needed to maintain this forme.
    #[serde(default, rename = "requiredItem")]
    pub required_item: Option<String>,
    /// e.g. Arceus can hold any Plate or Z-Crystal.
    #[serde(default, rename = "requiredItems")]
    pub required_items: Option<Vec<String>>,
    /// e.g. Dragon Ascent for Mega Rayquaza.
    #[serde(default, rename = "requiredMove")]
    pub required_move: Option<String>,
    #[serde(default, rename = "requiredAbility")]
    pub required_ability: Option<String>,
    /// Forme that exists only during battle.
    #[serde(default, rename = "battleOnly")]
    pub battle_only: Option<StringOrArray>,
    #[serde(default, rename = "changesFrom")]
    pub changes_from: Option<String>,

    #[serde(default)]
    pub tags: Vec<SpeciesTag>,
    #[serde(default, rename = "unreleasedHidden")]
    pub unreleased_hidden: UnreleasedHidden,
    /// Gen 5: hidden ability only obtainable on a male.
    #[serde(default, rename = "maleOnlyHidden")]
    pub male_only_hidden: bool,
    /// Possible mother for a male-only Pokemon.
    #[serde(default)]
    pub mother: Option<String>,

    #[serde(default, rename = "pokemonGoData")]
    pub pokemon_go_data: Option<Vec<String>>,

    #[serde(default)]
    pub tier: Option<String>,
    #[serde(default, rename = "doublesTier")]
    pub doubles_tier: Option<String>,
    #[serde(default, rename = "natDexTier")]
    pub nat_dex_tier: Option<String>,

    #[serde(default)]
    pub gen: u8,
    #[serde(default, rename = "isNonstandard")]
    pub is_nonstandard: Option<Nonstandard>,
}

impl Default for SpeciesData {
    fn default() -> Self {
        SpeciesData {
            id: Id::none(),
            name: String::new(),
            num: 0,
            types: Vec::new(),
            base_stats: StatsTable::default(),
            abilities: AbilitySlots::default(),
            heightm: 0.0,
            weightkg: 0.0,
            weighthg: 0.0,
            color: String::new(),
            egg_groups: Vec::new(),
            gender_ratio: None,
            gender: None,
            prevo: None,
            evos: Vec::new(),
            evo_level: None,
            evo_type: None,
            evo_item: None,
            evo_move: None,
            evo_condition: None,
            evo_region: None,
            base_species: None,
            forme: None,
            base_forme: None,
            other_formes: Vec::new(),
            cosmetic_formes: Vec::new(),
            forme_order: None,
            is_cosmetic_forme: false,
            spriteid: None,
            added_type: None,
            nfe: false,
            can_hatch: false,
            max_hp: None,
            is_mega: false,
            is_primal: false,
            cannot_dynamax: false,
            can_gigantamax: None,
            gmax_unreleased: false,
            required_tera_type: None,
            required_item: None,
            required_items: None,
            required_move: None,
            required_ability: None,
            battle_only: None,
            changes_from: None,
            tags: Vec::new(),
            unreleased_hidden: UnreleasedHidden::default(),
            male_only_hidden: false,
            mother: None,
            pokemon_go_data: None,
            tier: None,
            doubles_tier: None,
            nat_dex_tier: None,
            gen: 0,
            is_nonstandard: None,
        }
    }
}

/// String or array of strings; used for `battleOnly`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum StringOrArray {
    Single(String),
    Array(Vec<String>),
}

impl StringOrArray {
    pub fn as_slice(&self) -> Vec<&str> {
        match self {
            StringOrArray::Single(s) => vec![s.as_str()],
            StringOrArray::Array(v) => v.iter().map(|s| s.as_str()).collect(),
        }
    }

    pub fn first(&self) -> &str {
        match self {
            StringOrArray::Single(s) => s.as_str(),
            StringOrArray::Array(v) => v.first().map(|s| s.as_str()).unwrap_or(""),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AbilitySlots {
    #[serde(rename = "0")]
    pub slot_0: String,
    #[serde(default, rename = "1")]
    pub slot_1: Option<String>,
    #[serde(default, rename = "H")]
    pub hidden: Option<String>,
    /// e.g. for special formes.
    #[serde(default, rename = "S")]
    pub special: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct GenderRatio {
    #[serde(rename = "M")]
    pub male: f64,
    #[serde(rename = "F")]
    pub female: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LearnsetData {
    /// Map of move ID to learn source strings, e.g. `["9M", "8L25"]`.
    #[serde(default)]
    pub learnset: std::collections::HashMap<Id, Vec<String>>,
    #[serde(default, rename = "eventData")]
    pub event_data: Option<Vec<EventInfo>>,
    #[serde(default, rename = "eventOnly")]
    pub event_only: bool,
    #[serde(default)]
    pub encounters: Option<Vec<EventInfo>>,
}

impl SpeciesData {
    pub fn base_species_name(&self) -> &str {
        self.base_species.as_deref().unwrap_or(&self.name)
    }

    pub fn forme_name(&self) -> &str {
        self.forme.as_deref().unwrap_or("")
    }

    pub fn base_forme_name(&self) -> &str {
        self.base_forme.as_deref().unwrap_or("")
    }

    pub fn has_type(&self, t: PokemonType) -> bool {
        self.types.contains(&t)
    }

    pub fn bst(&self) -> u16 {
        self.base_stats.hp
            + self.base_stats.atk
            + self.base_stats.def
            + self.base_stats.spa
            + self.base_stats.spd
            + self.base_stats.spe
    }

    pub fn weighthg_computed(&self) -> f64 {
        self.weightkg * 10.0
    }

    pub fn prevo_name(&self) -> &str {
        self.prevo.as_deref().unwrap_or("")
    }

    /// `changesFrom`, falling back to `baseSpecies`.
    pub fn changes_from_name(&self) -> &str {
        self.changes_from
            .as_deref()
            .unwrap_or_else(|| self.base_species_name())
    }
}
