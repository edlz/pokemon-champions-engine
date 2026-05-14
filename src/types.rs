use serde::{Deserialize, Serialize};
use smallvec::SmallVec;
use std::fmt;

/// In-battle types attached to a Pokemon. Inline capacity 2 covers nearly all cases (3 is only
/// reachable via Forest's Curse / Trick-or-Treat) and avoids heap allocs when cloning
/// `Instruction::SetTypes` etc.
pub type PokemonTypes = SmallVec<[PokemonType; 2]>;

pub fn pokemon_types_from_slice(types: &[PokemonType]) -> PokemonTypes {
    types.iter().copied().collect()
}

pub fn pokemon_types_to_vec(types: &PokemonTypes) -> Vec<PokemonType> {
    types.iter().copied().collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PokemonType {
    Normal,
    Fire,
    Water,
    Electric,
    Grass,
    Ice,
    Fighting,
    Poison,
    Ground,
    Flying,
    Psychic,
    Bug,
    Rock,
    Ghost,
    Dragon,
    Dark,
    Steel,
    Fairy,
    /// Gen 9 Tera-specific type.
    Stellar,
    /// "???" — typeless damage.
    Unknown,
}

impl PokemonType {
    pub fn all_standard() -> &'static [PokemonType] {
        &[
            PokemonType::Normal,
            PokemonType::Fire,
            PokemonType::Water,
            PokemonType::Electric,
            PokemonType::Grass,
            PokemonType::Ice,
            PokemonType::Fighting,
            PokemonType::Poison,
            PokemonType::Ground,
            PokemonType::Flying,
            PokemonType::Psychic,
            PokemonType::Bug,
            PokemonType::Rock,
            PokemonType::Ghost,
            PokemonType::Dragon,
            PokemonType::Dark,
            PokemonType::Steel,
            PokemonType::Fairy,
        ]
    }
}

impl fmt::Display for PokemonType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            PokemonType::Unknown => "???",
            other => return fmt::Debug::fmt(other, f),
        };
        f.write_str(s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Category {
    Physical,
    Special,
    Status,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[derive(Default)]
pub enum GameType {
    #[default]
    Singles,
    Doubles,
}


impl GameType {
    pub fn active_per_side(self) -> usize {
        match self {
            GameType::Singles => 1,
            GameType::Doubles => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SideId {
    P1,
    P2,
    P3,
    P4,
}

impl SideId {
    pub fn index(self) -> usize {
        match self {
            SideId::P1 => 0,
            SideId::P2 => 1,
            SideId::P3 => 2,
            SideId::P4 => 3,
        }
    }

    pub fn from_index(i: usize) -> Option<Self> {
        match i {
            0 => Some(SideId::P1),
            1 => Some(SideId::P2),
            2 => Some(SideId::P3),
            3 => Some(SideId::P4),
            _ => None,
        }
    }
}

impl fmt::Display for SideId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SideId::P1 => f.write_str("p1"),
            SideId::P2 => f.write_str("p2"),
            SideId::P3 => f.write_str("p3"),
            SideId::P4 => f.write_str("p4"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Gender {
    Male,
    Female,
    Genderless,
}

impl fmt::Display for Gender {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Gender::Male => f.write_str("M"),
            Gender::Female => f.write_str("F"),
            Gender::Genderless => f.write_str("N"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MoveTarget {
    /// One adjacent pokemon.
    #[default]
    #[serde(rename = "normal")]
    Normal,
    #[serde(rename = "self")]
    Self_,
    AdjacentAlly,
    AdjacentFoe,
    AdjacentAllyOrSelf,
    /// All adjacent pokemon (user excluded).
    AllAdjacent,
    AllAdjacentFoes,
    /// All pokemon on the user's side.
    #[serde(rename = "allies")]
    Allies,
    /// The user's entire team (including bench).
    AllyTeam,
    AllySide,
    FoeSide,
    #[serde(rename = "all")]
    All,
    /// Any single pokemon on the field.
    #[serde(rename = "any")]
    Any,
    RandomNormal,
    /// Target determined by the move's script.
    #[serde(rename = "scripted")]
    Scripted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Weather {
    None,
    RainDance,
    SunnyDay,
    Sandstorm,
    Hail,
    Snow,
    PrimordialSea,
    DesolateLand,
    DeltaStream,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Terrain {
    None,
    ElectricTerrain,
    GrassyTerrain,
    MistyTerrain,
    PsychicTerrain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StatusCondition {
    None,
    Brn,
    Frz,
    Par,
    Psn,
    /// Bad poison (toxic).
    Tox,
    Slp,
    Fnt,
}

impl StatusCondition {
    pub fn is_none(self) -> bool {
        self == StatusCondition::None
    }
}

impl fmt::Display for StatusCondition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            StatusCondition::None => "",
            StatusCondition::Brn => "brn",
            StatusCondition::Frz => "frz",
            StatusCondition::Par => "par",
            StatusCondition::Psn => "psn",
            StatusCondition::Tox => "tox",
            StatusCondition::Slp => "slp",
            StatusCondition::Fnt => "fnt",
        };
        f.write_str(s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Nonstandard {
    Past,
    Future,
    Unobtainable,
    CAP,
    LGPE,
    Custom,
    Gigantamax,
    Pokestar,
    Glitch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RequestState {
    TeamPreview,
    Move,
    Switch,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EffectType {
    Condition,
    Pokemon,
    Move,
    Item,
    Ability,
    Format,
    Nature,
    Ruleset,
    Weather,
    Status,
    Terrain,
    Rule,
    ValidatorRule,
    PseudoWeather,
    SideCondition,
    FieldCondition,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SinglesTier {
    AG,
    Uber,
    UberBL,
    OU,
    OUBL,
    UUBL,
    UU,
    RUBL,
    RU,
    NUBL,
    NU,
    NUBL2,
    PUBL,
    PU,
    PUBL2,
    ZUBL,
    ZU,
    NFE,
    LC,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DoublesTier {
    DUber,
    DUberBL,
    DOU,
    DOUBL,
    DBL,
    DUU,
    DUUBL,
    NFE,
    LC,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OtherTier {
    Unreleased,
    Illegal,
    CAP,
    #[serde(rename = "CAP NFE")]
    CapNfe,
    #[serde(rename = "CAP LC")]
    CapLc,
}
