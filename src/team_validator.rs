//! Engine-side invariants for Champions teams (level/IV/EV bounds).

use crate::dex::Dex;
use crate::pokemon_set::PokemonSet;
use crate::stats::{StatName, StatsTable};

pub const MCTS_LEVEL: u8 = 50;
pub const MAX_IV: u16 = 31;
pub const MAX_EV_PER_STAT: u16 = 252;
pub const MAX_EV_TOTAL: u16 = 510;

#[derive(Default)]
pub struct ValidateTeamOptions;

pub struct TeamValidator;

impl TeamValidator {
    pub fn new(_dex: &Dex) -> Self {
        Self
    }

    /// Returns `None` when valid and `Some(problems)` when invalid.
    pub fn validate_team(
        &self,
        team: Option<&mut Vec<PokemonSet>>,
        _options: &ValidateTeamOptions,
    ) -> Option<Vec<String>> {
        let team = match team {
            Some(team) => team,
            None => return Some(vec!["team is required".to_string()]),
        };

        if team.is_empty() {
            return Some(vec!["team must contain at least one Pokemon".to_string()]);
        }

        let mut problems = Vec::new();
        for (index, set) in team.iter().enumerate() {
            if let Err(mut set_problems) = self.validate_set(set) {
                let prefix = format!("set {}: ", index + 1);
                problems.extend(
                    set_problems
                        .drain(..)
                        .map(|problem| format!("{prefix}{problem}")),
                );
            }
        }

        if problems.is_empty() {
            None
        } else {
            Some(problems)
        }
    }

    pub fn validate_set(&self, set: &PokemonSet) -> Result<(), Vec<String>> {
        let mut problems = Vec::new();

        if set.level != MCTS_LEVEL {
            problems.push(format!("level must be {MCTS_LEVEL}; got {}", set.level));
        }

        for &stat in StatName::all() {
            let iv = set.ivs.get(stat);
            if iv != MAX_IV {
                problems.push(format!("{} IV must be {MAX_IV}; got {iv}", stat_name(stat)));
            }
        }

        let ev_total = stat_total(&set.evs);
        for &stat in StatName::all() {
            let ev = set.evs.get(stat);
            if ev > MAX_EV_PER_STAT {
                problems.push(format!(
                    "{} EV must be at most {MAX_EV_PER_STAT}; got {ev}",
                    stat_name(stat)
                ));
            }
        }
        if ev_total > MAX_EV_TOTAL {
            problems.push(format!(
                "EV total must be at most {MAX_EV_TOTAL}; got {ev_total}"
            ));
        }

        if problems.is_empty() {
            Ok(())
        } else {
            Err(problems)
        }
    }
}

fn stat_total(stats: &StatsTable) -> u16 {
    StatName::all().iter().map(|&stat| stats.get(stat)).sum()
}

fn stat_name(stat: StatName) -> &'static str {
    match stat {
        StatName::Hp => "HP",
        StatName::Atk => "Attack",
        StatName::Def => "Defense",
        StatName::SpA => "Special Attack",
        StatName::SpD => "Special Defense",
        StatName::Spe => "Speed",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dex::Dex;
    use crate::stats::default_ivs;

    fn valid_set() -> PokemonSet {
        PokemonSet {
            species: "Patrat".to_string(),
            level: MCTS_LEVEL,
            ivs: default_ivs(),
            evs: StatsTable {
                hp: 252,
                atk: 252,
                def: 4,
                spa: 0,
                spd: 0,
                spe: 0,
            },
            ..Default::default()
        }
    }

    fn validator() -> TeamValidator {
        let dex = Dex::new(9);
        TeamValidator::new(&dex)
    }

    fn validate(mut team: Vec<PokemonSet>) -> Option<Vec<String>> {
        validator().validate_team(Some(&mut team), &ValidateTeamOptions)
    }

    #[test]
    fn accepts_level_50_max_ivs_and_legal_evs() {
        assert!(validate(vec![valid_set()]).is_none());
    }

    #[test]
    fn rejects_missing_team() {
        let result = validator().validate_team(None, &ValidateTeamOptions);
        assert_eq!(result.unwrap(), vec!["team is required"]);
    }

    #[test]
    fn rejects_empty_team() {
        let result = validate(Vec::new());
        assert_eq!(
            result.unwrap(),
            vec!["team must contain at least one Pokemon"]
        );
    }

    #[test]
    fn rejects_non_50_level() {
        let mut set = valid_set();
        set.level = 51;

        let problems = validate(vec![set]).unwrap();
        assert!(problems
            .iter()
            .any(|problem| problem == "set 1: level must be 50; got 51"));
    }

    #[test]
    fn rejects_non_max_ivs() {
        let mut set = valid_set();
        set.ivs.spe = 30;

        let problems = validate(vec![set]).unwrap();
        assert!(problems
            .iter()
            .any(|problem| problem == "set 1: Speed IV must be 31; got 30"));
    }

    #[test]
    fn rejects_evs_above_per_stat_limit() {
        let mut set = valid_set();
        set.evs.hp = 253;

        let problems = validate(vec![set]).unwrap();
        assert!(problems
            .iter()
            .any(|problem| problem == "set 1: HP EV must be at most 252; got 253"));
    }

    #[test]
    fn rejects_evs_above_total_limit() {
        let mut set = valid_set();
        set.evs = StatsTable {
            hp: 100,
            atk: 100,
            def: 100,
            spa: 100,
            spd: 100,
            spe: 11,
        };

        let problems = validate(vec![set]).unwrap();
        assert!(problems
            .iter()
            .any(|problem| problem == "set 1: EV total must be at most 510; got 511"));
    }

    #[test]
    fn reports_multiple_set_errors() {
        let mut first = valid_set();
        first.level = 49;
        let mut second = valid_set();
        second.ivs.hp = 0;

        let problems = validate(vec![first, second]).unwrap();
        assert!(problems
            .iter()
            .any(|problem| problem == "set 1: level must be 50; got 49"));
        assert!(problems
            .iter()
            .any(|problem| problem == "set 2: HP IV must be 31; got 0"));
    }
}
