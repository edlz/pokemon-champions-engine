//! Move data definitions.

use std::collections::HashMap;

use serde::{Deserialize, Deserializer, Serialize};

use crate::id::Id;
use crate::stats::{BoostsTable, StatName};
use crate::types::{Category, MoveTarget, Nonstandard, PokemonType};

/// Move flag data uses `{contact: 1, protect: 1}` (integer 1) to represent
/// flag presence; accept both `true`/`false` and `1`/`0`.
fn deserialize_bool_from_int<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    use serde::de;
    struct BoolOrIntVisitor;
    impl<'de> de::Visitor<'de> for BoolOrIntVisitor {
        type Value = bool;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a boolean or integer (0/1)")
        }
        fn visit_bool<E: de::Error>(self, v: bool) -> Result<bool, E> {
            Ok(v)
        }
        fn visit_u64<E: de::Error>(self, v: u64) -> Result<bool, E> {
            Ok(v != 0)
        }
        fn visit_i64<E: de::Error>(self, v: i64) -> Result<bool, E> {
            Ok(v != 0)
        }
    }
    d.deserialize_any(BoolOrIntVisitor)
}

/// Bypass type immunity. Boolean (ignore all) or per-type map
/// (e.g. `{ "Ground": true }` for Thousand Arrows).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum IgnoreImmunity {
    All(bool),
    ByType(HashMap<String, bool>),
}

impl Default for IgnoreImmunity {
    fn default() -> Self {
        IgnoreImmunity::All(false)
    }
}

impl IgnoreImmunity {
    pub fn ignores_immunity_for_type(&self, type_name: &str) -> bool {
        match self {
            IgnoreImmunity::All(v) => *v,
            IgnoreImmunity::ByType(map) => *map.get(type_name).unwrap_or(&false),
        }
    }

    pub fn ignores_any(&self) -> bool {
        match self {
            IgnoreImmunity::All(v) => *v,
            IgnoreImmunity::ByType(map) => map.values().any(|v| *v),
        }
    }
}

/// Boolean or string. Used for `isZ` (bool or Z-crystal ID) and
/// `isMax` (bool or G-Max species).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum BoolOrString {
    Bool(bool),
    Str(String),
}

impl Default for BoolOrString {
    fn default() -> Self {
        BoolOrString::Bool(false)
    }
}

impl BoolOrString {
    pub fn is_truthy(&self) -> bool {
        match self {
            BoolOrString::Bool(v) => *v,
            BoolOrString::Str(s) => !s.is_empty(),
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            BoolOrString::Str(s) => Some(s.as_str()),
            BoolOrString::Bool(_) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub enum MoveAccuracy {
    AlwaysHits(bool),
    /// 1-100.
    Percent(u32),
}

impl Default for MoveAccuracy {
    fn default() -> Self {
        MoveAccuracy::Percent(100)
    }
}

impl<'de> serde::Deserialize<'de> for MoveAccuracy {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        use serde::de;
        struct MoveAccuracyVisitor;
        impl<'de> de::Visitor<'de> for MoveAccuracyVisitor {
            type Value = MoveAccuracy;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a number, boolean, or null")
            }
            fn visit_bool<E: de::Error>(self, v: bool) -> Result<MoveAccuracy, E> {
                Ok(MoveAccuracy::AlwaysHits(v))
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<MoveAccuracy, E> {
                Ok(MoveAccuracy::Percent(v as u32))
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<MoveAccuracy, E> {
                Ok(MoveAccuracy::Percent(v as u32))
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<MoveAccuracy, E> {
                Ok(MoveAccuracy::Percent(v as u32))
            }
            fn visit_unit<E: de::Error>(self) -> Result<MoveAccuracy, E> {
                Ok(MoveAccuracy::AlwaysHits(true))
            }
            fn visit_none<E: de::Error>(self) -> Result<MoveAccuracy, E> {
                Ok(MoveAccuracy::AlwaysHits(true))
            }
        }
        deserializer.deserialize_any(MoveAccuracyVisitor)
    }
}

impl MoveAccuracy {
    pub fn always_hits(&self) -> bool {
        matches!(self, MoveAccuracy::AlwaysHits(true))
    }

    pub fn value(&self) -> u32 {
        match self {
            MoveAccuracy::AlwaysHits(_) => 100,
            MoveAccuracy::Percent(n) => *n,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MultiHit {
    Fixed(u8),
    Range([u8; 2]),
}

/// `Kind` is one of "copyvolatile" or "shedtail".
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SelfSwitch {
    Bool(bool),
    Kind(String),
}

#[derive(Clone, Debug, Serialize)]
pub enum MoveDamage {
    Fixed(u32),
    /// Damage equals the user's level.
    Level,
    /// Move always fails with "But it failed!".
    Fail,
}

impl<'de> serde::Deserialize<'de> for MoveDamage {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        use serde::de;
        struct Visitor;
        impl<'de> de::Visitor<'de> for Visitor {
            type Value = MoveDamage;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a number, 'level', or false")
            }
            fn visit_bool<E: de::Error>(self, v: bool) -> Result<MoveDamage, E> {
                if !v {
                    Ok(MoveDamage::Fail)
                } else {
                    Err(de::Error::custom("unexpected true for damage"))
                }
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<MoveDamage, E> {
                Ok(MoveDamage::Fixed(v as u32))
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<MoveDamage, E> {
                Ok(MoveDamage::Fixed(v as u32))
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<MoveDamage, E> {
                if v == "level" {
                    Ok(MoveDamage::Level)
                } else {
                    Err(de::Error::custom(format!("unexpected string '{}'", v)))
                }
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

#[derive(Clone, Debug, Serialize)]
pub enum SelfDestruct {
    Always,
    IfHit,
    Bool(bool),
}

impl<'de> serde::Deserialize<'de> for SelfDestruct {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        use serde::de;
        struct Visitor;
        impl<'de> de::Visitor<'de> for Visitor {
            type Value = SelfDestruct;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("'always', 'ifHit', or boolean")
            }
            fn visit_bool<E: de::Error>(self, v: bool) -> Result<SelfDestruct, E> {
                Ok(SelfDestruct::Bool(v))
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<SelfDestruct, E> {
                match v {
                    "always" => Ok(SelfDestruct::Always),
                    "ifHit" => Ok(SelfDestruct::IfHit),
                    _ => Err(de::Error::custom(format!("unexpected string '{}'", v))),
                }
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

/// Which pokemon to use for a stat override.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum OverridePokemon {
    #[serde(rename = "target")]
    Target,
    #[serde(rename = "source")]
    Source,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum MultihitType {
    #[serde(rename = "parentalbond")]
    ParentalBond,
}

#[derive(Clone, Debug, Serialize)]
pub enum Ohko {
    /// Fissure, Horn Drill.
    Bool(bool),
    /// Sheer Cold is Ice-type.
    Type(String),
}

impl Default for Ohko {
    fn default() -> Self {
        Ohko::Bool(false)
    }
}

impl<'de> serde::Deserialize<'de> for Ohko {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        use serde::de;
        struct Visitor;
        impl<'de> de::Visitor<'de> for Visitor {
            type Value = Ohko;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("boolean or type string like 'Ice'")
            }
            fn visit_bool<E: de::Error>(self, v: bool) -> Result<Ohko, E> {
                Ok(Ohko::Bool(v))
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Ohko, E> {
                Ok(Ohko::Type(v.to_string()))
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

impl Ohko {
    pub fn is_ohko(&self) -> bool {
        match self {
            Ohko::Bool(v) => *v,
            Ohko::Type(_) => true,
        }
    }
}

/// Effects applied when a move hits. Used as the base for `SecondaryEffect`
/// and for `self` effects on `SecondaryEffect`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HitEffect {
    #[serde(default)]
    pub boosts: Option<BoostsTable>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default, rename = "volatileStatus")]
    pub volatile_status: Option<String>,
    #[serde(default, rename = "sideCondition")]
    pub side_condition: Option<String>,
    #[serde(default, rename = "slotCondition")]
    pub slot_condition: Option<String>,
    #[serde(default, rename = "pseudoWeather")]
    pub pseudo_weather: Option<String>,
    #[serde(default)]
    pub terrain: Option<String>,
    #[serde(default)]
    pub weather: Option<String>,
}

/// Secondary effect applied after a move hits.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SecondaryEffect {
    /// 1-100. `None` = always.
    #[serde(default)]
    pub chance: Option<u32>,
    #[serde(default)]
    pub boosts: Option<BoostsTable>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default, rename = "volatileStatus")]
    pub volatile_status: Option<String>,
    #[serde(default, rename = "sideCondition")]
    pub side_condition: Option<String>,
    #[serde(default, rename = "slotCondition")]
    pub slot_condition: Option<String>,
    #[serde(default, rename = "pseudoWeather")]
    pub pseudo_weather: Option<String>,
    #[serde(default)]
    pub terrain: Option<String>,
    #[serde(default)]
    pub weather: Option<String>,
    /// e.g. Close Combat lowers own stats.
    #[serde(default, rename = "self")]
    pub self_effect: Option<Box<HitEffect>>,
    /// Gen 2: bypasses Substitute on Twineedle, flinches sleeping/frozen targets.
    #[serde(default)]
    pub kingsrock: Option<bool>,
    /// Self-targeted boosts also apply to the user's doubles ally
    /// (Max Knuckle / Max Airstream / Max Ooze / Max Quake / Max Steelspike).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub apply_to_allies_and_self: bool,
    /// Self-effect's `boosts` iterate over `source.foes()` instead of
    /// just the move's primary target — needed for doubles foe-debuff
    /// Max Moves (Max Strike / Flutterby / Phantasm / Wyrmwind / Darkness).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub apply_to_foes: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SelfBoost {
    #[serde(default)]
    pub boosts: Option<BoostsTable>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ZMoveData {
    #[serde(default, rename = "basePower")]
    pub base_power: Option<u32>,
    #[serde(default)]
    pub effect: Option<String>,
    #[serde(default)]
    pub boost: Option<BoostsTable>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MaxMoveData {
    #[serde(default, rename = "basePower")]
    pub base_power: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MoveFlags {
    /// The move plays its animation when used on an ally.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub allyanim: bool,
    /// Ignores a target's substitute.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub bypasssub: bool,
    /// Power is multiplied by 1.5 when used by a Pokemon with Strong Jaw.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub bite: bool,
    /// Has no effect on Pokemon with Bulletproof.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub bullet: bool,
    /// The user cannot select this move after a previous successful use.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub cantusetwice: bool,
    /// Two-turn charging move.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub charge: bool,
    /// Makes physical contact.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub contact: bool,
    /// When used, other Pokemon with Dancer can attempt to execute the same move.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub dance: bool,
    /// Thaws the user if executed successfully while frozen.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub defrost: bool,
    /// Can target a Pokemon positioned anywhere in a Triple Battle.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub distance: bool,
    /// Cannot be selected by Copycat.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub failcopycat: bool,
    /// Encore fails if target used this move.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub failencore: bool,
    /// Cannot be repeated by Instruct.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub failinstruct: bool,
    /// Cannot be selected by Me First.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub failmefirst: bool,
    /// Cannot be copied by Mimic.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub failmimic: bool,
    /// Targets a slot, and in 2 turns damages that slot.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub futuremove: bool,
    /// Prevented from being executed or selected during Gravity's effect.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub gravity: bool,
    /// Prevented from being executed or selected during Heal Block's effect.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub heal: bool,
    /// Can be selected by Metronome.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub metronome: bool,
    /// Deals double damage if the target is minimized.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub minimize: bool,
    /// Can be copied by Mirror Move.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub mirror: bool,
    /// Additional PP is deducted due to Pressure when it ordinarily would not.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub mustpressure: bool,
    /// Cannot be selected by Assist.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub noassist: bool,
    /// Prevented from being executed or selected in a Sky Battle.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub nonsky: bool,
    /// Cannot be made to hit twice via Parental Bond.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub noparentalbond: bool,
    /// Cannot be copied by Sketch.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub nosketch: bool,
    /// Cannot be selected by Sleep Talk.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub nosleeptalk: bool,
    /// Gems will not activate. Cannot be redirected by Storm Drain / Lightning Rod.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub pledgecombo: bool,
    /// Has no effect on Grass types, Overcoat, or Safety Goggles holders.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub powder: bool,
    /// Blocked by Detect, Protect, Spiky Shield, and if not Status, King's Shield.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub protect: bool,
    /// Power is multiplied by 1.5 when used by a Pokemon with Mega Launcher.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub pulse: bool,
    /// Power is multiplied by 1.2 when used by a Pokemon with Iron Fist.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub punch: bool,
    /// If this move is successful, the user must recharge next turn.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub recharge: bool,
    /// Bounced back by Magic Coat or Magic Bounce.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub reflectable: bool,
    /// Power is multiplied by 1.5 when used by a Pokemon with Sharpness.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub slicing: bool,
    /// Can be stolen by Snatch.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub snatch: bool,
    /// Has no effect on Pokemon with Soundproof.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub sound: bool,
    /// Activates Wind Power and Wind Rider Abilities.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub wind: bool,

    /// Runtime: King's Rock / Razor Fang flinch chance applies.
    #[serde(default, deserialize_with = "deserialize_bool_from_int")]
    pub flinch_chance: bool,
}

/// Per-target hit data tracked during move execution.
#[derive(Clone, Debug, Default)]
pub struct MoveHitData {
    pub crit: bool,
    pub type_mod: f64,
    /// Z-Move broke through protection (0.25x damage).
    pub bypass_protect: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MoveData {
    #[serde(default)]
    pub id: Id,
    pub name: String,
    #[serde(default)]
    pub num: i32,

    /// 0 for status moves; variable for some.
    #[serde(default, rename = "basePower")]
    pub base_power: u32,
    #[serde(default)]
    pub accuracy: MoveAccuracy,
    #[serde(default)]
    pub pp: u32,
    pub category: Category,
    #[serde(rename = "type")]
    pub move_type: PokemonType,
    /// -7 to +5.
    #[serde(default)]
    pub priority: i8,

    #[serde(default)]
    pub target: MoveTarget,
    #[serde(default)]
    pub flags: MoveFlags,

    /// Real move name (Hidden Power variants).
    #[serde(default, rename = "realMove")]
    pub real_move: Option<String>,

    /// Fixed damage: number, "level", or false.
    #[serde(default)]
    pub damage: Option<MoveDamage>,
    /// Damage callback marker; currently "level" for Night Shade / Seismic Toss.
    #[serde(default, rename = "damageCallback")]
    pub damage_callback: Option<String>,
    /// Cool, Beautiful, etc.
    #[serde(default, rename = "contestType")]
    pub contest_type: Option<String>,
    #[serde(default, rename = "noPPBoosts")]
    pub no_pp_boosts: bool,

    #[serde(default)]
    pub boosts: Option<BoostsTable>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default, rename = "volatileStatus")]
    pub volatile_status: Option<String>,
    #[serde(default, rename = "sideCondition")]
    pub side_condition: Option<String>,
    #[serde(default, rename = "slotCondition")]
    pub slot_condition: Option<String>,
    #[serde(default, rename = "pseudoWeather")]
    pub pseudo_weather: Option<String>,
    #[serde(default)]
    pub terrain: Option<String>,
    #[serde(default)]
    pub weather: Option<String>,

    /// Z-Crystal ID that calls the move, or `true` for Z-Powered status moves.
    #[serde(default, rename = "isZ")]
    pub is_z: BoolOrString,
    #[serde(default, rename = "zMove")]
    pub z_move: Option<ZMoveData>,
    /// `true` for Max moves; string = Gigantamax species name.
    #[serde(default, rename = "isMax")]
    pub is_max: BoolOrString,
    #[serde(default, rename = "maxMove")]
    pub max_move: Option<MaxMoveData>,
    /// Base move id this Max/Z move was derived from. Copycat / Mirror
    /// Move / Sleep Talk copy the base (the move actually in the user's
    /// moveset), not the derived Max/Z move; `pokemon.lastMove` /
    /// `battle.lastMove` likewise reflect the base.
    #[serde(skip)]
    pub derived_from_base: Option<Id>,

    #[serde(default)]
    pub ohko: Ohko,
    #[serde(default, rename = "thawsTarget")]
    pub thaws_target: bool,
    /// `[numerator, denominator]`.
    #[serde(default)]
    pub heal: Option<[u32; 2]>,
    #[serde(default, rename = "forceSwitch")]
    pub force_switch: bool,
    #[serde(default, rename = "selfSwitch")]
    pub self_switch: Option<SelfSwitch>,
    /// e.g. Belly Drum.
    #[serde(default, rename = "selfBoost")]
    pub self_boost: Option<SelfBoost>,
    #[serde(default)]
    pub selfdestruct: Option<SelfDestruct>,
    #[serde(default, rename = "breaksProtect")]
    pub breaks_protect: bool,
    /// `[numerator, denominator]`.
    #[serde(default)]
    pub recoil: Option<[u32; 2]>,
    /// `[numerator, denominator]`. e.g. `[1, 2]` = drain 50%.
    #[serde(default)]
    pub drain: Option<[u32; 2]>,
    /// Mind Blown-style recoil: 50% of max HP, not damage-based.
    #[serde(default, rename = "mindBlownRecoil")]
    pub mind_blown_recoil: bool,
    /// e.g. Spectral Thief.
    #[serde(default, rename = "stealsBoosts")]
    pub steals_boosts: bool,
    #[serde(default, rename = "struggleRecoil")]
    pub struggle_recoil: bool,

    #[serde(default)]
    pub secondary: Option<SecondaryEffect>,
    /// e.g. Fire Fang: burn + flinch.
    #[serde(default)]
    pub secondaries: Option<Vec<SecondaryEffect>>,
    #[serde(default, rename = "self")]
    pub self_effect: Option<SecondaryEffect>,
    /// Sheer Force boosts BP without suppressing secondary effects.
    #[serde(default, rename = "hasSheerForceBoost")]
    pub has_sheer_force_boost: bool,

    #[serde(default, rename = "alwaysHit")]
    pub always_hit: bool,
    /// Base move type as specified by the games; may differ from `move_type`.
    #[serde(default, rename = "baseMoveType")]
    pub base_move_type: Option<String>,
    #[serde(default, rename = "basePowerModifier")]
    pub base_power_modifier: Option<f64>,
    #[serde(default, rename = "critModifier")]
    pub crit_modifier: Option<f64>,
    #[serde(default, rename = "critRatio")]
    pub crit_ratio: Option<u8>,
    /// Pokemon supplying the attack stat. Ability/Item modifiers still
    /// come from the real attacker.
    #[serde(default, rename = "overrideOffensivePokemon")]
    pub override_offensive_pokemon: Option<OverridePokemon>,
    #[serde(default, rename = "overrideOffensiveStat")]
    pub override_offensive_stat: Option<StatName>,
    /// Pokemon supplying the defense stat. Ability/Item modifiers still
    /// come from the real defender.
    #[serde(default, rename = "overrideDefensivePokemon")]
    pub override_defensive_pokemon: Option<OverridePokemon>,
    #[serde(default, rename = "overrideDefensiveStat")]
    pub override_defensive_stat: Option<StatName>,
    #[serde(default, rename = "forceSTAB")]
    pub force_stab: bool,
    #[serde(default, rename = "ignoreAbility")]
    pub ignore_ability: bool,
    #[serde(default, rename = "ignoreAccuracy")]
    pub ignore_accuracy: bool,
    #[serde(default, rename = "ignoreDefensive")]
    pub ignore_defensive: bool,
    #[serde(default, rename = "ignoreEvasion")]
    pub ignore_evasion: bool,
    #[serde(default, rename = "ignoreImmunity")]
    pub ignore_immunity: IgnoreImmunity,
    #[serde(default, rename = "ignoreNegativeOffensive")]
    pub ignore_negative_offensive: bool,
    #[serde(default, rename = "ignoreOffensive")]
    pub ignore_offensive: bool,
    #[serde(default, rename = "ignorePositiveDefensive")]
    pub ignore_positive_defensive: bool,
    #[serde(default, rename = "ignorePositiveEvasion")]
    pub ignore_positive_evasion: bool,
    /// Each hit has independent accuracy checks (Triple Kick).
    #[serde(default)]
    pub multiaccuracy: bool,
    /// Fixed count or `[min, max]` range.
    #[serde(default)]
    pub multihit: Option<MultiHit>,
    #[serde(default, rename = "multihitType")]
    pub multihit_type: Option<MultihitType>,
    /// Skip the 0.85-1.00 random multiplier.
    #[serde(default, rename = "noDamageVariance")]
    pub no_damage_variance: bool,
    /// Move target used if the user is not a Ghost type (Curse).
    #[serde(default, rename = "nonGhostTarget")]
    pub non_ghost_target: Option<MoveTarget>,
    #[serde(default, rename = "spreadModifier")]
    pub spread_modifier: Option<f64>,
    /// Usable while asleep (Sleep Talk, Snore).
    #[serde(default, rename = "sleepUsable")]
    pub sleep_usable: bool,
    /// Changes target if current target is unavailable (Dragon Darts).
    #[serde(default, rename = "smartTarget")]
    pub smart_target: bool,
    /// Tracks the original target through switches (Stalwart, Snipe Shot).
    #[serde(default, rename = "tracksTarget")]
    pub tracks_target: bool,
    #[serde(default, rename = "willCrit")]
    pub will_crit: bool,
    /// Calls another move (Metronome, Sleep Talk).
    #[serde(default, rename = "callsMove")]
    pub calls_move: bool,

    /// Crash damage on miss (High Jump Kick).
    #[serde(default, rename = "hasCrashDamage")]
    pub has_crash_damage: bool,
    /// The confusion self-hit "move".
    #[serde(default, rename = "isConfusionSelfHit")]
    pub is_confusion_self_hit: bool,
    /// Protect, Detect.
    #[serde(default, rename = "stallingMove")]
    pub stalling_move: bool,
    /// Base move ID for moves that transform (Max moves).
    #[serde(default, rename = "baseMove")]
    pub base_move: Option<String>,

    /// Bypasses Substitute, screens, etc.
    #[serde(default)]
    pub infiltrates: bool,
    #[serde(default, rename = "noMetronome")]
    pub no_metronome: Vec<String>,

    #[serde(default)]
    pub gen: u8,
    #[serde(default, rename = "isNonstandard")]
    pub is_nonstandard: Option<Nonstandard>,
}

impl Default for MoveData {
    fn default() -> Self {
        MoveData {
            id: Id::none(),
            name: String::new(),
            num: 0,
            base_power: 0,
            accuracy: MoveAccuracy::default(),
            pp: 0,
            category: Category::Status,
            move_type: PokemonType::Normal,
            priority: 0,
            target: MoveTarget::default(),
            flags: MoveFlags::default(),
            real_move: None,
            damage: None,
            damage_callback: None,
            contest_type: None,
            no_pp_boosts: false,
            boosts: None,
            status: None,
            volatile_status: None,
            side_condition: None,
            slot_condition: None,
            pseudo_weather: None,
            terrain: None,
            weather: None,
            is_z: BoolOrString::default(),
            z_move: None,
            is_max: BoolOrString::default(),
            max_move: None,
            derived_from_base: None,
            ohko: Ohko::default(),
            thaws_target: false,
            heal: None,
            force_switch: false,
            self_switch: None,
            self_boost: None,
            selfdestruct: None,
            breaks_protect: false,
            recoil: None,
            drain: None,
            mind_blown_recoil: false,
            steals_boosts: false,
            struggle_recoil: false,
            secondary: None,
            secondaries: None,
            self_effect: None,
            has_sheer_force_boost: false,
            always_hit: false,
            base_move_type: None,
            base_power_modifier: None,
            crit_modifier: None,
            crit_ratio: None,
            override_offensive_pokemon: None,
            override_offensive_stat: None,
            override_defensive_pokemon: None,
            override_defensive_stat: None,
            force_stab: false,
            ignore_ability: false,
            ignore_accuracy: false,
            ignore_defensive: false,
            ignore_evasion: false,
            ignore_immunity: IgnoreImmunity::default(),
            ignore_negative_offensive: false,
            ignore_offensive: false,
            ignore_positive_defensive: false,
            ignore_positive_evasion: false,
            multiaccuracy: false,
            multihit: None,
            multihit_type: None,
            no_damage_variance: false,
            non_ghost_target: None,
            spread_modifier: None,
            sleep_usable: false,
            smart_target: false,
            tracks_target: false,
            will_crit: false,
            calls_move: false,
            has_crash_damage: false,
            is_confusion_self_hit: false,
            stalling_move: false,
            base_move: None,
            infiltrates: false,
            no_metronome: Vec::new(),
            gen: 0,
            is_nonstandard: None,
        }
    }
}

/// A `MoveData` snapshot with additional runtime fields (hit count,
/// crit flag, etc.) tracked during execution.
#[derive(Clone, Debug)]
pub struct ActiveMove {
    pub data: MoveData,

    /// 1-indexed.
    pub hit: u32,
    pub total_hits: u32,
    pub crit: bool,
    pub move_hit_data: Vec<MoveHitData>,

    pub weather: Option<String>,
    pub status: Option<String>,
    pub ability: Option<String>,
    pub allies: Option<Vec<usize>>,
    pub aura_booster: Option<usize>,
    pub caused_crash_damage: bool,
    pub force_status: Option<String>,
    pub has_aura_break: bool,
    /// Bounced via Magic Bounce/Coat.
    pub has_bounced: bool,
    /// Sheer Force removed secondaries (for the BP boost).
    pub has_sheer_force: bool,
    /// Called by Dancer; prevents infinite Dancer recursion.
    pub is_external: bool,
    pub last_hit: bool,
    pub magnitude: Option<u32>,
    pub prankster_boosted: bool,
    pub self_dropped: bool,
    /// `selfBoost` was already applied (once per move, not per target).
    pub self_boosted: bool,
    pub self_switch: Option<SelfSwitch>,
    pub spread_hit: bool,
    pub status_roll: Option<String>,
    /// STAB was boosted by Stellar tera.
    pub stellar_boosted: bool,
    pub total_damage: Option<u32>,
    pub total_damage_failed: bool,
    pub type_changed_by: Option<String>,
    pub will_change_forme: bool,
    /// Bypasses Substitute, screens, etc.
    pub infiltrates: bool,

    pub ruined_atk: Option<usize>,
    pub ruined_def: Option<usize>,
    pub ruined_spa: Option<usize>,
    pub ruined_spd: Option<usize>,

    pub is_z_or_max_powered: bool,

    pub hit_targets: Vec<usize>,

    /// e.g. Instruct.
    pub source_effect: Option<String>,
    pub effective_base_power: Option<u32>,
}

impl ActiveMove {
    pub fn from_data(data: MoveData) -> Self {
        ActiveMove {
            data,
            hit: 1,
            total_hits: 1,
            crit: false,
            move_hit_data: Vec::new(),
            weather: None,
            status: None,
            ability: None,
            allies: None,
            aura_booster: None,
            caused_crash_damage: false,
            force_status: None,
            has_aura_break: false,
            has_bounced: false,
            has_sheer_force: false,
            is_external: false,
            last_hit: false,
            magnitude: None,
            prankster_boosted: false,
            self_dropped: false,
            self_boosted: false,
            self_switch: None,
            spread_hit: false,
            status_roll: None,
            stellar_boosted: false,
            total_damage: None,
            total_damage_failed: false,
            type_changed_by: None,
            will_change_forme: false,
            infiltrates: false,
            ruined_atk: None,
            ruined_def: None,
            ruined_spa: None,
            ruined_spd: None,
            is_z_or_max_powered: false,
            hit_targets: Vec::new(),
            source_effect: None,
            effective_base_power: None,
        }
    }
}
