use super::{BranchConfig, DamageBranchMode};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamageOutcome {
    pub amount: u32,
    pub probability: f32,
    pub was_crit: bool,
}

/// Mean of the 16 uniform damage rolls in [0.85, 1.00], scaled by 1000.
const ROLL_AVG: u32 = 925;

pub(crate) fn avg_damage(max: u32) -> u32 {
    (max as u64 * ROLL_AVG as u64 / 1000) as u32
}

/// Returns `(survive_avg, kill_count)` across the 16 uniform rolls.
pub(crate) fn partition_rolls(max: u32, hp: u32) -> (u32, u32) {
    let mut survive_sum = 0u64;
    let mut survive_count = 0u32;
    let mut kill_count = 0u32;
    for roll in 85..=100u32 {
        let dmg = (max as u64 * roll as u64 / 100) as u32;
        if dmg < hp {
            survive_sum += dmg as u64;
            survive_count += 1;
        } else {
            kill_count += 1;
        }
    }
    let survive_avg = if survive_count == 0 {
        0
    } else {
        (survive_sum / survive_count as u64) as u32
    };
    (survive_avg, kill_count)
}

/// Compressed branching:
/// - `min < hp <= max` → KO + survive branches (crit folded into P(KO)).
/// - `max < hp` → crit-vs-non-crit branch.
/// - `min >= hp` → single guaranteed-KO branch.
pub fn generate_damage_outcomes(
    max: u32,
    max_crit: u32,
    defender_hp: u32,
    crit_rate: f32,
    config: &BranchConfig,
) -> Vec<DamageOutcome> {
    match config.damage {
        DamageBranchMode::Compressed => compressed_outcomes(
            max,
            max_crit,
            defender_hp,
            crit_rate,
            config.force_max_damage,
        ),
        DamageBranchMode::Bucketed => {
            // force_max_damage pins every roll to 100%, incompatible with
            // bucket variance — fall through to the single-roll path.
            if config.force_max_damage {
                compressed_outcomes(max, max_crit, defender_hp, crit_rate, true)
            } else {
                bucketed_outcomes(max, max_crit, defender_hp, crit_rate)
            }
        }
        DamageBranchMode::Full => {
            if config.force_max_damage {
                compressed_outcomes(max, max_crit, defender_hp, crit_rate, true)
            } else {
                full_outcomes(max, max_crit, defender_hp, crit_rate)
            }
        }
    }
}

/// 16-roll enumeration. Identical (amount, was_crit) survive rolls are merged
/// and KO rolls collapse to one branch at `hp`.
pub(crate) fn full_outcomes(
    max: u32,
    max_crit: u32,
    hp: u32,
    crit_rate: f32,
) -> Vec<DamageOutcome> {
    const TOTAL_WEIGHT: f32 = 16.0;
    let crit_is_forced = crit_rate >= 1.0;

    let min = (max as u64 * 85 / 100) as u32;
    if min >= hp {
        return vec![DamageOutcome {
            amount: avg_damage(max).max(1),
            probability: 1.0,
            was_crit: crit_is_forced,
        }];
    }

    let p_normal = 1.0 - crit_rate;
    let mut out: Vec<DamageOutcome> = Vec::with_capacity(17);

    if crit_rate > 0.0 {
        let crit_amount = if max_crit >= hp {
            hp
        } else {
            avg_damage(max_crit)
        };
        out.push(DamageOutcome {
            amount: crit_amount.max(1),
            probability: crit_rate,
            was_crit: true,
        });
    }

    if p_normal > 0.0 {
        let mut ko_count = 0u32;
        for roll in 85..=100u32 {
            let dmg = (max as u64 * roll as u64 / 100) as u32;
            if dmg >= hp {
                ko_count += 1;
            }
        }
        if ko_count > 0 {
            out.push(DamageOutcome {
                amount: hp.max(1),
                probability: p_normal * (ko_count as f32 / TOTAL_WEIGHT),
                was_crit: crit_is_forced,
            });
        }
        let mut survive: Vec<(u32, u32)> = Vec::with_capacity(16);
        for roll in 85..=100u32 {
            let dmg = (max as u64 * roll as u64 / 100) as u32;
            if dmg >= hp || dmg == 0 {
                continue;
            }
            if let Some(last) = survive.last_mut() {
                if last.0 == dmg {
                    last.1 += 1;
                    continue;
                }
            }
            survive.push((dmg, 1));
        }
        for (amount, weight) in survive {
            out.push(DamageOutcome {
                amount: amount.max(1),
                probability: p_normal * (weight as f32 / TOTAL_WEIGHT),
                was_crit: false,
            });
        }
    }

    out
}

fn bucket_average(max: u32, lo: u32, hi: u32) -> u32 {
    debug_assert!(85 <= lo && lo <= hi && hi <= 100);
    let mut sum = 0u64;
    let count = (hi - lo + 1) as u64;
    for roll in lo..=hi {
        sum += max as u64 * roll as u64 / 100;
    }
    (sum / count) as u32
}

pub(crate) fn bucketed_outcomes(
    max: u32,
    max_crit: u32,
    hp: u32,
    crit_rate: f32,
) -> Vec<DamageOutcome> {
    // 4/8/4 split keeps tail-vs-typical contrast visible without exploding fanout.
    let buckets = [
        (bucket_average(max, 85, 88), 4u32),
        (bucket_average(max, 89, 96), 8u32),
        (bucket_average(max, 97, 100), 4u32),
    ];
    const TOTAL_WEIGHT: f32 = 16.0;
    let crit_is_forced = crit_rate >= 1.0;

    if buckets[0].0 >= hp {
        return vec![DamageOutcome {
            amount: avg_damage(max).max(1),
            probability: 1.0,
            was_crit: crit_is_forced,
        }];
    }

    let p_normal = 1.0 - crit_rate;
    let mut out: Vec<DamageOutcome> = Vec::with_capacity(4);

    if crit_rate > 0.0 {
        let crit_amount = if max_crit >= hp {
            hp
        } else {
            avg_damage(max_crit)
        };
        out.push(DamageOutcome {
            amount: crit_amount.max(1),
            probability: crit_rate,
            was_crit: true,
        });
    }

    // KO-eligible non-crit buckets fold into one branch clamped to hp.
    if p_normal > 0.0 {
        let mut ko_weight = 0u32;
        for &(amount, weight) in &buckets {
            if amount >= hp {
                ko_weight += weight;
            }
        }
        if ko_weight > 0 {
            out.push(DamageOutcome {
                amount: hp.max(1),
                probability: p_normal * (ko_weight as f32 / TOTAL_WEIGHT),
                was_crit: crit_is_forced,
            });
        }
        for &(amount, weight) in &buckets {
            if amount >= hp || weight == 0 || amount == 0 {
                continue;
            }
            out.push(DamageOutcome {
                amount: amount.max(1),
                probability: p_normal * (weight as f32 / TOTAL_WEIGHT),
                was_crit: false,
            });
        }
    }

    out
}

pub(crate) fn compressed_outcomes(
    max: u32,
    max_crit: u32,
    hp: u32,
    crit_rate: f32,
    force_max: bool,
) -> Vec<DamageOutcome> {
    let min = (max as u64 * 85 / 100) as u32;
    let pick = |m: u32| if force_max { m } else { avg_damage(m) };
    let crit_is_forced = crit_rate >= 1.0;

    if min >= hp {
        return vec![DamageOutcome {
            amount: pick(max).max(1),
            probability: 1.0,
            was_crit: crit_is_forced,
        }];
    }

    if max >= hp && min < hp {
        let (survive_avg, kill_rolls) = partition_rolls(max, hp);
        let survive_amount = if force_max {
            max.min(hp - 1)
        } else {
            survive_avg
        };
        let p_ko = (1.0 - crit_rate) * (kill_rolls as f32 / 16.0) + crit_rate;
        let p_survive = 1.0 - p_ko;
        let mut out = Vec::with_capacity(2);
        if p_ko > 0.0 {
            out.push(DamageOutcome {
                amount: hp.max(1),
                probability: p_ko,
                was_crit: crit_is_forced,
            });
        }
        if p_survive > 0.0 && survive_amount > 0 {
            out.push(DamageOutcome {
                amount: survive_amount.max(1),
                probability: p_survive,
                was_crit: false,
            });
        }
        return out;
    }

    let non_crit_dmg = pick(max).max(1);
    let crit_dmg = pick(max_crit).max(1);
    let mut out = Vec::with_capacity(2);
    if (1.0 - crit_rate) > 0.0 {
        out.push(DamageOutcome {
            amount: non_crit_dmg,
            probability: 1.0 - crit_rate,
            was_crit: false,
        });
    }
    if crit_rate > 0.0 {
        out.push(DamageOutcome {
            amount: crit_dmg,
            probability: crit_rate,
            was_crit: true,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> BranchConfig {
        BranchConfig::bucketed()
    }

    #[test]
    fn bucketed_no_ko_zero_crit_returns_three_buckets_summing_to_one() {
        // max=100, max_crit=irrelevant (crit_rate=0), hp=200 (no KO).
        let out = generate_damage_outcomes(100, 150, 200, 0.0, &cfg());
        assert_eq!(out.len(), 3, "expected 3 buckets, got {out:?}");
        let total: f32 = out.iter().map(|o| o.probability).sum();
        assert!((total - 1.0).abs() < 1e-5, "total prob {total}");
        // Bucket weights: 4/16, 8/16, 4/16 = 0.25, 0.5, 0.25.
        // Order: lowest amount first because lo bucket pushed first.
        let weights: Vec<f32> = out.iter().map(|o| o.probability).collect();
        let amounts: Vec<u32> = out.iter().map(|o| o.amount).collect();
        let mut sorted = amounts.clone();
        sorted.sort();
        assert_eq!(amounts, sorted, "buckets should land in ascending damage");
        assert!(weights.iter().any(|w| (*w - 0.5).abs() < 1e-5));
        assert!(weights.iter().filter(|w| (**w - 0.25).abs() < 1e-5).count() >= 2);
    }

    #[test]
    fn bucketed_guaranteed_ko_returns_single_branch() {
        // max=200, hp=100. Even the lowest bucket (~85% of 200 = 170)
        // exceeds hp. Collapse to one branch.
        let out = generate_damage_outcomes(200, 300, 100, 0.0, &cfg());
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].probability, 1.0);
    }

    #[test]
    fn bucketed_partial_ko_threshold_splits_buckets() {
        // max=100. hp=95 means high bucket KOs (avg ~98.5), mid (~92.5)
        // doesn't, low (~86.5) doesn't. Expect: 1 KO branch (high
        // bucket weight 4/16) + 2 survive branches (mid 8/16, low 4/16).
        let out = generate_damage_outcomes(100, 150, 95, 0.0, &cfg());
        assert_eq!(out.len(), 3);
        let total: f32 = out.iter().map(|o| o.probability).sum();
        assert!((total - 1.0).abs() < 1e-5, "total prob {total}");
        // KO branch should land on hp damage.
        let ko_branch = out.iter().find(|o| o.amount == 95);
        assert!(ko_branch.is_some(), "expected KO branch at hp=95");
    }

    #[test]
    fn bucketed_with_crit_adds_crit_branch() {
        // crit_rate=0.0625 (1/16). Expect 4 outcomes (3 buckets + 1
        // crit). Probabilities: 3 buckets × (15/16 × bucket_weight)
        // + crit at 1/16.
        let out = generate_damage_outcomes(100, 150, 200, 0.0625, &cfg());
        assert_eq!(out.len(), 4);
        let total: f32 = out.iter().map(|o| o.probability).sum();
        assert!((total - 1.0).abs() < 1e-5, "total prob {total}");
        let crit = out.iter().find(|o| o.was_crit);
        assert!(crit.is_some(), "expected a crit branch");
        assert!((crit.unwrap().probability - 0.0625).abs() < 1e-5);
    }

    #[test]
    fn bucketed_force_max_collapses_to_compressed_single_branch() {
        let mut config = BranchConfig::bucketed();
        config.force_max_damage = true;
        let out = generate_damage_outcomes(100, 150, 200, 0.0, &config);
        // force_max + no KO + zero crit -> compressed produces a
        // single deterministic branch at max damage.
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].amount, 100);
    }

    #[test]
    fn full_no_ko_zero_crit_enumerates_unique_rolls() {
        // max=160, hp=300 (no KO). The 16 rolls floor to 16 distinct
        // damage values: floor(160 * 85..=100 / 100). Each weight 1/16.
        let out =
            generate_damage_outcomes(160, 300, 300, 0.0, &BranchConfig::full());
        let total: f32 = out.iter().map(|o| o.probability).sum();
        assert!((total - 1.0).abs() < 1e-5, "total prob {total}");
        // 16 rolls, each unique due to enough headroom.
        assert!(
            out.len() >= 8 && out.len() <= 16,
            "expected up to 16 distinct rolls, got {}",
            out.len()
        );
        // No was_crit branch when crit_rate = 0.
        assert!(out.iter().all(|o| !o.was_crit));
    }

    #[test]
    fn full_partial_ko_collapses_killing_rolls_into_single_branch() {
        // max=100, hp=95. Rolls 95..=100 KO (6 rolls). Survive rolls
        // (10) span 85..94, all distinct integer amounts.
        let out =
            generate_damage_outcomes(100, 150, 95, 0.0, &BranchConfig::full());
        let total: f32 = out.iter().map(|o| o.probability).sum();
        assert!((total - 1.0).abs() < 1e-5);
        let ko_branch = out.iter().find(|o| o.amount == 95).unwrap();
        // 6 of 16 rolls KO; weight = 6/16 = 0.375.
        assert!(
            (ko_branch.probability - 6.0 / 16.0).abs() < 1e-5,
            "KO prob {} vs expected 0.375",
            ko_branch.probability
        );
    }

    #[test]
    fn full_with_crit_adds_one_crit_branch() {
        // crit_rate=0.125. Crit gets 0.125, the rest splits 0.875
        // across the rolls.
        let out =
            generate_damage_outcomes(160, 240, 300, 0.125, &BranchConfig::full());
        let total: f32 = out.iter().map(|o| o.probability).sum();
        assert!((total - 1.0).abs() < 1e-5);
        let crit = out.iter().find(|o| o.was_crit).unwrap();
        assert!((crit.probability - 0.125).abs() < 1e-5);
    }

    #[test]
    fn full_guaranteed_ko_returns_single_branch() {
        // max=200, hp=100. Even the lowest roll (85% of 200 = 170)
        // KOs. Collapse to a single branch.
        let out =
            generate_damage_outcomes(200, 300, 100, 0.0, &BranchConfig::full());
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].probability, 1.0);
    }
}
