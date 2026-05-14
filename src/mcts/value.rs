//! Leaf-state value plug-in for MCTS.
//!
//! `value()` must return `[0, 1]` from `root_side`'s perspective (1.0 = winning,
//! 0.5 = neutral, 0.0 = losing); the engine does not clamp. With rollouts enabled, the
//! evaluator is applied to the rollout's terminal state. Implementations are `Send + Sync`
//! so shared-tree workers can hold an `Arc<dyn ValueEvaluator>` without per-thread cloning.

use crate::battle::Battle;

pub trait ValueEvaluator: Send + Sync + std::fmt::Debug {
    fn value(&self, battle: &Battle, root_side: usize) -> f32;
}

/// Delegates to [`crate::evaluate::evaluate`].
#[derive(Debug)]
pub struct HeuristicValue;

impl ValueEvaluator for HeuristicValue {
    fn value(&self, battle: &Battle, root_side: usize) -> f32 {
        crate::evaluate::evaluate(battle, root_side)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct ConstValue(f32);
    impl ValueEvaluator for ConstValue {
        fn value(&self, _battle: &Battle, _root_side: usize) -> f32 {
            self.0
        }
    }

    #[test]
    fn const_evaluator_returns_constant() {
        use crate::test_helpers::{build_singles_battle, default_pikachu_team};
        let battle = build_singles_battle(default_pikachu_team(), default_pikachu_team(), 0);
        let ev = ConstValue(0.42);
        assert_eq!(ev.value(&battle, 0), 0.42);
        assert_eq!(ev.value(&battle, 1), 0.42);
    }

    #[test]
    fn override_drives_root_action_means() {
        use crate::mcts::{perform_mcts, MctsConfig};
        use crate::test_helpers::{build_singles_battle, default_pikachu_team};
        use std::sync::Arc;

        for fixed in [0.0_f32, 1.0] {
            let mut battle =
                build_singles_battle(default_pikachu_team(), default_pikachu_team(), 0);
            let mut cfg = MctsConfig {
                iterations: 200,
                max_depth: 2,
                ..Default::default()
            };
            cfg.value = Some(Arc::new(ConstValue(fixed)));
            let result = perform_mcts(&mut battle, cfg).unwrap();
            for stats in &result.root_actions {
                if stats.visits == 0 {
                    continue;
                }
                assert!(
                    (stats.mean_value - fixed).abs() < 1e-3,
                    "mean_value should track ConstValue({fixed}), got {} for action_key {:08x}",
                    stats.mean_value,
                    stats.action_key.0,
                );
            }
        }
    }

    #[test]
    fn heuristic_matches_evaluate_function() {
        use crate::test_helpers::{build_singles_battle, default_pikachu_team};
        let battle = build_singles_battle(default_pikachu_team(), default_pikachu_team(), 0);
        let ev = HeuristicValue;
        assert_eq!(ev.value(&battle, 0), crate::evaluate::evaluate(&battle, 0));
        assert_eq!(ev.value(&battle, 1), crate::evaluate::evaluate(&battle, 1));
    }
}
