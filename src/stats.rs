use serde::{Deserialize, Serialize};

use crate::dex::moves::MoveData;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatsTable {
    #[serde(default)]
    pub hp: u16,
    #[serde(default)]
    pub atk: u16,
    #[serde(default)]
    pub def: u16,
    #[serde(default)]
    pub spa: u16,
    #[serde(default)]
    pub spd: u16,
    #[serde(default)]
    pub spe: u16,
}

impl StatsTable {
    pub fn get(&self, stat: StatName) -> u16 {
        match stat {
            StatName::Hp => self.hp,
            StatName::Atk => self.atk,
            StatName::Def => self.def,
            StatName::SpA => self.spa,
            StatName::SpD => self.spd,
            StatName::Spe => self.spe,
        }
    }

    pub fn set(&mut self, stat: StatName, value: u16) {
        match stat {
            StatName::Hp => self.hp = value,
            StatName::Atk => self.atk = value,
            StatName::Def => self.def = value,
            StatName::SpA => self.spa = value,
            StatName::SpD => self.spd = value,
            StatName::Spe => self.spe = value,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatsExceptHPTable {
    #[serde(default)]
    pub atk: u16,
    #[serde(default)]
    pub def: u16,
    #[serde(default)]
    pub spa: u16,
    #[serde(default)]
    pub spd: u16,
    #[serde(default)]
    pub spe: u16,
}

impl StatsExceptHPTable {
    pub fn get(&self, stat: StatName) -> Option<u16> {
        match stat {
            StatName::Hp => None,
            StatName::Atk => Some(self.atk),
            StatName::Def => Some(self.def),
            StatName::SpA => Some(self.spa),
            StatName::SpD => Some(self.spd),
            StatName::Spe => Some(self.spe),
        }
    }

    pub fn set(&mut self, stat: StatName, value: u16) {
        match stat {
            StatName::Hp => {}
            StatName::Atk => self.atk = value,
            StatName::Def => self.def = value,
            StatName::SpA => self.spa = value,
            StatName::SpD => self.spd = value,
            StatName::Spe => self.spe = value,
        }
    }
}

/// EV spread (0-252 per stat, 510 total in standard).
pub type EvTable = StatsTable;

/// IV spread (0-31 per stat).
pub type IvTable = StatsTable;

pub fn default_ivs() -> IvTable {
    StatsTable {
        hp: 31,
        atk: 31,
        def: 31,
        spa: 31,
        spd: 31,
        spe: 31,
    }
}

/// Stat boost stages (-6 to +6).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoostsTable {
    #[serde(default)]
    pub atk: i8,
    #[serde(default)]
    pub def: i8,
    #[serde(default)]
    pub spa: i8,
    #[serde(default)]
    pub spd: i8,
    #[serde(default)]
    pub spe: i8,
    #[serde(default)]
    pub accuracy: i8,
    #[serde(default)]
    pub evasion: i8,
}

impl BoostsTable {
    pub fn get(&self, boost: BoostName) -> i8 {
        match boost {
            BoostName::Atk => self.atk,
            BoostName::Def => self.def,
            BoostName::SpA => self.spa,
            BoostName::SpD => self.spd,
            BoostName::Spe => self.spe,
            BoostName::Accuracy => self.accuracy,
            BoostName::Evasion => self.evasion,
        }
    }

    pub fn set(&mut self, boost: BoostName, value: i8) {
        let value = value.clamp(-6, 6);
        match boost {
            BoostName::Atk => self.atk = value,
            BoostName::Def => self.def = value,
            BoostName::SpA => self.spa = value,
            BoostName::SpD => self.spd = value,
            BoostName::Spe => self.spe = value,
            BoostName::Accuracy => self.accuracy = value,
            BoostName::Evasion => self.evasion = value,
        }
    }

    /// Add boosts (clamped to -6..+6). Returns true if any stat changed.
    pub fn boost_by(&mut self, other: &BoostsTable) -> bool {
        let mut changed = false;
        for &boost_name in BoostName::all() {
            let old = self.get(boost_name);
            let new = (old + other.get(boost_name)).clamp(-6, 6);
            if old != new {
                self.set(boost_name, new);
                changed = true;
            }
        }
        changed
    }

    /// Stats: `(2 + boost) / 2` if positive, `2 / (2 - boost)` if negative.
    /// Accuracy/evasion: `(3 + boost) / 3` if positive, `3 / (3 - boost)` if negative.
    pub fn stat_multiplier(boost: i8, is_accuracy: bool) -> (u32, u32) {
        let base = if is_accuracy { 3u32 } else { 2u32 };
        let boost = boost as i32;
        if boost > 0 {
            (base + boost as u32, base)
        } else if boost < 0 {
            (base, base + (-boost) as u32)
        } else {
            (1, 1)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StatName {
    #[serde(rename = "hp")]
    Hp,
    #[serde(rename = "atk")]
    Atk,
    #[serde(rename = "def")]
    Def,
    #[serde(rename = "spa")]
    SpA,
    #[serde(rename = "spd")]
    SpD,
    #[serde(rename = "spe")]
    Spe,
}

impl StatName {
    pub fn all() -> &'static [StatName] {
        &[
            StatName::Hp,
            StatName::Atk,
            StatName::Def,
            StatName::SpA,
            StatName::SpD,
            StatName::Spe,
        ]
    }

    /// All stats except HP.
    pub fn battle_stats() -> &'static [StatName] {
        &[
            StatName::Atk,
            StatName::Def,
            StatName::SpA,
            StatName::SpD,
            StatName::Spe,
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BoostName {
    Atk,
    Def,
    SpA,
    SpD,
    Spe,
    Accuracy,
    Evasion,
}

impl BoostName {
    pub fn all() -> &'static [BoostName] {
        &[
            BoostName::Atk,
            BoostName::Def,
            BoostName::SpA,
            BoostName::SpD,
            BoostName::Spe,
            BoostName::Accuracy,
            BoostName::Evasion,
        ]
    }
}

/// +/-10% stat growth modifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[derive(Default)]
pub enum Nature {
    Adamant,
    Bashful,
    Bold,
    Brave,
    Calm,
    Careful,
    Docile,
    Gentle,
    #[default]
    Hardy,
    Hasty,
    Impish,
    Jolly,
    Lax,
    Lonely,
    Mild,
    Modest,
    Naive,
    Naughty,
    Quiet,
    Quirky,
    Rash,
    Relaxed,
    Sassy,
    Serious,
    Timid,
}

impl Nature {
    /// The +10% stat, if any.
    pub fn plus(self) -> Option<StatName> {
        match self {
            Nature::Adamant | Nature::Brave | Nature::Lonely | Nature::Naughty => {
                Some(StatName::Atk)
            }
            Nature::Bold | Nature::Impish | Nature::Lax | Nature::Relaxed => Some(StatName::Def),
            Nature::Mild | Nature::Modest | Nature::Quiet | Nature::Rash => Some(StatName::SpA),
            Nature::Calm | Nature::Careful | Nature::Gentle | Nature::Sassy => Some(StatName::SpD),
            Nature::Hasty | Nature::Jolly | Nature::Naive | Nature::Timid => Some(StatName::Spe),
            Nature::Bashful | Nature::Docile | Nature::Hardy | Nature::Quirky | Nature::Serious => {
                None
            }
        }
    }

    /// The -10% stat, if any.
    pub fn minus(self) -> Option<StatName> {
        match self {
            Nature::Bold | Nature::Calm | Nature::Modest | Nature::Timid => Some(StatName::Atk),
            Nature::Gentle | Nature::Hasty | Nature::Lonely | Nature::Mild => Some(StatName::Def),
            Nature::Adamant | Nature::Careful | Nature::Impish | Nature::Jolly => {
                Some(StatName::SpA)
            }
            Nature::Lax | Nature::Naive | Nature::Naughty | Nature::Rash => Some(StatName::SpD),
            Nature::Brave | Nature::Quiet | Nature::Relaxed | Nature::Sassy => Some(StatName::Spe),
            Nature::Bashful | Nature::Docile | Nature::Hardy | Nature::Quirky | Nature::Serious => {
                None
            }
        }
    }
}


/// Champions stat formula. HP = base + EV + 75. Stat = (base + EV + 20) * nature, with 16-bit truncation.
pub fn calc_stat(
    base_stats: &StatsTable,
    evs: &StatsTable,
    stat_name: StatName,
    nature: Nature,
    overflow_stat_mod: bool,
) -> u16 {
    let base = base_stats.get(stat_name) as i64;
    let ev = evs.get(stat_name) as i64;

    if stat_name == StatName::Hp {
        return (base + ev + 75) as u16;
    }

    let mut stat = base + ev + 20;

    if nature.plus() == Some(stat_name) {
        if overflow_stat_mod {
            stat = stat.min(595);
        }
        stat = trunc16(trunc16(stat * 110) / 100);
    } else if nature.minus() == Some(stat_name) {
        if overflow_stat_mod {
            stat = stat.min(728);
        }
        stat = trunc16(trunc16(stat * 90) / 100);
    }

    stat as u16
}

pub fn calc_all_stats(
    base_stats: &StatsTable,
    evs: &StatsTable,
    nature: Nature,
    overflow_stat_mod: bool,
) -> StatsTable {
    StatsTable {
        hp: calc_stat(base_stats, evs, StatName::Hp, nature, overflow_stat_mod),
        atk: calc_stat(base_stats, evs, StatName::Atk, nature, overflow_stat_mod),
        def: calc_stat(base_stats, evs, StatName::Def, nature, overflow_stat_mod),
        spa: calc_stat(base_stats, evs, StatName::SpA, nature, overflow_stat_mod),
        spd: calc_stat(base_stats, evs, StatName::SpD, nature, overflow_stat_mod),
        spe: calc_stat(base_stats, evs, StatName::Spe, nature, overflow_stat_mod),
    }
}

/// Champions PP: `(move.pp / 5 + 1) * 4`, or the raw PP value if `no_pp_boosts`.
pub fn calc_pp(move_data: &MoveData, _pp_ups: u8) -> u32 {
    if move_data.no_pp_boosts {
        move_data.pp
    } else {
        (move_data.pp / 5 + 1) * 4
    }
}

/// Standard Gen 9 formula (VGC/BSS at level 50).
pub fn calc_stat_standard(
    stat: StatName,
    base: u16,
    iv: u16,
    ev: u16,
    level: u16,
    nature: Nature,
) -> u16 {
    let core = (2 * base as u32 + iv as u32 + ev as u32 / 4) * level as u32 / 100;
    if stat == StatName::Hp {
        // Shedinja
        if base == 1 {
            return 1;
        }
        return (core + level as u32 + 10) as u16;
    }

    let mut value = core + 5;
    if nature.plus() == Some(stat) {
        value = value * 110 / 100;
    } else if nature.minus() == Some(stat) {
        value = value * 90 / 100;
    }
    value as u16
}

pub fn calc_stat_vanilla(
    base_stats: &StatsTable,
    evs: &StatsTable,
    ivs: &StatsTable,
    stat_name: StatName,
    nature: Nature,
    level: u8,
) -> u16 {
    calc_stat_standard(
        stat_name,
        base_stats.get(stat_name),
        ivs.get(stat_name),
        evs.get(stat_name),
        level as u16,
        nature,
    )
}

pub fn calc_all_stats_vanilla(
    base_stats: &StatsTable,
    evs: &StatsTable,
    ivs: &StatsTable,
    nature: Nature,
    level: u8,
) -> StatsTable {
    StatsTable {
        hp: calc_stat_vanilla(base_stats, evs, ivs, StatName::Hp, nature, level),
        atk: calc_stat_vanilla(base_stats, evs, ivs, StatName::Atk, nature, level),
        def: calc_stat_vanilla(base_stats, evs, ivs, StatName::Def, nature, level),
        spa: calc_stat_vanilla(base_stats, evs, ivs, StatName::SpA, nature, level),
        spd: calc_stat_vanilla(base_stats, evs, ivs, StatName::SpD, nature, level),
        spe: calc_stat_vanilla(base_stats, evs, ivs, StatName::Spe, nature, level),
    }
}

/// Standard PP: `move.pp * (5 + pp_ups) / 5`, or raw PP if `no_pp_boosts`.
pub fn calc_pp_standard(move_data: &MoveData, pp_ups: u8) -> u32 {
    if move_data.no_pp_boosts {
        move_data.pp
    } else {
        move_data.pp * (5 + pp_ups as u32) / 5
    }
}

pub fn trunc(value: i64, bits: Option<u32>) -> i64 {
    if let Some(bits) = bits {
        let mask = (1i64 << bits) - 1;
        value & mask
    } else {
        value
    }
}

#[inline]
fn trunc16(value: i64) -> i64 {
    value & 0xFFFF
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::Id;

    // -- Nature tests (ported from game mechanics) --

    #[test]
    fn neutral_natures_should_have_no_plus_or_minus() {
        for nature in [
            Nature::Hardy,
            Nature::Docile,
            Nature::Bashful,
            Nature::Quirky,
            Nature::Serious,
        ] {
            assert_eq!(nature.plus(), None, "{:?} should have no plus", nature);
            assert_eq!(nature.minus(), None, "{:?} should have no minus", nature);
        }
    }

    #[test]
    fn natures_should_have_opposite_plus_and_minus() {
        for nature in [
            Nature::Adamant,
            Nature::Bold,
            Nature::Modest,
            Nature::Calm,
            Nature::Jolly,
            Nature::Brave,
            Nature::Relaxed,
            Nature::Quiet,
            Nature::Sassy,
            Nature::Timid,
            Nature::Lonely,
            Nature::Mild,
            Nature::Gentle,
            Nature::Hasty,
            Nature::Naughty,
            Nature::Lax,
            Nature::Rash,
            Nature::Naive,
            Nature::Impish,
            Nature::Careful,
        ] {
            let plus = nature.plus();
            let minus = nature.minus();
            assert!(plus.is_some(), "{:?} should have a plus stat", nature);
            assert!(minus.is_some(), "{:?} should have a minus stat", nature);
            assert_ne!(
                plus, minus,
                "{:?} plus and minus should be different stats",
                nature
            );
        }
    }

    #[test]
    fn adamant_should_boost_atk_lower_spa() {
        assert_eq!(Nature::Adamant.plus(), Some(StatName::Atk));
        assert_eq!(Nature::Adamant.minus(), Some(StatName::SpA));
    }

    #[test]
    fn timid_should_boost_spe_lower_atk() {
        assert_eq!(Nature::Timid.plus(), Some(StatName::Spe));
        assert_eq!(Nature::Timid.minus(), Some(StatName::Atk));
    }

    #[test]
    fn modest_should_boost_spa_lower_atk() {
        assert_eq!(Nature::Modest.plus(), Some(StatName::SpA));
        assert_eq!(Nature::Modest.minus(), Some(StatName::Atk));
    }

    // -- Boost tests (ported from game mechanics) --

    #[test]
    fn boosts_should_clamp_to_6() {
        let mut boosts = BoostsTable::default();
        boosts.set(BoostName::Atk, 5);
        let addition = BoostsTable {
            atk: 3,
            ..Default::default()
        };
        boosts.boost_by(&addition);
        assert_eq!(boosts.atk, 6); // clamped to +6
    }

    #[test]
    fn boosts_should_clamp_to_negative_6() {
        let mut boosts = BoostsTable::default();
        boosts.set(BoostName::Def, -5);
        let addition = BoostsTable {
            def: -3,
            ..Default::default()
        };
        boosts.boost_by(&addition);
        assert_eq!(boosts.def, -6); // clamped to -6
    }

    #[test]
    fn boost_by_should_return_true_when_stats_changed() {
        let mut boosts = BoostsTable::default();
        let addition = BoostsTable {
            atk: 1,
            ..Default::default()
        };
        assert!(boosts.boost_by(&addition));
    }

    #[test]
    fn boost_by_should_return_false_at_max() {
        let mut boosts = BoostsTable::default();
        boosts.set(BoostName::Atk, 6);
        let addition = BoostsTable {
            atk: 1,
            ..Default::default()
        };
        assert!(!boosts.boost_by(&addition));
    }

    #[test]
    fn stat_multiplier_positive_boosts() {
        // +1: 3/2 = 1.5x
        assert_eq!(BoostsTable::stat_multiplier(1, false), (3, 2));
        // +2: 4/2 = 2x
        assert_eq!(BoostsTable::stat_multiplier(2, false), (4, 2));
        // +6: 8/2 = 4x
        assert_eq!(BoostsTable::stat_multiplier(6, false), (8, 2));
    }

    #[test]
    fn stat_multiplier_negative_boosts() {
        // -1: 2/3 = 0.67x
        assert_eq!(BoostsTable::stat_multiplier(-1, false), (2, 3));
        // -2: 2/4 = 0.5x
        assert_eq!(BoostsTable::stat_multiplier(-2, false), (2, 4));
        // -6: 2/8 = 0.25x
        assert_eq!(BoostsTable::stat_multiplier(-6, false), (2, 8));
    }

    #[test]
    fn stat_multiplier_zero_is_neutral() {
        assert_eq!(BoostsTable::stat_multiplier(0, false), (1, 1));
    }

    #[test]
    fn accuracy_multiplier_uses_base_3() {
        // +1 accuracy: 4/3
        assert_eq!(BoostsTable::stat_multiplier(1, true), (4, 3));
        // -1 evasion: 3/4
        assert_eq!(BoostsTable::stat_multiplier(-1, true), (3, 4));
    }

    // -- Standard stat calculation tests --

    #[test]
    fn standard_hp_calc_at_level_50() {
        // Pikachu: base HP 35, 31 IV, 0 EV, level 50
        // (2*35 + 31 + 0) * 50/100 + 50 + 10 = 50 + 50 + 10 = 110
        let result = calc_stat_standard(StatName::Hp, 35, 31, 0, 50, Nature::Hardy);
        assert_eq!(result, 110);
    }

    #[test]
    fn standard_atk_calc_at_level_50() {
        // Pikachu: base Atk 55, 31 IV, 252 EV, level 50, Adamant
        // core = (2*55 + 31 + 63) * 50/100 = 204*50/100 = 102
        // value = 102 + 5 = 107
        // Adamant +Atk: 107 * 110/100 = 117
        let result = calc_stat_standard(StatName::Atk, 55, 31, 252, 50, Nature::Adamant);
        assert_eq!(result, 117);
    }

    #[test]
    fn shedinja_hp_should_always_be_1() {
        let result = calc_stat_standard(StatName::Hp, 1, 31, 252, 50, Nature::Hardy);
        assert_eq!(result, 1);
    }

    // -- StatsTable tests --

    #[test]
    fn stats_table_get_and_set() {
        let mut stats = StatsTable::default();
        stats.set(StatName::Hp, 100);
        stats.set(StatName::Atk, 90);
        assert_eq!(stats.get(StatName::Hp), 100);
        assert_eq!(stats.get(StatName::Atk), 90);
        assert_eq!(stats.get(StatName::Def), 0);
    }

    #[test]
    fn default_ivs_are_all_31() {
        let ivs = default_ivs();
        for &stat in StatName::all() {
            assert_eq!(ivs.get(stat), 31);
        }
    }

    // -- Truncation tests --

    #[test]
    fn trunc_16_bit() {
        assert_eq!(trunc(0x1FFFF, Some(16)), 0xFFFF);
        assert_eq!(trunc(65536, Some(16)), 0);
        assert_eq!(trunc(65535, Some(16)), 65535);
    }

    #[test]
    fn trunc_no_bits_returns_input() {
        assert_eq!(trunc(12345, None), 12345);
        assert_eq!(trunc(-1, None), -1);
    }

    #[test]
    fn champions_hp_calculation() {
        let base = StatsTable {
            hp: 100,
            atk: 100,
            def: 100,
            spa: 100,
            spd: 100,
            spe: 100,
        };

        assert_eq!(
            calc_stat(
                &base,
                &StatsTable::default(),
                StatName::Hp,
                Nature::Hardy,
                false
            ),
            175
        );
    }

    #[test]
    fn champions_stat_with_nature() {
        let base = StatsTable {
            hp: 100,
            atk: 100,
            def: 100,
            spa: 100,
            spd: 100,
            spe: 100,
        };
        let evs = StatsTable::default();

        assert_eq!(
            calc_stat(&base, &evs, StatName::Atk, Nature::Hardy, false),
            120
        );
        assert_eq!(
            calc_stat(&base, &evs, StatName::Atk, Nature::Adamant, false),
            132
        );
        assert_eq!(
            calc_stat(&base, &evs, StatName::Atk, Nature::Modest, false),
            108
        );
    }

    #[test]
    fn champions_pp_calculation() {
        let tackle = MoveData {
            id: Id::new("tackle"),
            name: "Tackle".to_string(),
            pp: 20,
            ..MoveData::default()
        };
        let thunderbolt = MoveData {
            id: Id::new("thunderbolt"),
            name: "Thunderbolt".to_string(),
            pp: 15,
            ..MoveData::default()
        };
        let protect = MoveData {
            id: Id::new("protect"),
            name: "Protect".to_string(),
            pp: 10,
            ..MoveData::default()
        };

        assert_eq!(calc_pp(&tackle, 3), 20);
        assert_eq!(calc_pp(&thunderbolt, 3), 16);
        assert_eq!(calc_pp(&protect, 3), 12);
    }
}
