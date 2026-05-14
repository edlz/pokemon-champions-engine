//! Ability data definitions.

use serde::{Deserialize, Serialize};

use crate::id::Id;
use crate::types::Nonstandard;

use super::conditions::ConditionData;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AbilityData {
    #[serde(default)]
    pub id: Id,
    pub name: String,
    /// e.g. "ability: Intimidate".
    #[serde(default, rename = "fullname")]
    pub fullname: String,
    #[serde(default, rename = "effectType")]
    pub effect_type: String,
    /// False for dummy/placeholder effects.
    #[serde(default = "default_true")]
    pub exists: bool,
    #[serde(default)]
    pub num: i32,
    #[serde(default)]
    pub gen: u8,
    #[serde(default, rename = "shortDesc")]
    pub short_desc: String,
    #[serde(default)]
    pub desc: String,
    #[serde(default, rename = "isNonstandard")]
    pub is_nonstandard: Option<Nonstandard>,
    #[serde(default)]
    pub duration: Option<u16>,
    /// Ignored by Baton Pass.
    #[serde(default, rename = "noCopy")]
    pub no_copy: bool,
    #[serde(default, rename = "affectsFainted")]
    pub affects_fainted: bool,
    #[serde(default)]
    pub status: Option<Id>,
    #[serde(default)]
    pub weather: Option<Id>,
    #[serde(default, rename = "sourceEffect")]
    pub source_effect: String,

    /// Competitive rating (-1 Detrimental to +5 Essential).
    #[serde(default)]
    pub rating: f32,

    #[serde(default, rename = "suppressWeather")]
    pub suppress_weather: bool,

    #[serde(default)]
    pub flags: AbilityFlags,

    /// Inline condition data (Flash Fire, Slow Start, etc.).
    #[serde(default)]
    pub condition: Option<ConditionData>,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AbilityFlags {
    /// Suppressible by Mold Breaker and related effects.
    #[serde(default)]
    pub breakable: bool,
    /// Not suppressible by Gastro Acid or Neutralizing Gas.
    #[serde(default)]
    pub cantsuppress: bool,
    /// Role Play fails if target has this Ability.
    #[serde(default)]
    pub failroleplay: bool,
    /// Skill Swap fails if either user or target has this Ability.
    #[serde(default)]
    pub failskillswap: bool,
    /// Entrainment fails if user has this Ability.
    #[serde(default)]
    pub noentrain: bool,
    /// Receiver and Power of Alchemy will not activate when an ally faints with this Ability.
    #[serde(default)]
    pub noreceiver: bool,
    /// Trace cannot copy this Ability.
    #[serde(default)]
    pub notrace: bool,
    /// Disabled when the user is Transformed.
    #[serde(default)]
    pub notransform: bool,
}
