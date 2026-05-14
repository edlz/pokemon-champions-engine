use crate::id::Id;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamageBranchMode {
    /// At most one extra branch per hit (KO-vs-survive or crit-vs-non-crit,
    /// whichever is relevant).
    Compressed,
    /// Three-bucket roll branching: low (85-88, weight 4/16), mid
    /// (89-96, weight 8/16), high (97-100, weight 4/16). KO threshold
    /// collapses meeting buckets into a single KO branch. Crit folds as
    /// one extra branch using `max_crit`.
    Bucketed,
    /// Full 16-roll enumeration. Each of the 85%..=100% rolls fires as
    /// its own outcome with weight 1/16 (deduped on equal integer damage).
    /// KO-eligible rolls collapse into a single KO branch with damage
    /// clamped to defender hp.
    Full,
}

#[derive(Clone, Debug)]
pub struct BranchConfig {
    pub damage: DamageBranchMode,
    /// Doubles only; ignored in singles. N-way speed tie permutations.
    pub multi_way_speed_ties: bool,
    /// Damage uses the max (100%) roll rather than the 92.5% average.
    pub force_max_damage: bool,
    /// Doubles only; per-turn action order used to break exact
    /// priority/fractional-priority/speed ties.
    pub forced_tie_order: Option<Vec<(usize, String)>>,
    /// Seed for Copycat's previous-move, used even when Copycat itself
    /// would later reject it.
    pub initial_copycat_last_move: Option<Id>,
}

impl BranchConfig {
    pub fn compressed() -> Self {
        Self {
            damage: DamageBranchMode::Compressed,
            multi_way_speed_ties: false,
            force_max_damage: false,
            forced_tie_order: None,
            initial_copycat_last_move: None,
        }
    }

    pub fn bucketed() -> Self {
        Self {
            damage: DamageBranchMode::Bucketed,
            multi_way_speed_ties: false,
            force_max_damage: false,
            forced_tie_order: None,
            initial_copycat_last_move: None,
        }
    }

    pub fn full() -> Self {
        Self {
            damage: DamageBranchMode::Full,
            multi_way_speed_ties: false,
            force_max_damage: false,
            forced_tie_order: None,
            initial_copycat_last_move: None,
        }
    }

    /// Compressed damage branching that collapses every damage roll
    /// to its maximum value. Used for deterministic tests.
    pub fn deterministic() -> Self {
        Self {
            damage: DamageBranchMode::Compressed,
            multi_way_speed_ties: false,
            force_max_damage: true,
            forced_tie_order: None,
            initial_copycat_last_move: None,
        }
    }
}
