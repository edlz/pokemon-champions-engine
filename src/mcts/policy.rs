//! Action-prior policy for PUCT MCTS selection.
//!
//! Returned vectors MUST have length `choices.len()`, be non-negative, and sum to ~1.0 —
//! the engine does not re-normalize. Implementations are `Send + Sync` so shared-tree
//! workers can hold an `Arc<dyn PolicyEvaluator>` without per-thread cloning.

use crate::battle::Battle;
use crate::mcts::MctsChoice;

pub trait PolicyEvaluator: Send + Sync + std::fmt::Debug {
    fn priors(&self, battle: &Battle, side: usize, choices: &[MctsChoice]) -> Vec<f32>;
}

/// Uniform `1/k` prior — equivalent to the engine's default when no policy is configured.
#[derive(Debug)]
pub struct UniformPolicy;

impl PolicyEvaluator for UniformPolicy {
    fn priors(&self, _battle: &Battle, _side: usize, choices: &[MctsChoice]) -> Vec<f32> {
        if choices.is_empty() {
            return Vec::new();
        }
        let p = 1.0 / choices.len() as f32;
        vec![p; choices.len()]
    }
}
