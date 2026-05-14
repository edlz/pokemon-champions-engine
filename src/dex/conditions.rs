//! Condition data definitions.
//!
//! Covers status conditions, volatile statuses, side conditions, and field
//! conditions (weather, terrain, pseudo-weather). Event handler callbacks
//! are dispatched by the event system, not represented as data fields here.

use serde::{Deserialize, Serialize};

use crate::dex::Dex;
use crate::id::Id;
use crate::types::{EffectType, Nonstandard};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConditionData {
    #[serde(default)]
    pub id: Id,
    #[serde(default)]
    pub name: String,
    /// Prefixed by effect type, e.g. "item: Leftovers".
    #[serde(default)]
    pub fullname: Option<String>,
    #[serde(default, rename = "effectType")]
    pub effect_type: Option<EffectType>,
    /// Non-existent effects are dummies.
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

    /// `None` = permanent.
    #[serde(default)]
    pub duration: Option<u32>,
    /// Persists through Baton Pass.
    #[serde(default, rename = "noCopy")]
    pub no_copy: bool,
    #[serde(default, rename = "affectsFainted")]
    pub affects_fainted: bool,

    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub weather: Option<String>,
    #[serde(default, rename = "sourceEffect")]
    pub source_effect: String,

    /// e.g. Perish Song counts down from 3.
    #[serde(default, rename = "counterMax")]
    pub counter_max: Option<u32>,
    #[serde(default, rename = "effectOrder")]
    pub effect_order: Option<u32>,

    #[serde(default, rename = "onSideResidualOrder")]
    pub on_side_residual_order: Option<i32>,
    #[serde(default, rename = "onSideResidualPriority")]
    pub on_side_residual_priority: Option<i32>,
    #[serde(default, rename = "onSideResidualSubOrder")]
    pub on_side_residual_sub_order: Option<i32>,

    #[serde(default, rename = "onFieldResidualOrder")]
    pub on_field_residual_order: Option<i32>,
    #[serde(default, rename = "onFieldResidualPriority")]
    pub on_field_residual_priority: Option<i32>,
    #[serde(default, rename = "onFieldResidualSubOrder")]
    pub on_field_residual_sub_order: Option<i32>,

    #[serde(default, rename = "onAccuracyPriority")]
    pub on_accuracy_priority: Option<i32>,
    #[serde(default, rename = "onDamagingHitOrder")]
    pub on_damaging_hit_order: Option<i32>,
    #[serde(default, rename = "onAfterMoveSecondaryPriority")]
    pub on_after_move_secondary_priority: Option<i32>,
    #[serde(default, rename = "onAfterMoveSecondarySelfPriority")]
    pub on_after_move_secondary_self_priority: Option<i32>,
    #[serde(default, rename = "onAfterMoveSelfPriority")]
    pub on_after_move_self_priority: Option<i32>,
    #[serde(default, rename = "onAfterSetStatusPriority")]
    pub on_after_set_status_priority: Option<i32>,
    #[serde(default, rename = "onAnyBasePowerPriority")]
    pub on_any_base_power_priority: Option<i32>,
    #[serde(default, rename = "onAnyInvulnerabilityPriority")]
    pub on_any_invulnerability_priority: Option<i32>,
    #[serde(default, rename = "onAnyModifyAccuracyPriority")]
    pub on_any_modify_accuracy_priority: Option<i32>,
    #[serde(default, rename = "onAnyFaintPriority")]
    pub on_any_faint_priority: Option<i32>,
    #[serde(default, rename = "onAnyPrepareHitPriority")]
    pub on_any_prepare_hit_priority: Option<i32>,
    #[serde(default, rename = "onAnySwitchInPriority")]
    pub on_any_switch_in_priority: Option<i32>,
    #[serde(default, rename = "onAnySwitchInSubOrder")]
    pub on_any_switch_in_sub_order: Option<i32>,
    #[serde(default, rename = "onAllyBasePowerPriority")]
    pub on_ally_base_power_priority: Option<i32>,
    #[serde(default, rename = "onAllyModifyAtkPriority")]
    pub on_ally_modify_atk_priority: Option<i32>,
    #[serde(default, rename = "onAllyModifySpAPriority")]
    pub on_ally_modify_spa_priority: Option<i32>,
    #[serde(default, rename = "onAllyModifySpDPriority")]
    pub on_ally_modify_spd_priority: Option<i32>,
    #[serde(default, rename = "onAttractPriority")]
    pub on_attract_priority: Option<i32>,
    #[serde(default, rename = "onBasePowerPriority")]
    pub on_base_power_priority: Option<i32>,
    #[serde(default, rename = "onBeforeMovePriority")]
    pub on_before_move_priority: Option<i32>,
    #[serde(default, rename = "onBeforeSwitchOutPriority")]
    pub on_before_switch_out_priority: Option<i32>,
    #[serde(default, rename = "onChangeBoostPriority")]
    pub on_change_boost_priority: Option<i32>,
    #[serde(default, rename = "onDamagePriority")]
    pub on_damage_priority: Option<i32>,
    #[serde(default, rename = "onDragOutPriority")]
    pub on_drag_out_priority: Option<i32>,
    #[serde(default, rename = "onDisableMovePriority")]
    pub on_disable_move_priority: Option<i32>,
    #[serde(default, rename = "onEffectivenessPriority")]
    pub on_effectiveness_priority: Option<i32>,
    #[serde(default, rename = "onFoeBasePowerPriority")]
    pub on_foe_base_power_priority: Option<i32>,
    #[serde(default, rename = "onFoeBeforeMovePriority")]
    pub on_foe_before_move_priority: Option<i32>,
    #[serde(default, rename = "onFoeModifyDefPriority")]
    pub on_foe_modify_def_priority: Option<i32>,
    #[serde(default, rename = "onFoeModifySpDPriority")]
    pub on_foe_modify_spd_priority: Option<i32>,
    #[serde(default, rename = "onFoeRedirectTargetPriority")]
    pub on_foe_redirect_target_priority: Option<i32>,
    #[serde(default, rename = "onFoeTrapPokemonPriority")]
    pub on_foe_trap_pokemon_priority: Option<i32>,
    #[serde(default, rename = "onFractionalPriorityPriority")]
    pub on_fractional_priority_priority: Option<i32>,
    #[serde(default, rename = "onHitPriority")]
    pub on_hit_priority: Option<i32>,
    #[serde(default, rename = "onInvulnerabilityPriority")]
    pub on_invulnerability_priority: Option<i32>,
    #[serde(default, rename = "onMaybeTrapPokemonPriority")]
    pub on_maybe_trap_pokemon_priority: Option<i32>,
    #[serde(default, rename = "onModifyAccuracyPriority")]
    pub on_modify_accuracy_priority: Option<i32>,
    #[serde(default, rename = "onModifyAtkPriority")]
    pub on_modify_atk_priority: Option<i32>,
    #[serde(default, rename = "onModifyCritRatioPriority")]
    pub on_modify_crit_ratio_priority: Option<i32>,
    #[serde(default, rename = "onModifyDefPriority")]
    pub on_modify_def_priority: Option<i32>,
    #[serde(default, rename = "onModifyMovePriority")]
    pub on_modify_move_priority: Option<i32>,
    #[serde(default, rename = "onModifyPriorityPriority")]
    pub on_modify_priority_priority: Option<i32>,
    #[serde(default, rename = "onModifySpAPriority")]
    pub on_modify_spa_priority: Option<i32>,
    #[serde(default, rename = "onModifySpDPriority")]
    pub on_modify_spd_priority: Option<i32>,
    #[serde(default, rename = "onModifySpePriority")]
    pub on_modify_spe_priority: Option<i32>,
    #[serde(default, rename = "onModifySTABPriority")]
    pub on_modify_stab_priority: Option<i32>,
    #[serde(default, rename = "onModifyTypePriority")]
    pub on_modify_type_priority: Option<i32>,
    #[serde(default, rename = "onModifyWeightPriority")]
    pub on_modify_weight_priority: Option<i32>,
    #[serde(default, rename = "onRedirectTargetPriority")]
    pub on_redirect_target_priority: Option<i32>,
    #[serde(default, rename = "onResidualOrder")]
    pub on_residual_order: Option<i32>,
    #[serde(default, rename = "onResidualPriority")]
    pub on_residual_priority: Option<i32>,
    #[serde(default, rename = "onResidualSubOrder")]
    pub on_residual_sub_order: Option<i32>,
    #[serde(default, rename = "onSourceBasePowerPriority")]
    pub on_source_base_power_priority: Option<i32>,
    #[serde(default, rename = "onSourceInvulnerabilityPriority")]
    pub on_source_invulnerability_priority: Option<i32>,
    #[serde(default, rename = "onSourceModifyAccuracyPriority")]
    pub on_source_modify_accuracy_priority: Option<i32>,
    #[serde(default, rename = "onSourceModifyAtkPriority")]
    pub on_source_modify_atk_priority: Option<i32>,
    #[serde(default, rename = "onSourceModifyDamagePriority")]
    pub on_source_modify_damage_priority: Option<i32>,
    #[serde(default, rename = "onSourceModifySpAPriority")]
    pub on_source_modify_spa_priority: Option<i32>,
    #[serde(default, rename = "onSwitchInPriority")]
    pub on_switch_in_priority: Option<i32>,
    #[serde(default, rename = "onSwitchInSubOrder")]
    pub on_switch_in_sub_order: Option<i32>,
    #[serde(default, rename = "onTrapPokemonPriority")]
    pub on_trap_pokemon_priority: Option<i32>,
    #[serde(default, rename = "onTryBoostPriority")]
    pub on_try_boost_priority: Option<i32>,
    #[serde(default, rename = "onTryEatItemPriority")]
    pub on_try_eat_item_priority: Option<i32>,
    #[serde(default, rename = "onTryHealPriority")]
    pub on_try_heal_priority: Option<i32>,
    #[serde(default, rename = "onTryHitPriority")]
    pub on_try_hit_priority: Option<i32>,
    #[serde(default, rename = "onTryMovePriority")]
    pub on_try_move_priority: Option<i32>,
    #[serde(default, rename = "onTryPrimaryHitPriority")]
    pub on_try_primary_hit_priority: Option<i32>,
    #[serde(default, rename = "onTypePriority")]
    pub on_type_priority: Option<i32>,

    #[serde(default)]
    pub inherit: Option<bool>,
}

fn default_true() -> bool {
    true
}

pub fn register_conditions(dex: &mut Dex) {
    dex.register_condition(ConditionData {
        id: Id::new("par"),
        name: "par".to_string(),
        effect_type: Some(EffectType::Status),
        gen: 9,
        ..Default::default()
    });

    dex.register_condition(ConditionData {
        id: Id::new("slp"),
        name: "slp".to_string(),
        effect_type: Some(EffectType::Status),
        gen: 9,
        ..Default::default()
    });

    dex.register_condition(ConditionData {
        id: Id::new("frz"),
        name: "frz".to_string(),
        effect_type: Some(EffectType::Status),
        duration: Some(FREEZE_START_TIME),
        gen: 9,
        ..Default::default()
    });
}

/// Paralysis: 1/8 chance to be fully paralyzed.
pub const PAR_CHANCE_NUMERATOR: u32 = 1;
pub const PAR_CHANCE_DENOMINATOR: u32 = 8;

/// Sleep: duration sampled from [2, 3, 3].
pub const SLEEP_DURATIONS: &[u32] = &[2, 3, 3];

/// Freeze: 1/4 chance to thaw each turn.
pub const FREEZE_THAW_NUMERATOR: u32 = 1;
pub const FREEZE_THAW_DENOMINATOR: u32 = 4;
pub const FREEZE_START_TIME: u32 = 3;

pub mod weather {
    pub const RAIN_WATER_BOOST: f64 = 1.5;
    pub const RAIN_FIRE_SUPPRESS: f64 = 0.5;
    pub const SUN_FIRE_BOOST: f64 = 1.5;
    pub const SUN_WATER_SUPPRESS: f64 = 0.5;
    pub const SANDSTORM_SPD_BOOST: f64 = 1.5;
    pub const SNOW_DEF_BOOST: f64 = 1.5;
}

impl Default for ConditionData {
    fn default() -> Self {
        Self {
            id: Id::default(),
            name: String::new(),
            fullname: None,
            effect_type: None,
            exists: true,
            num: 0,
            gen: 0,
            short_desc: String::new(),
            desc: String::new(),
            is_nonstandard: None,
            duration: None,
            no_copy: false,
            affects_fainted: false,
            status: None,
            weather: None,
            source_effect: String::new(),
            counter_max: None,
            effect_order: None,
            on_side_residual_order: None,
            on_side_residual_priority: None,
            on_side_residual_sub_order: None,
            on_field_residual_order: None,
            on_field_residual_priority: None,
            on_field_residual_sub_order: None,
            on_accuracy_priority: None,
            on_damaging_hit_order: None,
            on_after_move_secondary_priority: None,
            on_after_move_secondary_self_priority: None,
            on_after_move_self_priority: None,
            on_after_set_status_priority: None,
            on_any_base_power_priority: None,
            on_any_invulnerability_priority: None,
            on_any_modify_accuracy_priority: None,
            on_any_faint_priority: None,
            on_any_prepare_hit_priority: None,
            on_any_switch_in_priority: None,
            on_any_switch_in_sub_order: None,
            on_ally_base_power_priority: None,
            on_ally_modify_atk_priority: None,
            on_ally_modify_spa_priority: None,
            on_ally_modify_spd_priority: None,
            on_attract_priority: None,
            on_base_power_priority: None,
            on_before_move_priority: None,
            on_before_switch_out_priority: None,
            on_change_boost_priority: None,
            on_damage_priority: None,
            on_drag_out_priority: None,
            on_disable_move_priority: None,
            on_effectiveness_priority: None,
            on_foe_base_power_priority: None,
            on_foe_before_move_priority: None,
            on_foe_modify_def_priority: None,
            on_foe_modify_spd_priority: None,
            on_foe_redirect_target_priority: None,
            on_foe_trap_pokemon_priority: None,
            on_fractional_priority_priority: None,
            on_hit_priority: None,
            on_invulnerability_priority: None,
            on_maybe_trap_pokemon_priority: None,
            on_modify_accuracy_priority: None,
            on_modify_atk_priority: None,
            on_modify_crit_ratio_priority: None,
            on_modify_def_priority: None,
            on_modify_move_priority: None,
            on_modify_priority_priority: None,
            on_modify_spa_priority: None,
            on_modify_spd_priority: None,
            on_modify_spe_priority: None,
            on_modify_stab_priority: None,
            on_modify_type_priority: None,
            on_modify_weight_priority: None,
            on_redirect_target_priority: None,
            on_residual_order: None,
            on_residual_priority: None,
            on_residual_sub_order: None,
            on_source_base_power_priority: None,
            on_source_invulnerability_priority: None,
            on_source_modify_accuracy_priority: None,
            on_source_modify_atk_priority: None,
            on_source_modify_damage_priority: None,
            on_source_modify_spa_priority: None,
            on_switch_in_priority: None,
            on_switch_in_sub_order: None,
            on_trap_pokemon_priority: None,
            on_try_boost_priority: None,
            on_try_eat_item_priority: None,
            on_try_heal_priority: None,
            on_try_hit_priority: None,
            on_try_move_priority: None,
            on_try_primary_hit_priority: None,
            on_type_priority: None,
            inherit: None,
        }
    }
}
