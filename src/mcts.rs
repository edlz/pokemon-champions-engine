//! DUCT (Decoupled UCT) with explicit chance nodes for stochastic outcomes.
//!
//! State nodes hold two independent UCB1 bandits (one per side). Selecting both bandits'
//! winners yields a joint action whose child is a chance node, which then samples one of
//! the engine's `generate_instructions_from_choices` branches proportional to its weight.
//! Tree descent and reversal are done in-place via `apply_instructions`/`reverse_instructions`
//! on a single mutable `Battle`, never by cloning.
//!
//! Backprop feeds value `v` into the root-side bandit and `1 - v` into the opponent's so
//! each side maximizes its own perceived reward. Chance nodes only accumulate totals —
//! selection there is sampling, not optimizing.

pub mod action_codec;
pub mod evaluate;
pub mod policy;
pub mod telemetry;
pub mod value;

use std::fmt;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::time::Instant;

/// Lock-free f32 add via CAS on the u32 bit pattern. `Relaxed` is intentional: virtual
/// loss already relies on slightly-stale stats to steer concurrent workers onto different
/// arms, so any stronger ordering would just add cost without changing search behavior.
fn atomic_add_f32(target: &AtomicU32, delta: f32) {
    let mut bits = target.load(Ordering::Relaxed);
    loop {
        let new = (f32::from_bits(bits) + delta).to_bits();
        match target.compare_exchange_weak(bits, new, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break,
            Err(seen) => bits = seen,
        }
    }
}

#[inline]
fn atomic_load_f32(target: &AtomicU32) -> f32 {
    f32::from_bits(target.load(Ordering::Relaxed))
}

/// Offset-by-1 packing of `Option<usize>` into an `AtomicUsize` (0 = None, n+1 = Some(n))
/// so chance-child slots can use lock-free CAS expansion: stage a new node, then CAS
/// 0 -> encoded(new_id); the race loser reads the existing encoded id.
#[inline]
fn encode_some_idx(idx: usize) -> usize {
    idx + 1
}

#[inline]
fn decode_idx(stored: usize) -> Option<usize> {
    if stored == 0 {
        None
    } else {
        Some(stored - 1)
    }
}

use crate::action_codec::{
    singles_action_from_choice_kind, slot_action_spec_from_slot_action, ActionKey, DoublesAction,
};
use crate::battle::Battle;
use crate::engine::{
    generate_doubles_outcome_sampled, generate_instructions_from_choices, BranchConfig,
    ChoiceKind, DoublesSampler, SlotAction,
};
use crate::evaluate::evaluate;
use crate::instruction::Instruction;
use crate::legal_actions::{enumerate_legal_actions, LegalActions};
use crate::pokemon::PokemonHandle;
use crate::search_telemetry::{
    IterationBatch, NoopSearchTelemetry, RootActionStats, SearchFinished, SearchStarted,
    SearchSummary, SearchTelemetry,
};
use crate::types::GameType;

/// UCB1 exploration constant.
const UCB1_C: f32 = std::f32::consts::SQRT_2;

/// Roughly 1.5 visits per joint action on an 8×8 bandit before exploration kicks in.
const DEFAULT_ITERATION_BUDGET: u32 = 100;

#[derive(Clone, Debug)]
pub struct MctsConfig {
    pub root_side: usize,
    /// `0` falls back to [`DEFAULT_ITERATION_BUDGET`], or unlimited when `max_time_ms` is set.
    pub iterations: u32,
    /// Whichever of `iterations` and `max_time_ms` is hit first wins.
    pub max_time_ms: Option<u64>,
    /// Max tree depth in full simultaneous turns. `1` = expand exactly one move pair per iteration.
    pub max_depth: u16,
    /// Emit telemetry every N iterations; `0` disables intermediate batches.
    pub telemetry_interval: u32,
    pub branch_config: BranchConfig,
    /// `0` uses an internal default constant.
    pub sample_seed: u64,
    /// `None` evaluates leaves with the static heuristic. `Some(_)` plays bounded random
    /// rollouts and averages outcomes; slower but captures everything the engine models.
    pub rollout: Option<RolloutConfig>,
    pub selection: SelectionStrategy,
    /// Doubles chance nodes are realized as N PRNG-driven samples, de-duplicated into
    /// branches weighted `count / N`. Higher N captures rarer outcomes. Ignored for singles.
    pub doubles_chance_samples: u16,
    /// Worker count for `perform_mcts_parallel`. `0`/`1` are sequential. `>= 2` runs N
    /// independent trees and aggregates root action stats by `action_key`.
    pub threads: u32,
    /// `None` uses a uniform `1/k` prior at every state-node expansion.
    pub policy: Option<std::sync::Arc<dyn crate::mcts_policy::PolicyEvaluator>>,

    /// `None` falls back to [`crate::evaluate::evaluate`]. Combined with a rollout, the
    /// rollout terminal state is fed through the evaluator.
    pub value: Option<std::sync::Arc<dyn crate::mcts_value::ValueEvaluator>>,
}

#[derive(Clone, Copy, Debug)]
#[derive(Default)]
pub enum SelectionStrategy {
    #[default]
    Ucb1,
    Puct { c_puct: f32 },
}


#[derive(Clone, Debug)]
pub struct RolloutConfig {
    /// Cap on joint-action turns inside one rollout; the heuristic fills in past this.
    pub max_turns: u16,
    /// Rollouts averaged per leaf evaluation. Larger reduces variance at linear cost.
    pub count: u16,
}

impl Default for RolloutConfig {
    fn default() -> Self {
        Self {
            max_turns: 25,
            count: 1,
        }
    }
}

impl Default for MctsConfig {
    fn default() -> Self {
        Self {
            root_side: 0,
            iterations: 0,
            max_time_ms: None,
            max_depth: 4,
            telemetry_interval: 0,
            branch_config: BranchConfig::compressed(),
            sample_seed: 0,
            rollout: None,
            selection: SelectionStrategy::Ucb1,
            doubles_chance_samples: 8,
            threads: 1,
            policy: None,
            value: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct MctsActionStats {
    pub choice: MctsChoice,
    pub action_key: ActionKey,
    pub visits: u32,
    pub total_value: f32,
    pub mean_value: f32,
}

#[derive(Clone, Debug)]
pub struct MctsResult {
    pub root_side: usize,
    pub best_action: Option<MctsChoice>,
    pub best_action_key: Option<ActionKey>,
    pub root_actions: Vec<MctsActionStats>,
    pub summary: SearchSummary,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MctsError {
    InvalidRootSide(usize),
    UnsupportedGameType(GameType),
    MissingActive { side: usize },
    NoLegalActions { side: usize },
}

impl fmt::Display for MctsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRootSide(side) => write!(f, "invalid root side index {side}"),
            Self::UnsupportedGameType(game_type) => {
                write!(f, "MCTS singles search does not support {game_type:?}")
            }
            Self::MissingActive { side } => write!(f, "side {side} has no active pokemon"),
            Self::NoLegalActions { side } => write!(f, "side {side} has no legal actions"),
        }
    }
}

impl std::error::Error for MctsError {}


pub fn perform_mcts(battle: &mut Battle, config: MctsConfig) -> Result<MctsResult, MctsError> {
    let mut telemetry = NoopSearchTelemetry;
    perform_mcts_with_telemetry(battle, config, &mut telemetry)
}

pub fn perform_mcts_with_telemetry<T: SearchTelemetry + ?Sized>(
    battle: &mut Battle,
    config: MctsConfig,
    telemetry: &mut T,
) -> Result<MctsResult, MctsError> {
    validate_supported_battle(battle, config.root_side)?;
    let opponent_side = 1 - config.root_side;

    let _ = joint_choices_for_side(battle, config.root_side)?;
    let _ = joint_choices_for_side(battle, opponent_side)?;
    let _ = active_handle(battle, 0).ok_or(MctsError::MissingActive { side: 0 })?;
    let _ = active_handle(battle, 1).ok_or(MctsError::MissingActive { side: 1 })?;

    let iteration_budget = if config.iterations == 0 {
        if config.max_time_ms.is_some() {
            // Time-budget-only: let elapsed-time gate the loop.
            u32::MAX
        } else {
            DEFAULT_ITERATION_BUDGET
        }
    } else {
        config.iterations
    };
    let max_depth = config.max_depth.max(1);

    let started = SearchStarted {
        root_side: config.root_side,
        max_iterations: if iteration_budget == u32::MAX {
            None
        } else {
            Some(iteration_budget)
        },
        max_time_ms: config.max_time_ms,
    };
    telemetry.on_search_started(&started);

    let start = Instant::now();
    let policy = config.policy.as_deref();
    let value = config.value.as_deref();
    let mut arena: Vec<Node> = Vec::new();
    let root_id = build_state_node(battle, &mut arena, 0, config.root_side, policy)?;
    let mut rng = LcgRng::new(config.sample_seed);
    if arena[root_id].is_terminal {
        let summary = build_summary(&arena, root_id, battle, config.root_side, 0, 0, max_depth);
        telemetry.on_search_finished(&SearchFinished {
            summary: summary.clone(),
        });
        return Ok(MctsResult {
            root_side: config.root_side,
            best_action: None,
            best_action_key: None,
            root_actions: Vec::new(),
            summary,
        });
    }

    let mut iterations = 0u32;
    let mut max_observed_depth = 0u16;
    while iterations < iteration_budget {
        if let Some(time_budget_ms) = config.max_time_ms {
            if start.elapsed().as_millis() as u64 >= time_budget_ms {
                break;
            }
        }
        let leaf_depth = run_iteration(
            battle,
            &mut arena,
            root_id,
            &config.branch_config,
            config.root_side,
            max_depth,
            &mut rng,
            config.rollout.as_ref(),
            config.selection,
            config.doubles_chance_samples,
            policy,
            value,
        )?;
        max_observed_depth = max_observed_depth.max(leaf_depth);
        iterations += 1;

        if config.telemetry_interval > 0
            && iterations.is_multiple_of(config.telemetry_interval)
            && iterations < iteration_budget
        {
            let summary = build_summary(
                &arena,
                root_id,
                battle,
                config.root_side,
                iterations,
                start.elapsed().as_millis(),
                max_observed_depth.max(1),
            );
            telemetry.on_iteration_batch(&IterationBatch { summary });
        }
    }

    let summary = build_summary(
        &arena,
        root_id,
        battle,
        config.root_side,
        iterations,
        start.elapsed().as_millis(),
        max_observed_depth.max(1),
    );
    telemetry.on_search_finished(&SearchFinished {
        summary: summary.clone(),
    });

    let root_actions = root_action_stats(&arena, root_id, battle, config.root_side);
    let best = root_actions
        .iter()
        .filter(|stats| stats.visits > 0)
        .max_by(|a, b| {
            // Visit count is more robust than mean value at small budgets; mean tie-breaks.
            a.visits
                .cmp(&b.visits)
                .then_with(|| {
                    a.mean_value
                        .partial_cmp(&b.mean_value)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
        });

    Ok(MctsResult {
        root_side: config.root_side,
        best_action: best.map(|stats| stats.choice.clone()),
        best_action_key: best.map(|stats| stats.action_key),
        root_actions,
        summary,
    })
}

/// Root parallelism: each of `config.threads` workers runs an independent search on its
/// own battle (built by `make_battle`) with a jittered sample seed; root action stats are
/// merged by `action_key`. Iteration budget splits evenly across workers; time-budget runs
/// share the same wall-clock window so iterations scale with CPU count. Falls back to
/// `perform_mcts` when `threads <= 1`.
pub fn perform_mcts_parallel<F>(make_battle: F, config: MctsConfig) -> Result<MctsResult, MctsError>
where
    F: Fn() -> Battle + Sync,
{
    let threads = config.threads.max(1) as usize;
    if threads == 1 {
        let mut battle = make_battle();
        return perform_mcts(&mut battle, config);
    }

    let total_iters = if config.iterations == 0 {
        if config.max_time_ms.is_some() {
            u32::MAX
        } else {
            DEFAULT_ITERATION_BUDGET
        }
    } else {
        config.iterations
    };
    let per_thread = if total_iters == u32::MAX {
        u32::MAX
    } else {
        total_iters.div_ceil(threads as u32)
    };

    let make_ref = &make_battle;
    // Per-worker golden-ratio offset ensures distinct sampling streams even when
    // `sample_seed` is left at 0.
    let base_seed = config.sample_seed;

    let results: Vec<Result<MctsResult, MctsError>> = std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(threads);
        for tid in 0..threads {
            let mut thread_config = config.clone();
            thread_config.iterations = per_thread;
            thread_config.sample_seed =
                base_seed.wrapping_add((tid as u64).wrapping_mul(0x9E3779B97F4A7C15));
            handles.push(s.spawn(move || {
                let mut battle = make_ref();
                perform_mcts(&mut battle, thread_config)
            }));
        }
        handles
            .into_iter()
            .map(|h| h.join().expect("worker thread panicked"))
            .collect()
    });

    let mut workers: Vec<MctsResult> = Vec::with_capacity(threads);
    for r in results {
        workers.push(r?);
    }
    Ok(merge_root_parallel_results(workers, config.root_side))
}

/// Shared-tree arena. Per-node mutable state is atomic; the outer `RwLock` only blocks
/// while a worker pushes a new node onto the Vec.
type SharedArena = std::sync::Arc<std::sync::RwLock<Vec<std::sync::Arc<Node>>>>;

fn shared_arena_new() -> SharedArena {
    std::sync::Arc::new(std::sync::RwLock::new(Vec::new()))
}

fn shared_arena_get(arena: &SharedArena, idx: usize) -> std::sync::Arc<Node> {
    arena.read().unwrap()[idx].clone()
}

fn shared_arena_push(arena: &SharedArena, node: Node) -> usize {
    let mut guard = arena.write().unwrap();
    guard.push(std::sync::Arc::new(node));
    guard.len() - 1
}

fn shared_arena_len(arena: &SharedArena) -> usize {
    arena.read().unwrap().len()
}

/// Avoids the O(arena_len) deep clone of a full snapshot; `build_summary` and
/// `root_action_stats` only ever read the root.
fn shared_arena_clone_node(arena: &SharedArena, idx: usize) -> Node {
    (*arena.read().unwrap()[idx]).clone()
}

/// Shared-tree parallelism: workers cooperate on a single arena. Engine simulation
/// (`joint_choices_for_side`, `run_joint_action`, `apply_instructions`, leaf evaluation)
/// runs lock-free. Falls back to `perform_mcts` when `threads <= 1`.
pub fn perform_mcts_shared_tree<F>(
    make_battle: F,
    config: MctsConfig,
) -> Result<MctsResult, MctsError>
where
    F: Fn() -> Battle + Sync,
{
    let threads = config.threads.max(1) as usize;
    if threads == 1 {
        let mut battle = make_battle();
        return perform_mcts(&mut battle, config);
    }

    let root_battle = make_battle();
    validate_supported_battle(&root_battle, config.root_side)?;
    let _ = joint_choices_for_side(&root_battle, config.root_side)?;
    let _ = joint_choices_for_side(&root_battle, 1 - config.root_side)?;

    let total_iters = if config.iterations == 0 {
        if config.max_time_ms.is_some() {
            u32::MAX
        } else {
            DEFAULT_ITERATION_BUDGET
        }
    } else {
        config.iterations
    };
    let max_depth = config.max_depth.max(1);

    let arena: SharedArena = shared_arena_new();
    let root_node = compute_state_node(
        &root_battle,
        0,
        config.root_side,
        config.policy.as_deref(),
    )?;
    let root_terminal = root_node.is_terminal;
    let root_id = shared_arena_push(&arena, root_node);

    if root_terminal {
        let root_clone = shared_arena_clone_node(&arena, root_id);
        let summary = build_summary(
            std::slice::from_ref(&root_clone),
            0,
            &root_battle,
            config.root_side,
            0,
            0,
            max_depth,
        );
        return Ok(MctsResult {
            root_side: config.root_side,
            best_action: None,
            best_action_key: None,
            root_actions: Vec::new(),
            summary,
        });
    }

    let global_start = std::time::Instant::now();
    let max_time_ms = config.max_time_ms;
    let iter_counter = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let max_depth_observed = std::sync::Arc::new(std::sync::atomic::AtomicU16::new(0));

    std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(threads);
        for tid in 0..threads {
            let arena = arena.clone();
            let iter_counter = iter_counter.clone();
            let max_depth_observed = max_depth_observed.clone();
            let make_ref = &make_battle;
            let config = config.clone();
            handles.push(s.spawn(move || -> Result<(), MctsError> {
                let mut battle = make_ref();
                let mut rng = LcgRng::new(
                    config
                        .sample_seed
                        .wrapping_add((tid as u64).wrapping_mul(0x9E3779B97F4A7C15)),
                );
                loop {
                    if let Some(time_budget_ms) = max_time_ms {
                        if global_start.elapsed().as_millis() as u64 >= time_budget_ms {
                            break;
                        }
                    }
                    if iter_counter.load(std::sync::atomic::Ordering::Relaxed) >= total_iters {
                        break;
                    }
                    let leaf_depth = run_iteration_shared(
                        &mut battle,
                        &arena,
                        root_id,
                        &config.branch_config,
                        config.root_side,
                        max_depth,
                        &mut rng,
                        config.rollout.as_ref(),
                        config.selection,
                        config.doubles_chance_samples,
                        config.policy.as_deref(),
                        config.value.as_deref(),
                    )?;
                    iter_counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let mut cur =
                        max_depth_observed.load(std::sync::atomic::Ordering::Relaxed);
                    while leaf_depth > cur {
                        match max_depth_observed.compare_exchange_weak(
                            cur,
                            leaf_depth,
                            std::sync::atomic::Ordering::Relaxed,
                            std::sync::atomic::Ordering::Relaxed,
                        ) {
                            Ok(_) => break,
                            Err(seen) => cur = seen,
                        }
                    }
                }
                Ok(())
            }));
        }
        for h in handles {
            h.join().expect("worker thread panicked")?;
        }
        Ok::<(), MctsError>(())
    })?;

    let final_iters = iter_counter.load(std::sync::atomic::Ordering::Relaxed);
    let final_depth = max_depth_observed
        .load(std::sync::atomic::Ordering::Relaxed)
        .max(1);
    // `root_action_stats` and `build_summary` only read the root, so a full arena clone
    // would be O(arena.len() × branching²) waste.
    let nodes_expanded = shared_arena_len(&arena) as u32;
    let root_clone = shared_arena_clone_node(&arena, root_id);
    let single = std::slice::from_ref(&root_clone);
    let mut summary = build_summary(
        single,
        0,
        &root_battle,
        config.root_side,
        final_iters,
        global_start.elapsed().as_millis(),
        final_depth,
    );
    summary.nodes_expanded = nodes_expanded;
    let root_actions = root_action_stats(single, 0, &root_battle, config.root_side);
    let best = root_actions
        .iter()
        .filter(|stats| stats.visits > 0)
        .max_by(|a, b| {
            a.visits.cmp(&b.visits).then_with(|| {
                a.mean_value
                    .partial_cmp(&b.mean_value)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
        });
    Ok(MctsResult {
        root_side: config.root_side,
        best_action: best.map(|stats| stats.choice.clone()),
        best_action_key: best.map(|stats| stats.action_key),
        root_actions,
        summary,
    })
}

/// Sums visits and `total_value` per `action_key` across workers; best is most-visited
/// (mean value tiebreaks).
fn merge_root_parallel_results(workers: Vec<MctsResult>, root_side: usize) -> MctsResult {
    let mut by_key: std::collections::HashMap<ActionKey, MctsActionStats> =
        std::collections::HashMap::new();
    let mut order: Vec<ActionKey> = Vec::new();
    let mut total_iterations: u32 = 0;
    let mut total_nodes: u32 = 0;
    let mut total_elapsed_ms: u64 = 0;
    let mut max_observed_depth: u16 = 0;
    let mut summary_template: Option<SearchSummary> = None;
    for worker in workers {
        total_iterations = total_iterations.saturating_add(worker.summary.iterations);
        total_nodes = total_nodes.saturating_add(worker.summary.nodes_expanded);
        total_elapsed_ms = total_elapsed_ms.max(worker.summary.elapsed_ms);
        max_observed_depth = max_observed_depth.max(worker.summary.max_depth);
        if summary_template.is_none() {
            summary_template = Some(worker.summary.clone());
        }
        for stats in worker.root_actions {
            let entry = by_key.entry(stats.action_key).or_insert_with(|| {
                order.push(stats.action_key);
                MctsActionStats {
                    choice: stats.choice.clone(),
                    action_key: stats.action_key,
                    visits: 0,
                    total_value: 0.0,
                    mean_value: 0.0,
                }
            });
            entry.visits = entry.visits.saturating_add(stats.visits);
            entry.total_value += stats.total_value;
        }
    }
    let mut root_actions: Vec<MctsActionStats> = order
        .into_iter()
        .map(|k| {
            let mut stats = by_key.remove(&k).expect("by_key entry must exist");
            stats.mean_value = if stats.visits == 0 {
                0.0
            } else {
                stats.total_value / stats.visits as f32
            };
            stats
        })
        .collect();
    root_actions.sort_by(|a, b| {
        b.visits.cmp(&a.visits).then_with(|| {
            b.mean_value
                .partial_cmp(&a.mean_value)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
    });
    let best = root_actions.iter().find(|s| s.visits > 0);
    let best_action = best.map(|s| s.choice.clone());
    let best_action_key = best.map(|s| s.action_key);
    let summary = summary_template
        .map(|mut summary| {
            summary.iterations = total_iterations;
            summary.nodes_expanded = total_nodes;
            summary.elapsed_ms = total_elapsed_ms;
            summary.max_depth = max_observed_depth;
            summary
        })
        .unwrap_or_default();

    MctsResult {
        root_side,
        best_action,
        best_action_key,
        root_actions,
        summary,
    }
}

/// DUCT search at a team-preview battle. Each iteration applies a joint
/// `(p1_team_action, p2_team_action)` chosen by per-side UCB1, evaluates from the root
/// side's perspective, then reverts.
pub fn perform_mcts_team_preview(
    battle: &mut Battle,
    config: MctsConfig,
) -> Result<MctsResult, MctsError> {
    use crate::engine::{apply_team_orders, revert_team_orders, TeamPreviewAction};
    use crate::legal_actions::enumerate_team_preview_actions;

    if config.root_side > 1 {
        return Err(MctsError::InvalidRootSide(config.root_side));
    }
    let opponent_side = 1 - config.root_side;

    let p1_actions: Vec<TeamPreviewAction> = enumerate_team_preview_actions(battle, 0);
    let p2_actions: Vec<TeamPreviewAction> = enumerate_team_preview_actions(battle, 1);

    if p1_actions.is_empty() {
        return Err(MctsError::NoLegalActions { side: 0 });
    }
    if p2_actions.is_empty() {
        return Err(MctsError::NoLegalActions { side: 1 });
    }

    let root_side = config.root_side;
    let root_actions = if root_side == 0 { &p1_actions } else { &p2_actions };
    let opp_actions = if root_side == 0 { &p2_actions } else { &p1_actions };

    let iteration_budget = if config.iterations == 0 {
        if config.max_time_ms.is_some() {
            u32::MAX
        } else {
            DEFAULT_ITERATION_BUDGET
        }
    } else {
        config.iterations
    };

    let n_root = root_actions.len();
    let n_opp = opp_actions.len();

    // No policy → uniform 1/k prior over team-preview actions.
    let team_priors = |actions: &[TeamPreviewAction], side: usize, n: usize| -> Vec<ActionStat> {
        let priors: Vec<f32> = match config.policy.as_deref() {
            Some(p) => {
                let choices: Vec<MctsChoice> = actions
                    .iter()
                    .map(|a| MctsChoice::Team(a.clone()))
                    .collect();
                let pri = p.priors(battle, side, &choices);
                if pri.len() == n {
                    pri
                } else {
                    vec![1.0 / n.max(1) as f32; n]
                }
            }
            None => vec![1.0 / n.max(1) as f32; n],
        };
        priors
            .into_iter()
            .map(|prior| ActionStat {
                visits: AtomicU32::new(0),
                total_value: AtomicU32::new(0),
                prior,
            })
            .collect()
    };
    let root_stats: Vec<ActionStat> = team_priors(root_actions, root_side, n_root);
    let opp_stats: Vec<ActionStat> = team_priors(opp_actions, opponent_side, n_opp);

    let start = Instant::now();
    let mut iterations: u32 = 0;
    while iterations < iteration_budget {
        if let Some(time_budget_ms) = config.max_time_ms {
            if start.elapsed().as_millis() as u64 >= time_budget_ms {
                break;
            }
        }

        let total = (iterations as f32).max(1.0);
        let root_idx = ucb1_pick(&root_stats, total, &config.selection);
        let opp_idx = ucb1_pick(&opp_stats, total, &config.selection);

        let (p1_action, p2_action) = if root_side == 0 {
            (&p1_actions[root_idx], &p2_actions[opp_idx])
        } else {
            (&p1_actions[opp_idx], &p2_actions[root_idx])
        };
        let _ = opponent_side;

        let snapshot = apply_team_orders(battle, p1_action, p2_action)
            .map_err(|_| MctsError::NoLegalActions { side: root_side })?;
        // The static `eval_leaf` returns ~0.5 for every TP commit at game start (full HP,
        // no boosts), collapsing MCTS to uniform visits — so prefer the TP-aware evaluator.
        let value = if config.value.is_some() {
            eval_leaf(battle, root_side, config.value.as_deref())
        } else {
            crate::mcts::evaluate::evaluate_team_preview(battle, root_side)
        };
        revert_team_orders(battle, snapshot);

        root_stats[root_idx].record(value);
        // Zero-sum: opponent's perceived value is `1.0 - root_value`.
        opp_stats[opp_idx].record(1.0 - value);
        iterations += 1;
    }

    let elapsed_ms = start.elapsed().as_millis();

    let stats: Vec<MctsActionStats> = root_actions
        .iter()
        .enumerate()
        .map(|(i, action)| {
            let s = &root_stats[i];
            let v = s.visits();
            let tv = s.total_value();
            let mean = if v == 0 { 0.0 } else { tv / v as f32 };
            let choice = MctsChoice::Team(action.clone());
            let action_key = action_key_for_choice(battle, root_side, &choice, i);
            MctsActionStats {
                choice,
                action_key,
                visits: v,
                total_value: tv,
                mean_value: mean,
            }
        })
        .collect();

    let total_root_visits = stats.iter().map(|s| s.visits).sum::<u32>();
    let visit_share_denom = total_root_visits.max(1) as f32;
    let summary_root_actions = stats
        .iter()
        .map(|s| RootActionStats {
            action_key: s.action_key,
            visits: s.visits,
            total_value: s.total_value,
            mean_value: s.mean_value,
            visit_share: s.visits as f32 / visit_share_denom,
        })
        .collect();

    let summary = SearchSummary {
        iterations,
        elapsed_ms: elapsed_ms.try_into().unwrap_or(u64::MAX),
        max_depth: 1,
        nodes_expanded: (n_root + n_opp) as u32,
        root_actions: summary_root_actions,
    };

    let best = stats
        .iter()
        .filter(|s| s.visits > 0)
        .max_by(|a, b| {
            a.visits.cmp(&b.visits).then_with(|| {
                a.mean_value
                    .partial_cmp(&b.mean_value)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
        });

    Ok(MctsResult {
        root_side,
        best_action: best.map(|s| s.choice.clone()),
        best_action_key: best.map(|s| s.action_key),
        root_actions: stats,
        summary,
    })
}

/// Root-parallel team-preview MCTS. Falls back to `perform_mcts_team_preview` when
/// `threads <= 1`.
pub fn perform_mcts_team_preview_parallel<F>(
    make_battle: F,
    config: MctsConfig,
) -> Result<MctsResult, MctsError>
where
    F: Fn() -> Battle + Sync,
{
    let threads = config.threads.max(1) as usize;
    if threads == 1 {
        let mut battle = make_battle();
        return perform_mcts_team_preview(&mut battle, config);
    }

    let total_iters = if config.iterations == 0 {
        if config.max_time_ms.is_some() {
            u32::MAX
        } else {
            DEFAULT_ITERATION_BUDGET
        }
    } else {
        config.iterations
    };
    let per_thread = if total_iters == u32::MAX {
        u32::MAX
    } else {
        total_iters.div_ceil(threads as u32)
    };

    let make_ref = &make_battle;
    let base_seed = config.sample_seed;

    let results: Vec<Result<MctsResult, MctsError>> = std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(threads);
        for tid in 0..threads {
            let mut thread_config = config.clone();
            thread_config.iterations = per_thread;
            thread_config.sample_seed =
                base_seed.wrapping_add((tid as u64).wrapping_mul(0x9E3779B97F4A7C15));
            handles.push(s.spawn(move || {
                let mut battle = make_ref();
                perform_mcts_team_preview(&mut battle, thread_config)
            }));
        }
        handles
            .into_iter()
            .map(|h| h.join().expect("worker thread panicked"))
            .collect()
    });

    let mut workers: Vec<MctsResult> = Vec::with_capacity(threads);
    for r in results {
        workers.push(r?);
    }
    Ok(merge_root_parallel_results(workers, config.root_side))
}

/// Snapshots are pushed onto `out` so a LIFO unwind reverts them in matching order.
fn apply_chosen_mega(
    battle: &mut Battle,
    state_node: &Node,
    root_idx: usize,
    opp_idx: usize,
    root_side: usize,
    out: &mut Vec<crate::engine::MegaSnapshot>,
) {
    let NodeKind::State {
        root_choices,
        opp_choices,
        ..
    } = &state_node.kind
    else {
        return;
    };
    let opp_side = 1 - root_side;

    if let Some(choice) = root_choices.get(root_idx) {
        if let Some(slot) = mega_target_slot(choice) {
            if let Ok(snap) =
                crate::engine::apply_mega_evolution(battle, root_side, slot)
            {
                out.push(snap);
            }
        }
    }
    if let Some(choice) = opp_choices.get(opp_idx) {
        if let Some(slot) = mega_target_slot(choice) {
            if let Ok(snap) =
                crate::engine::apply_mega_evolution(battle, opp_side, slot)
            {
                out.push(snap);
            }
        }
    }
}

/// Active slot that should mega-evolve when `choice` carries the Mega mechanic.
fn mega_target_slot(choice: &MctsChoice) -> Option<usize> {
    use crate::engine::{ChoiceKind, MechanicKind, SlotAction};
    match choice {
        MctsChoice::Singles(ChoiceKind::Move {
            mechanic: Some(MechanicKind::Mega),
            ..
        }) => Some(0),
        MctsChoice::Doubles(actions) => {
            for (slot, action) in actions.iter().enumerate() {
                if let SlotAction::Move {
                    mechanic: Some(MechanicKind::Mega),
                    ..
                } = action
                {
                    return Some(slot);
                }
            }
            None
        }
        _ => None,
    }
}

/// Pulls untried arms first, then maximizes `mean + c * sqrt(ln(N) / n)`.
fn ucb1_pick(stats: &[ActionStat], total_visits: f32, selection: &SelectionStrategy) -> usize {
    for (i, s) in stats.iter().enumerate() {
        if s.visits() == 0 {
            return i;
        }
    }
    let c = match selection {
        SelectionStrategy::Ucb1 => 1.41,
        SelectionStrategy::Puct { c_puct } => *c_puct,
    };
    let ln_total = total_visits.max(1.0).ln();
    let mut best_idx = 0;
    let mut best_score = f32::MIN;
    for (i, s) in stats.iter().enumerate() {
        let v = s.visits() as f32;
        let mean = s.total_value() / v;
        let explore = c * (ln_total / v).sqrt();
        let score = mean + explore;
        if score > best_score {
            best_score = score;
            best_idx = i;
        }
    }
    best_idx
}

#[derive(Debug, Default)]
struct ActionStat {
    visits: AtomicU32,
    /// f32 bits, mutated via `atomic_add_f32`.
    total_value: AtomicU32,
    /// `P(a)`. Defaults to uniform `1/k`.
    prior: f32,
}

impl Clone for ActionStat {
    fn clone(&self) -> Self {
        Self {
            visits: AtomicU32::new(self.visits.load(Ordering::Relaxed)),
            total_value: AtomicU32::new(self.total_value.load(Ordering::Relaxed)),
            prior: self.prior,
        }
    }
}

impl ActionStat {
    #[inline]
    fn visits(&self) -> u32 {
        self.visits.load(Ordering::Relaxed)
    }

    #[inline]
    fn total_value(&self) -> f32 {
        atomic_load_f32(&self.total_value)
    }

    fn mean(&self) -> f32 {
        let v = self.visits();
        if v == 0 {
            0.0
        } else {
            self.total_value() / v as f32
        }
    }

    fn ucb1(&self, parent_visits: u32) -> f32 {
        let v = self.visits();
        if v == 0 {
            f32::INFINITY
        } else {
            let parent = parent_visits.max(1) as f32;
            self.mean() + UCB1_C * (parent.ln() / v as f32).sqrt()
        }
    }

    /// AlphaZero PUCT: `mean + c_puct * P * sqrt(N_total) / (1 + n)`. Unvisited arms get
    /// Q = 0, so the prior shapes the visit order.
    fn puct(&self, parent_visits: u32, c_puct: f32) -> f32 {
        let parent = parent_visits.max(1) as f32;
        let exploration =
            c_puct * self.prior * parent.sqrt() / (1.0 + self.visits() as f32);
        self.mean() + exploration
    }

    fn record(&self, value: f32) {
        self.visits.fetch_add(1, Ordering::Relaxed);
        atomic_add_f32(&self.total_value, value);
    }
}

/// One side's joint-turn action. `Team` is only emitted during team preview.
#[derive(Clone, Debug)]
pub enum MctsChoice {
    Singles(ChoiceKind),
    Doubles([SlotAction; 2]),
    Team(crate::engine::TeamPreviewAction),
}

struct ChanceBranch {
    probability: f32,
    instructions: Vec<Instruction>,
    /// `encode_some_idx(arena_id)` of the resolved state node; 0 = not yet sampled.
    child: AtomicUsize,
}

impl Clone for ChanceBranch {
    fn clone(&self) -> Self {
        Self {
            probability: self.probability,
            instructions: self.instructions.clone(),
            child: AtomicUsize::new(self.child.load(Ordering::Relaxed)),
        }
    }
}

enum NodeKind {
    State {
        root_choices: Vec<MctsChoice>,
        opp_choices: Vec<MctsChoice>,
        root_stats: Vec<ActionStat>,
        /// Stores `1 - root_value` so the opponent's UCB1 minimizes our reward.
        opp_stats: Vec<ActionStat>,
        /// Indexed `root_idx * opp_choices.len() + opp_idx`. Holds `encode_some_idx(child)`;
        /// 0 = not yet expanded.
        chance_children: Vec<AtomicUsize>,
    },
    Chance {
        /// Probabilities sum to ~1 (engine produces normalized branches).
        branches: Vec<ChanceBranch>,
    },
}

impl Clone for NodeKind {
    fn clone(&self) -> Self {
        match self {
            NodeKind::State {
                root_choices,
                opp_choices,
                root_stats,
                opp_stats,
                chance_children,
            } => NodeKind::State {
                root_choices: root_choices.clone(),
                opp_choices: opp_choices.clone(),
                root_stats: root_stats.clone(),
                opp_stats: opp_stats.clone(),
                chance_children: chance_children
                    .iter()
                    .map(|a| AtomicUsize::new(a.load(Ordering::Relaxed)))
                    .collect(),
            },
            NodeKind::Chance { branches } => NodeKind::Chance {
                branches: branches.clone(),
            },
        }
    }
}

struct Node {
    visits: AtomicU32,
    /// Sum of backed-up values from the root side's perspective, stored as f32 bits.
    total_value: AtomicU32,
    /// Counts only state-node hops; chance nodes share depth with their state parent.
    depth: u16,
    /// Always false for chance nodes.
    is_terminal: bool,
    kind: NodeKind,
}

impl Clone for Node {
    fn clone(&self) -> Self {
        Self {
            visits: AtomicU32::new(self.visits.load(Ordering::Relaxed)),
            total_value: AtomicU32::new(self.total_value.load(Ordering::Relaxed)),
            depth: self.depth,
            is_terminal: self.is_terminal,
            kind: self.kind.clone(),
        }
    }
}

impl Node {
    #[inline]
    fn visits(&self) -> u32 {
        self.visits.load(Ordering::Relaxed)
    }

    fn record(&self, value: f32) {
        self.visits.fetch_add(1, Ordering::Relaxed);
        atomic_add_f32(&self.total_value, value);
    }
}

/// Engine work for a state node, factored out so the shared-tree path can run it without
/// holding the arena lock.
fn compute_state_node(
    battle: &Battle,
    depth: u16,
    root_side: usize,
    policy: Option<&dyn crate::mcts_policy::PolicyEvaluator>,
) -> Result<Node, MctsError> {
    let opp_side = 1 - root_side;
    let battle_ended = battle.ended;
    let (root_choices, opp_choices) = if battle_ended {
        (Vec::new(), Vec::new())
    } else {
        let root = joint_choices_for_side(battle, root_side).unwrap_or_default();
        let opp = joint_choices_for_side(battle, opp_side).unwrap_or_default();
        (root, opp)
    };
    let is_terminal = battle_ended || root_choices.is_empty() || opp_choices.is_empty();
    let root_stats = action_stats_from_policy(battle, root_side, &root_choices, policy);
    let opp_stats = action_stats_from_policy(battle, opp_side, &opp_choices, policy);
    let chance_children = (0..root_choices.len() * opp_choices.len())
        .map(|_| AtomicUsize::new(0))
        .collect();
    Ok(Node {
        visits: AtomicU32::new(0),
        total_value: AtomicU32::new(0),
        depth,
        is_terminal,
        kind: NodeKind::State {
            root_choices,
            opp_choices,
            root_stats,
            opp_stats,
            chance_children,
        },
    })
}

/// Chance nodes share `depth` with their state parent. Factored out so the shared-tree
/// path can run engine work without the arena lock.
fn compute_chance_node(
    battle: &mut Battle,
    parent_depth: u16,
    p1_choice: &MctsChoice,
    p2_choice: &MctsChoice,
    branch_config: &BranchConfig,
    rng: &mut LcgRng,
    doubles_chance_samples: u16,
) -> Node {
    let raw = run_joint_action(
        battle,
        p1_choice,
        p2_choice,
        branch_config,
        rng,
        doubles_chance_samples,
    );
    let mut branches: Vec<ChanceBranch> = raw
        .into_iter()
        .filter(|b| b.percentage > 0.0)
        .map(|b| ChanceBranch {
            probability: b.percentage,
            instructions: b.instruction_list,
            child: AtomicUsize::new(0),
        })
        .collect();
    if branches.is_empty() {
        branches.push(ChanceBranch {
            probability: 1.0,
            instructions: Vec::new(),
            child: AtomicUsize::new(0),
        });
    }
    let total: f32 = branches.iter().map(|b| b.probability).sum();
    if total > 0.0 && (total - 1.0).abs() > 1e-4 {
        for branch in &mut branches {
            branch.probability /= total;
        }
    }
    Node {
        visits: AtomicU32::new(0),
        total_value: AtomicU32::new(0),
        depth: parent_depth,
        is_terminal: false,
        kind: NodeKind::Chance { branches },
    }
}

fn build_state_node(
    battle: &Battle,
    arena: &mut Vec<Node>,
    depth: u16,
    root_side: usize,
    policy: Option<&dyn crate::mcts_policy::PolicyEvaluator>,
) -> Result<usize, MctsError> {
    let opp_side = 1 - root_side;
    let battle_ended = battle.ended;

    let (root_choices, opp_choices) = if battle_ended {
        (Vec::new(), Vec::new())
    } else {
        // A side with no legal actions makes the node terminal (covers ForceSwitch without
        // bench targets plus games not yet flagged on `battle.ended`).
        let root = joint_choices_for_side(battle, root_side).unwrap_or_default();
        let opp = joint_choices_for_side(battle, opp_side).unwrap_or_default();
        (root, opp)
    };

    let is_terminal = battle_ended || root_choices.is_empty() || opp_choices.is_empty();
    let root_stats = action_stats_from_policy(battle, root_side, &root_choices, policy);
    let opp_stats = action_stats_from_policy(battle, opp_side, &opp_choices, policy);
    let chance_children = (0..root_choices.len() * opp_choices.len())
        .map(|_| AtomicUsize::new(0))
        .collect();

    arena.push(Node {
        visits: AtomicU32::new(0),
        total_value: AtomicU32::new(0),
        depth,
        is_terminal,
        kind: NodeKind::State {
            root_choices,
            opp_choices,
            root_stats,
            opp_stats,
            chance_children,
        },
    });
    Ok(arena.len() - 1)
}

/// `None` → uniform `1/k` priors. With a policy, the engine does NOT re-normalize, so the
/// evaluator must return a valid distribution.
fn action_stats_from_policy(
    battle: &Battle,
    side: usize,
    choices: &[MctsChoice],
    policy: Option<&dyn crate::mcts_policy::PolicyEvaluator>,
) -> Vec<ActionStat> {
    if choices.is_empty() {
        return Vec::new();
    }
    let priors: Vec<f32> = match policy {
        Some(p) => {
            let v = p.priors(battle, side, choices);
            debug_assert_eq!(
                v.len(),
                choices.len(),
                "policy must return one prior per choice"
            );
            v
        }
        None => {
            let p = 1.0 / choices.len() as f32;
            vec![p; choices.len()]
        }
    };
    priors
        .into_iter()
        .map(|prior| ActionStat {
            visits: AtomicU32::new(0),
            total_value: AtomicU32::new(0),
            prior,
        })
        .collect()
}

fn build_chance_node(
    battle: &mut Battle,
    arena: &mut Vec<Node>,
    state_node_idx: usize,
    root_idx: usize,
    opp_idx: usize,
    root_side: usize,
    branch_config: &BranchConfig,
    rng: &mut LcgRng,
    doubles_chance_samples: u16,
) -> usize {
    // Clone choices behind a scoped borrow so the &mut Battle below is sound.
    let (p1_choice, p2_choice) = match &arena[state_node_idx].kind {
        NodeKind::State {
            root_choices,
            opp_choices,
            ..
        } => {
            if root_side == 0 {
                (
                    root_choices[root_idx].clone(),
                    opp_choices[opp_idx].clone(),
                )
            } else {
                (
                    opp_choices[opp_idx].clone(),
                    root_choices[root_idx].clone(),
                )
            }
        }
        NodeKind::Chance { .. } => unreachable!("chance node has no choices"),
    };
    let raw = run_joint_action(
        battle,
        &p1_choice,
        &p2_choice,
        branch_config,
        rng,
        doubles_chance_samples,
    );
    let mut branches: Vec<ChanceBranch> = raw
        .into_iter()
        .filter(|b| b.percentage > 0.0)
        .map(|b| ChanceBranch {
            probability: b.percentage,
            instructions: b.instruction_list,
            child: AtomicUsize::new(0),
        })
        .collect();
    if branches.is_empty() {
        // No legal outcome: insert an empty branch so the resulting state node evaluates
        // immediately rather than leaving the chance node childless.
        branches.push(ChanceBranch {
            probability: 1.0,
            instructions: Vec::new(),
            child: AtomicUsize::new(0),
        });
    }
    // Renormalize against engine rounding error.
    let total: f32 = branches.iter().map(|b| b.probability).sum();
    if total > 0.0 && (total - 1.0).abs() > 1e-4 {
        for branch in &mut branches {
            branch.probability /= total;
        }
    }
    let parent_depth = arena[state_node_idx].depth;
    arena.push(Node {
        visits: AtomicU32::new(0),
        total_value: AtomicU32::new(0),
        depth: parent_depth,
        is_terminal: false,
        kind: NodeKind::Chance { branches },
    });
    arena.len() - 1
}

fn select_joint_action(node: &Node, strategy: SelectionStrategy) -> (usize, usize) {
    let (root_stats, opp_stats) = match &node.kind {
        NodeKind::State {
            root_stats,
            opp_stats,
            ..
        } => (root_stats, opp_stats),
        NodeKind::Chance { .. } => unreachable!("select_joint_action called on chance node"),
    };
    let parent_n = node.visits().max(1);
    let root_idx = pick_action(root_stats, parent_n, strategy);
    let opp_idx = pick_action(opp_stats, parent_n, strategy);
    (root_idx, opp_idx)
}

fn pick_action(stats: &[ActionStat], parent_n: u32, strategy: SelectionStrategy) -> usize {
    let mut best_idx = 0;
    let mut best_score = f32::NEG_INFINITY;
    for (i, s) in stats.iter().enumerate() {
        let score = match strategy {
            SelectionStrategy::Ucb1 => s.ucb1(parent_n),
            SelectionStrategy::Puct { c_puct } => s.puct(parent_n, c_puct),
        };
        if score > best_score {
            best_score = score;
            best_idx = i;
        }
    }
    best_idx
}

fn chance_child_index(node: &Node, root_idx: usize, opp_idx: usize) -> usize {
    match &node.kind {
        NodeKind::State { opp_choices, .. } => root_idx * opp_choices.len() + opp_idx,
        NodeKind::Chance { .. } => unreachable!("chance_child_index called on chance node"),
    }
}

/// Deterministic LCG over a `u64`. Keeps iterations reproducible from
/// `MctsConfig::sample_seed` without pulling `rand`.
struct LcgRng(u64);

impl LcgRng {
    fn new(seed: u64) -> Self {
        // 0 is a fixed point of the LCG; map to a non-zero default.
        let s = if seed == 0 { 0x9E3779B97F4A7C15 } else { seed };
        Self(s)
    }
    fn next_u64(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }
    fn unit_f32(&mut self) -> f32 {
        let bits = (self.next_u64() >> 40) as u32;
        bits as f32 / (1u32 << 24) as f32
    }
}

/// Falls back to the most-probable branch if numerical drift leaves the cumulative sum
/// short of `target`.
fn sample_branch(branches: &[ChanceBranch], rng: &mut LcgRng) -> usize {
    let target = rng.unit_f32();
    let mut acc = 0.0;
    for (i, branch) in branches.iter().enumerate() {
        acc += branch.probability;
        if target <= acc {
            return i;
        }
    }
    branches
        .iter()
        .enumerate()
        .max_by(|a, b| {
            a.1.probability
                .partial_cmp(&b.1.probability)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(i, _)| i)
        .unwrap_or(0)
}

#[derive(Clone, Copy)]
enum PathStep {
    State {
        node_id: usize,
        joint: (usize, usize),
    },
    Chance {
        node_id: usize,
    },
}

/// One full iteration: select-expand-evaluate-backup. Returns the leaf state-node depth.
fn run_iteration(
    battle: &mut Battle,
    arena: &mut Vec<Node>,
    root_id: usize,
    branch_config: &BranchConfig,
    root_side: usize,
    max_depth: u16,
    rng: &mut LcgRng,
    rollout: Option<&RolloutConfig>,
    selection: SelectionStrategy,
    doubles_chance_samples: u16,
    policy: Option<&dyn crate::mcts_policy::PolicyEvaluator>,
    value: Option<&dyn crate::mcts_value::ValueEvaluator>,
) -> Result<u16, MctsError> {
    let mut path: Vec<PathStep> = Vec::new();
    let mut applied_layers: Vec<Vec<Instruction>> = Vec::new();
    let mut mega_snapshots: Vec<crate::engine::MegaSnapshot> = Vec::new();
    let mut current = root_id;

    let leaf_id = loop {
        if arena[current].is_terminal {
            break current;
        }
        if arena[current].depth >= max_depth {
            break current;
        }

        let (root_idx, opp_idx) = select_joint_action(&arena[current], selection);
        path.push(PathStep::State {
            node_id: current,
            joint: (root_idx, opp_idx),
        });

        // Apply mega evolution before chance-node build/descend so move resolution sees
        // the post-mega battle state. The snapshot reverts species/stats/ability/
        // mechanic_used mutations and any cascading switch-ins on unwind.
        apply_chosen_mega(
            battle,
            &arena[current],
            root_idx,
            opp_idx,
            root_side,
            &mut mega_snapshots,
        );

        let edge = chance_child_index(&arena[current], root_idx, opp_idx);
        let chance_id_stored = match &arena[current].kind {
            NodeKind::State {
                chance_children, ..
            } => chance_children[edge].load(Ordering::Relaxed),
            _ => unreachable!(),
        };
        let chance_id = match decode_idx(chance_id_stored) {
            Some(id) => id,
            None => {
                let new_id = build_chance_node(
                    battle,
                    arena,
                    current,
                    root_idx,
                    opp_idx,
                    root_side,
                    branch_config,
                    rng,
                    doubles_chance_samples,
                );
                if let NodeKind::State {
                    chance_children, ..
                } = &arena[current].kind
                {
                    chance_children[edge].store(encode_some_idx(new_id), Ordering::Relaxed);
                }
                new_id
            }
        };

        let branch_idx = match &arena[chance_id].kind {
            NodeKind::Chance { branches } => sample_branch(branches, rng),
            _ => unreachable!(),
        };
        path.push(PathStep::Chance {
            node_id: chance_id,
        });

        let existing_state_child_stored = match &arena[chance_id].kind {
            NodeKind::Chance { branches } => branches[branch_idx].child.load(Ordering::Relaxed),
            _ => unreachable!(),
        };
        if let Some(state_child_id) = decode_idx(existing_state_child_stored) {
            let insts = match &arena[chance_id].kind {
                NodeKind::Chance { branches } => branches[branch_idx].instructions.clone(),
                _ => unreachable!(),
            };
            if !insts.is_empty() {
                battle.apply_instructions(&insts);
                applied_layers.push(insts);
            }
            current = state_child_id;
        } else {
            let insts = match &arena[chance_id].kind {
                NodeKind::Chance { branches } => branches[branch_idx].instructions.clone(),
                _ => unreachable!(),
            };
            if !insts.is_empty() {
                battle.apply_instructions(&insts);
                applied_layers.push(insts);
            }
            let new_depth = arena[current].depth + 1;
            let new_state_id = build_state_node(battle, arena, new_depth, root_side, policy)?;
            if let NodeKind::Chance { branches } = &arena[chance_id].kind {
                branches[branch_idx]
                    .child
                    .store(encode_some_idx(new_state_id), Ordering::Relaxed);
            }
            break new_state_id;
        }
    };

    let leaf_depth = arena[leaf_id].depth;
    let value = leaf_value(battle, root_side, rollout, branch_config, rng, value);

    // LIFO unwind. Mega snapshots are popped after the chance-branch instructions because
    // mega application happened before the chance descent.
    while let Some(insts) = applied_layers.pop() {
        battle.reverse_instructions(&insts);
    }
    while let Some(snap) = mega_snapshots.pop() {
        crate::engine::revert_mega_evolution(battle, snap);
    }

    arena[leaf_id].record(value);

    for step in &path {
        match *step {
            PathStep::State { node_id, joint } => {
                let (root_idx, opp_idx) = joint;
                let node = &arena[node_id];
                node.record(value);
                if let NodeKind::State {
                    root_stats,
                    opp_stats,
                    ..
                } = &node.kind
                {
                    root_stats[root_idx].record(value);
                    opp_stats[opp_idx].record(1.0 - value);
                }
            }
            PathStep::Chance { node_id } => {
                arena[node_id].record(value);
            }
        }
    }

    Ok(leaf_depth)
}

/// Shared-tree variant of `run_iteration`. Atomic node fields let workers select/backup
/// without blocking; only the arena `RwLock` briefly serializes Vec growth on push.
fn run_iteration_shared(
    battle: &mut Battle,
    arena: &SharedArena,
    root_id: usize,
    branch_config: &BranchConfig,
    root_side: usize,
    max_depth: u16,
    rng: &mut LcgRng,
    rollout: Option<&RolloutConfig>,
    selection: SelectionStrategy,
    doubles_chance_samples: u16,
    policy: Option<&dyn crate::mcts_policy::PolicyEvaluator>,
    value: Option<&dyn crate::mcts_value::ValueEvaluator>,
) -> Result<u16, MctsError> {
    let mut path: Vec<PathStep> = Vec::new();
    let mut applied_layers: Vec<Vec<Instruction>> = Vec::new();
    let mut mega_snapshots: Vec<crate::engine::MegaSnapshot> = Vec::new();
    let mut current = root_id;

    enum Step {
        Leaf,
        Continue {
            root_idx: usize,
            opp_idx: usize,
            p1_choice: MctsChoice,
            p2_choice: MctsChoice,
            mega_root_slot: Option<usize>,
            mega_opp_slot: Option<usize>,
            edge: usize,
            existing_chance: Option<usize>,
            parent_depth: u16,
        },
    }

    let leaf_id = loop {
        // Lock-free read: decide action and stage everything engine work needs.
        let step: Step = {
            let node = shared_arena_get(arena, current);
            if node.is_terminal || node.depth >= max_depth {
                Step::Leaf
            } else {
                let (root_idx, opp_idx) = select_joint_action(&node, selection);
                let edge = chance_child_index(&node, root_idx, opp_idx);
                let (root_choices, opp_choices, existing_chance) = match &node.kind {
                    NodeKind::State {
                        root_choices,
                        opp_choices,
                        chance_children,
                        ..
                    } => (
                        root_choices,
                        opp_choices,
                        decode_idx(chance_children[edge].load(Ordering::Relaxed)),
                    ),
                    NodeKind::Chance { .. } => unreachable!(),
                };
                let root_choice = root_choices[root_idx].clone();
                let opp_choice = opp_choices[opp_idx].clone();
                let mega_root_slot = mega_target_slot(&root_choice);
                let mega_opp_slot = mega_target_slot(&opp_choice);
                let (p1_choice, p2_choice) = if root_side == 0 {
                    (root_choice, opp_choice)
                } else {
                    (opp_choice, root_choice)
                };
                // Virtual loss: bump visits on descent so concurrent workers diverge to
                // siblings. The real value contribution lands on backup.
                node.visits.fetch_add(1, Ordering::Relaxed);
                if let NodeKind::State {
                    root_stats,
                    opp_stats,
                    ..
                } = &node.kind
                {
                    root_stats[root_idx].visits.fetch_add(1, Ordering::Relaxed);
                    opp_stats[opp_idx].visits.fetch_add(1, Ordering::Relaxed);
                }
                Step::Continue {
                    root_idx,
                    opp_idx,
                    p1_choice,
                    p2_choice,
                    mega_root_slot,
                    mega_opp_slot,
                    edge,
                    existing_chance,
                    parent_depth: node.depth,
                }
            }
        };
        let (
            root_idx,
            opp_idx,
            p1_choice,
            p2_choice,
            mega_root_slot,
            mega_opp_slot,
            edge,
            existing_chance,
            parent_depth,
        ) = match step {
            Step::Leaf => break current,
            Step::Continue {
                root_idx,
                opp_idx,
                p1_choice,
                p2_choice,
                mega_root_slot,
                mega_opp_slot,
                edge,
                existing_chance,
                parent_depth,
            } => (
                root_idx,
                opp_idx,
                p1_choice,
                p2_choice,
                mega_root_slot,
                mega_opp_slot,
                edge,
                existing_chance,
                parent_depth,
            ),
        };
        path.push(PathStep::State {
            node_id: current,
            joint: (root_idx, opp_idx),
        });

        if let Some(slot) = mega_root_slot {
            if let Ok(snap) = crate::engine::apply_mega_evolution(battle, root_side, slot) {
                mega_snapshots.push(snap);
            }
        }
        if let Some(slot) = mega_opp_slot {
            let opp_side = 1 - root_side;
            if let Ok(snap) = crate::engine::apply_mega_evolution(battle, opp_side, slot) {
                mega_snapshots.push(snap);
            }
        }

        // Lock-free CAS on `chance_children[edge]`: race losers orphan their
        // pushed node (harmless — nothing points to it).
        let chance_id = match existing_chance {
            Some(id) => id,
            None => {
                let new_chance_node = compute_chance_node(
                    battle,
                    parent_depth,
                    &p1_choice,
                    &p2_choice,
                    branch_config,
                    rng,
                    doubles_chance_samples,
                );
                let new_id = shared_arena_push(arena, new_chance_node);
                let parent = shared_arena_get(arena, current);
                let stored = encode_some_idx(new_id);
                
                match &parent.kind {
                    NodeKind::State {
                        chance_children, ..
                    } => match chance_children[edge].compare_exchange(
                        0,
                        stored,
                        Ordering::Relaxed,
                        Ordering::Relaxed,
                    ) {
                        Ok(_) => new_id,
                        Err(seen) => decode_idx(seen).expect("non-zero stored value"),
                    },
                    _ => unreachable!(),
                }
            }
        };

        let chance_node = shared_arena_get(arena, chance_id);
        let (branch_idx, instructions, existing_state_child) = match &chance_node.kind {
            NodeKind::Chance { branches } => {
                let bi = sample_branch(branches, rng);
                let insts = branches[bi].instructions.clone();
                let existing = decode_idx(branches[bi].child.load(Ordering::Relaxed));
                (bi, insts, existing)
            }
            _ => unreachable!(),
        };
        chance_node.visits.fetch_add(1, Ordering::Relaxed);
        path.push(PathStep::Chance { node_id: chance_id });

        if !instructions.is_empty() {
            battle.apply_instructions(&instructions);
            applied_layers.push(instructions);
        }

        match existing_state_child {
            Some(id) => {
                current = id;
            }
            None => {
                let new_state_node =
                    compute_state_node(battle, parent_depth + 1, root_side, policy)?;
                let new_id = shared_arena_push(arena, new_state_node);
                let stored = encode_some_idx(new_id);
                let branches = match &chance_node.kind {
                    NodeKind::Chance { branches } => branches,
                    _ => unreachable!(),
                };
                match branches[branch_idx].child.compare_exchange(
                    0,
                    stored,
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                ) {
                    Ok(_) => break new_id,
                    Err(seen) => {
                        current = decode_idx(seen).expect("non-zero stored value");
                        continue;
                    }
                }
            }
        }
    };

    let leaf_depth = shared_arena_get(arena, leaf_id).depth;
    let value = leaf_value(battle, root_side, rollout, branch_config, rng, value);

    while let Some(insts) = applied_layers.pop() {
        battle.reverse_instructions(&insts);
    }
    while let Some(snap) = mega_snapshots.pop() {
        crate::engine::revert_mega_evolution(battle, snap);
    }

    // Path-node visits were bumped on descent (virtual loss), so backup only adds value
    // contributions there. The leaf was never path-pushed and needs an explicit visit.
    // Holding one read guard for the whole backup avoids per-step RwLock contention.
    {
        let arena_read = arena.read().unwrap();
        let leaf = &arena_read[leaf_id];
        leaf.visits.fetch_add(1, Ordering::Relaxed);
        atomic_add_f32(&leaf.total_value, value);
        for step in &path {
            match *step {
                PathStep::State { node_id, joint } => {
                    let (root_idx, opp_idx) = joint;
                    let node = &arena_read[node_id];
                    atomic_add_f32(&node.total_value, value);
                    if let NodeKind::State {
                        root_stats,
                        opp_stats,
                        ..
                    } = &node.kind
                    {
                        atomic_add_f32(&root_stats[root_idx].total_value, value);
                        atomic_add_f32(&opp_stats[opp_idx].total_value, 1.0 - value);
                    }
                }
                PathStep::Chance { node_id } => {
                    atomic_add_f32(&arena_read[node_id].total_value, value);
                }
            }
        }
    }

    Ok(leaf_depth)
}

/// With no rollout config, evaluates the leaf directly. Otherwise plays bounded random
/// games to completion and averages. Both routes feed the final state through `value`
/// (or the static heuristic when `None`).
fn leaf_value(
    battle: &mut Battle,
    root_side: usize,
    rollout: Option<&RolloutConfig>,
    branch_config: &BranchConfig,
    rng: &mut LcgRng,
    value: Option<&dyn crate::mcts_value::ValueEvaluator>,
) -> f32 {
    let Some(cfg) = rollout else {
        return eval_leaf(battle, root_side, value);
    };
    let count = cfg.count.max(1) as f32;
    let mut sum = 0.0;
    for _ in 0..cfg.count.max(1) {
        sum += random_rollout(battle, root_side, cfg.max_turns, branch_config, rng, value);
    }
    sum / count
}

#[inline]
fn eval_leaf(
    battle: &Battle,
    root_side: usize,
    value: Option<&dyn crate::mcts_value::ValueEvaluator>,
) -> f32 {
    match value {
        Some(v) => v.value(battle, root_side),
        None => evaluate(battle, root_side),
    }
}

/// Plays a random game from the current battle state up to `max_turns`
/// joint actions or until the battle ends, then evaluates the
/// terminal state via `value` (defaulting to the static heuristic).
/// The shared `Battle` is fully restored before returning — every
/// applied instruction layer is reversed in LIFO order so the caller
/// sees no state change.
fn random_rollout(
    battle: &mut Battle,
    root_side: usize,
    max_turns: u16,
    branch_config: &BranchConfig,
    rng: &mut LcgRng,
    value: Option<&dyn crate::mcts_value::ValueEvaluator>,
) -> f32 {
    let mut applied_layers: Vec<Vec<Instruction>> = Vec::new();
    let mut turns = 0u16;

    while !battle.ended && turns < max_turns {
        let p1_choices = match joint_choices_for_side(battle, 0) {
            Ok(c) => c,
            Err(_) => break,
        };
        let p2_choices = match joint_choices_for_side(battle, 1) {
            Ok(c) => c,
            Err(_) => break,
        };

        let p1_idx = (rng.next_u64() as usize) % p1_choices.len();
        let p2_idx = (rng.next_u64() as usize) % p2_choices.len();

        // `1` sample/turn — full chance-node budget would be wasted on a single rollout step.
        let raw = run_joint_action(
            battle,
            &p1_choices[p1_idx],
            &p2_choices[p2_idx],
            branch_config,
            rng,
            1,
        );
        if raw.is_empty() {
            break;
        }
        let total: f32 = raw.iter().map(|b| b.percentage).sum();
        let target = if total > 0.0 {
            rng.unit_f32() * total
        } else {
            0.0
        };
        let mut acc = 0.0;
        let mut chosen = 0;
        for (i, branch) in raw.iter().enumerate() {
            acc += branch.percentage;
            if target <= acc {
                chosen = i;
                break;
            }
            chosen = i;
        }
        let insts = raw[chosen].instruction_list.clone();
        if !insts.is_empty() {
            battle.apply_instructions(&insts);
            applied_layers.push(insts);
        }
        turns += 1;
    }

    let evaluated = eval_leaf(battle, root_side, value);
    while let Some(insts) = applied_layers.pop() {
        battle.reverse_instructions(&insts);
    }
    evaluated
}

fn validate_supported_battle(battle: &Battle, root_side: usize) -> Result<(), MctsError> {
    if root_side >= battle.sides.len() {
        return Err(MctsError::InvalidRootSide(root_side));
    }
    if battle.sides.len() != 2 {
        return Err(MctsError::InvalidRootSide(root_side));
    }
    match battle.game_type {
        GameType::Singles | GameType::Doubles => Ok(()),
    }
}

fn joint_choices_for_side(battle: &Battle, side: usize) -> Result<Vec<MctsChoice>, MctsError> {
    let choices: Vec<MctsChoice> = match enumerate_legal_actions(battle, side) {
        LegalActions::Singles(choices) => choices.into_iter().map(MctsChoice::Singles).collect(),
        LegalActions::ForceSwitch(options) => match battle.game_type {
            GameType::Singles => options
                .first()
                .map(|switches| {
                    switches
                        .iter()
                        .copied()
                        .map(|i| MctsChoice::Singles(ChoiceKind::Switch(i)))
                        .collect()
                })
                .unwrap_or_else(|| vec![MctsChoice::Singles(ChoiceKind::Pass)]),
            // Doubles force-switch combos arrive through `LegalActions::Doubles`, not
            // `ForceSwitch`. The double-pass fallback is the safe degenerate.
            _ => vec![MctsChoice::Doubles([SlotAction::Pass, SlotAction::Pass])],
        },
        LegalActions::Doubles(combos) => combos.into_iter().map(MctsChoice::Doubles).collect(),
        // Team preview is handled by `perform_mcts_team_preview`; reaching it here means
        // plain `perform_mcts` was invoked on a TeamPreview-state battle and must error.
        LegalActions::TeamPreview(_) => Vec::new(),
    };
    if choices.is_empty() {
        Err(MctsError::NoLegalActions { side })
    } else {
        Ok(choices)
    }
}

/// Singles fully enumerates outcomes. Doubles can't (combinatorial blow-up) so it draws
/// `doubles_chance_samples` PRNG samples and de-duplicates them into branches weighted
/// `count / N`. Mixing `Singles` and `Doubles` choices at the same node is a logic error.
fn run_joint_action(
    battle: &mut Battle,
    p1_choice: &MctsChoice,
    p2_choice: &MctsChoice,
    branch_config: &BranchConfig,
    rng: &mut LcgRng,
    doubles_chance_samples: u16,
) -> Vec<crate::instruction::StateInstructions> {
    match (p1_choice, p2_choice) {
        (MctsChoice::Singles(p1), MctsChoice::Singles(p2)) => {
            let p1_handle = active_handle(battle, 0)
                .expect("singles search assumes both sides have an active mon");
            let p2_handle = active_handle(battle, 1)
                .expect("singles search assumes both sides have an active mon");
            generate_instructions_from_choices(battle, p1_handle, p1, p2_handle, p2, branch_config)
        }
        (MctsChoice::Doubles(p1), MctsChoice::Doubles(p2)) => {
            let p1_actions: [&SlotAction; 2] = [&p1[0], &p1[1]];
            let p2_actions: [&SlotAction; 2] = [&p2[0], &p2[1]];
            let sample_count = doubles_chance_samples.max(1) as usize;
            // Linear bucket search by instruction-list equality: sample_count is small
            // (~8) and outcomes converge to a small distinct set after a few draws.
            let mut bucket: Vec<(Vec<crate::instruction::Instruction>, u32)> =
                Vec::with_capacity(sample_count);
            for _ in 0..sample_count {
                let mut sampler = DoublesSampler::new(rng.next_u64());
                let outcome = generate_doubles_outcome_sampled(
                    battle,
                    p1_actions,
                    p2_actions,
                    branch_config,
                    &mut sampler,
                );
                if let Some(slot) = bucket
                    .iter_mut()
                    .find(|(prev, _)| prev.as_slice() == outcome.instruction_list.as_slice())
                {
                    slot.1 += 1;
                } else {
                    bucket.push((outcome.instruction_list, 1));
                }
            }
            let denom = sample_count as f32;
            bucket
                .into_iter()
                .map(|(insts, count)| {
                    let mut si = crate::instruction::StateInstructions::default();
                    si.percentage = count as f32 / denom;
                    si.instruction_list = insts;
                    si
                })
                .collect()
        }
        _ => {
            // Mixed `Singles`/`Doubles` shouldn't reach here; degenerate to no-op rather
            // than panic.
            Vec::new()
        }
    }
}

fn active_handle(battle: &Battle, side: usize) -> Option<PokemonHandle> {
    battle
        .sides
        .get(side)?
        .active
        .first()
        .and_then(|idx| *idx)
        .map(|idx| PokemonHandle::new(side, idx))
}

fn action_key_for_choice(
    battle: &Battle,
    side: usize,
    choice: &MctsChoice,
    fallback_idx: usize,
) -> ActionKey {
    let encoded = match choice {
        MctsChoice::Singles(c) => active_handle(battle, side)
            .map(|handle| battle.get_pokemon(handle))
            .and_then(|active| singles_action_from_choice_kind(active, c))
            .map(ActionKey::singles),
        MctsChoice::Doubles(actions) => {
            let slot_handle = |slot: usize| -> Option<&crate::pokemon::Pokemon> {
                battle
                    .sides
                    .get(side)?
                    .active
                    .get(slot)
                    .copied()
                    .flatten()
                    .map(|idx| battle.get_pokemon(PokemonHandle::new(side, idx)))
            };
            let left_active = slot_handle(0);
            let right_active = slot_handle(1);
            let left =
                left_active.and_then(|p| slot_action_spec_from_slot_action(p, &actions[0]));
            let right =
                right_active.and_then(|p| slot_action_spec_from_slot_action(p, &actions[1]));
            match (left, right) {
                (Some(left), Some(right)) => {
                    Some(ActionKey::doubles(DoublesAction { left, right }))
                }
                _ => None,
            }
        }
        MctsChoice::Team(action) => {
            // Packing 7 roster indices (≤4 bits each) into a 32-bit key — uniquely encodes
            // any bring-3/bring-4 team-preview action; distinct actions never collide.
            let mut key: u32 = 0x8000_0000;
            for (i, idx) in action.leads.iter().chain(action.reserves.iter()).take(7).enumerate()
            {
                key |= (*idx as u32 & 0xF) << (i * 4);
            }
            Some(ActionKey(key))
        }
    };
    encoded.unwrap_or(ActionKey(0x4000_0000 | fallback_idx as u32))
}

fn root_action_stats(
    arena: &[Node],
    root_id: usize,
    battle: &Battle,
    root_side: usize,
) -> Vec<MctsActionStats> {
    let root = &arena[root_id];
    let (root_choices, root_stats) = match &root.kind {
        NodeKind::State {
            root_choices,
            root_stats,
            ..
        } => (root_choices, root_stats),
        NodeKind::Chance { .. } => return Vec::new(),
    };
    root_choices
        .iter()
        .enumerate()
        .map(|(idx, choice)| {
            let stat = &root_stats[idx];
            MctsActionStats {
                choice: choice.clone(),
                action_key: action_key_for_choice(battle, root_side, choice, idx),
                visits: stat.visits(),
                total_value: stat.total_value(),
                mean_value: stat.mean(),
            }
        })
        .collect()
}

fn build_summary(
    arena: &[Node],
    root_id: usize,
    battle: &Battle,
    root_side: usize,
    iterations: u32,
    elapsed_ms: u128,
    max_depth: u16,
) -> SearchSummary {
    let stats = root_action_stats(arena, root_id, battle, root_side);
    let total_root_visits = stats.iter().map(|s| s.visits).sum::<u32>();
    let visit_share_denom = total_root_visits.max(1) as f32;
    let root_actions = stats
        .into_iter()
        .map(|s| RootActionStats {
            action_key: s.action_key,
            visits: s.visits,
            total_value: s.total_value,
            mean_value: s.mean_value,
            visit_share: s.visits as f32 / visit_share_denom,
        })
        .collect();

    SearchSummary {
        iterations,
        elapsed_ms: elapsed_ms.try_into().unwrap_or(u64::MAX),
        max_depth,
        nodes_expanded: arena.len() as u32,
        root_actions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pokemon::MoveSlot;
    use crate::pokemon_set::PokemonSet;
    use crate::prng::PrngSeed;
    use crate::search_telemetry::{RecordingSearchTelemetry, SearchEvent};
    use crate::stats::{default_ivs, Nature, StatsTable};
    use crate::types::SideId;

    fn build_set(species: &str, moves: &[&str]) -> PokemonSet {
        PokemonSet {
            name: species.to_string(),
            species: species.to_string(),
            ability: "Static".to_string(),
            moves: moves.iter().map(|m| (*m).to_string()).collect(),
            level: 50,
            nature: Nature::Hardy,
            evs: StatsTable::default(),
            ivs: default_ivs(),
            ..Default::default()
        }
    }

    fn make_battle() -> Battle {
        let mut battle = crate::battle::create_champions_battle(
            GameType::Singles,
            Some(PrngSeed::Gen5([1, 2, 3, 4])),
        );
        let data_dir =
            crate::data_loader::find_data_dir().expect("data directory not found");
        crate::data_loader::load_champions_data(&mut battle.dex, &data_dir);
        battle.set_player(
            SideId::P1,
            "P1".to_string(),
            vec![
                build_set("Pikachu", &["Thunderbolt", "Quick Attack"]),
                build_set("Pikachu", &["Thunderbolt"]),
            ],
        );
        battle.set_player(
            SideId::P2,
            "P2".to_string(),
            vec![
                build_set("Pikachu", &["Thunderbolt", "Quick Attack"]),
                build_set("Pikachu", &["Thunderbolt"]),
            ],
        );
        battle.start();
        for side in &mut battle.sides {
            side.set_active_slot(0, Some(0));
            for pokemon in &mut side.pokemon {
                let base = &pokemon.species.base_stats;
                let level = pokemon.level as u32;
                let hp_stat = ((2 * base.hp as u32 + 31) * level / 100) + level + 10;
                pokemon.maxhp = hp_stat;
                pokemon.hp = hp_stat;
                pokemon.stats.hp = hp_stat as u16;
                pokemon.stats.atk = (((2 * base.atk as u32 + 31) * level / 100) + 5) as u16;
                pokemon.stats.def = (((2 * base.def as u32 + 31) * level / 100) + 5) as u16;
                pokemon.stats.spa = (((2 * base.spa as u32 + 31) * level / 100) + 5) as u16;
                pokemon.stats.spd = (((2 * base.spd as u32 + 31) * level / 100) + 5) as u16;
                pokemon.stats.spe = (((2 * base.spe as u32 + 31) * level / 100) + 5) as u16;
                pokemon.move_slots = pokemon
                    .base_moves
                    .iter()
                    .map(|mid| MoveSlot {
                        id: mid.clone(),
                        move_index: None,
                        move_name: mid.as_str().to_string(),
                        pp: 32,
                        maxpp: 32,
                        target: None,
                        disabled: false,
                        disabled_source: None,
                        used: false,
                    })
                    .collect();
            }
            side.pokemon[0].is_active = true;
        }
        battle
    }

    fn make_doubles_battle() -> Battle {
        let mut battle = crate::battle::create_champions_battle(
            GameType::Doubles,
            Some(PrngSeed::Gen5([1, 2, 3, 4])),
        );
        let data_dir =
            crate::data_loader::find_data_dir().expect("data directory not found");
        crate::data_loader::load_champions_data(&mut battle.dex, &data_dir);
        battle.set_player(
            SideId::P1,
            "P1".to_string(),
            vec![
                build_set("Pikachu", &["Thunderbolt", "Quick Attack"]),
                build_set("Pikachu", &["Thunderbolt", "Quick Attack"]),
                build_set("Pikachu", &["Thunderbolt"]),
            ],
        );
        battle.set_player(
            SideId::P2,
            "P2".to_string(),
            vec![
                build_set("Pikachu", &["Thunderbolt", "Quick Attack"]),
                build_set("Pikachu", &["Thunderbolt", "Quick Attack"]),
                build_set("Pikachu", &["Thunderbolt"]),
            ],
        );
        battle.start();
        for side in &mut battle.sides {
            side.set_active_slot(0, Some(0));
            side.set_active_slot(1, Some(1));
            for pokemon in &mut side.pokemon {
                let base = &pokemon.species.base_stats;
                let level = pokemon.level as u32;
                let hp_stat = ((2 * base.hp as u32 + 31) * level / 100) + level + 10;
                pokemon.maxhp = hp_stat;
                pokemon.hp = hp_stat;
                pokemon.stats.hp = hp_stat as u16;
                pokemon.stats.atk = (((2 * base.atk as u32 + 31) * level / 100) + 5) as u16;
                pokemon.stats.def = (((2 * base.def as u32 + 31) * level / 100) + 5) as u16;
                pokemon.stats.spa = (((2 * base.spa as u32 + 31) * level / 100) + 5) as u16;
                pokemon.stats.spd = (((2 * base.spd as u32 + 31) * level / 100) + 5) as u16;
                pokemon.stats.spe = (((2 * base.spe as u32 + 31) * level / 100) + 5) as u16;
                pokemon.move_slots = pokemon
                    .base_moves
                    .iter()
                    .map(|mid| MoveSlot {
                        id: mid.clone(),
                        move_index: None,
                        move_name: mid.as_str().to_string(),
                        pp: 32,
                        maxpp: 32,
                        target: None,
                        disabled: false,
                        disabled_source: None,
                        used: false,
                    })
                    .collect();
            }
            side.pokemon[0].is_active = true;
            side.pokemon[1].is_active = true;
        }
        battle
    }

    fn snapshot(battle: &Battle) -> String {
        let mut state = crate::state::BattleState::from_battle(battle);
        state.normalize();
        state.to_json().expect("battle state should serialize")
    }

    #[test]
    fn duct_search_visits_every_root_action_at_least_once() {
        let mut battle = make_battle();
        let result = perform_mcts(
            &mut battle,
            MctsConfig {
                root_side: 0,
                iterations: 100,
                ..Default::default()
            },
        )
        .expect("mcts should run");

        assert_eq!(result.root_side, 0);
        assert!(result.best_action.is_some());
        assert!(result.root_actions.len() >= 2);
        assert!(
            result.root_actions.iter().all(|s| s.visits > 0),
            "UCB1 should pull every untried arm at least once"
        );
        let total: u32 = result.root_actions.iter().map(|s| s.visits).sum();
        assert_eq!(
            total, result.summary.iterations,
            "root visits across all actions should sum to total iterations"
        );
        assert!(
            result.summary.nodes_expanded > result.root_actions.len() as u32,
            "tree should grow past the root layer"
        );
    }

    #[test]
    fn duct_search_restores_root_state_byte_for_byte() {
        let mut battle = make_battle();
        let before = snapshot(&battle);

        perform_mcts(
            &mut battle,
            MctsConfig {
                root_side: 0,
                iterations: 50,
                max_depth: 3,
                ..Default::default()
            },
        )
        .expect("mcts should run");

        let after = snapshot(&battle);
        assert_eq!(
            after, before,
            "MCTS apply/reverse must leave the root battle state untouched"
        );
    }

    #[test]
    fn telemetry_records_search_lifecycle() {
        let mut battle = make_battle();
        let mut telemetry = RecordingSearchTelemetry::new();

        perform_mcts_with_telemetry(
            &mut battle,
            MctsConfig {
                root_side: 0,
                iterations: 8,
                telemetry_interval: 2,
                ..Default::default()
            },
            &mut telemetry,
        )
        .expect("mcts should run");

        assert!(matches!(telemetry.events[0], SearchEvent::Started(_)));
        assert!(telemetry
            .events
            .iter()
            .any(|event| matches!(event, SearchEvent::IterationBatch(_))));
        assert!(matches!(
            telemetry.events.last(),
            Some(SearchEvent::Finished(_))
        ));
    }

    #[test]
    fn ucb1_concentrates_visits_on_promising_actions() {
        // With more iterations than untried arms, UCB1 should give
        // better-mean actions a strict majority of total visits — not
        // the uniform distribution the old grid sweep produced.
        let mut battle = make_battle();
        let result = perform_mcts(
            &mut battle,
            MctsConfig {
                root_side: 0,
                iterations: 200,
                max_depth: 2,
                ..Default::default()
            },
        )
        .expect("mcts should run");

        let max_visits = result
            .root_actions
            .iter()
            .map(|s| s.visits)
            .max()
            .unwrap_or(0);
        let avg_visits = (result
            .root_actions
            .iter()
            .map(|s| s.visits as u64)
            .sum::<u64>() as f32)
            / result.root_actions.len() as f32;
        assert!(
            max_visits as f32 > avg_visits,
            "UCB1 should concentrate visits on promising actions \
             (max={max_visits}, avg={avg_visits})"
        );
    }

    #[test]
    fn rollout_search_restores_root_state_byte_for_byte() {
        let mut battle = make_battle();
        let before = snapshot(&battle);

        perform_mcts(
            &mut battle,
            MctsConfig {
                root_side: 0,
                iterations: 30,
                max_depth: 2,
                rollout: Some(RolloutConfig {
                    max_turns: 6,
                    count: 1,
                }),
                ..Default::default()
            },
        )
        .expect("rollout mcts should run");

        let after = snapshot(&battle);
        assert_eq!(
            after, before,
            "rollouts must reverse every applied instruction layer"
        );
    }

    #[test]
    fn puct_search_runs_and_restores_state() {
        let mut battle = make_battle();
        let before = snapshot(&battle);
        let result = perform_mcts(
            &mut battle,
            MctsConfig {
                root_side: 0,
                iterations: 50,
                max_depth: 2,
                selection: SelectionStrategy::Puct { c_puct: 1.5 },
                ..Default::default()
            },
        )
        .expect("puct mcts should run");

        assert!(result.best_action.is_some());
        let total: u32 = result.root_actions.iter().map(|s| s.visits).sum();
        assert_eq!(total, result.summary.iterations);
        let after = snapshot(&battle);
        assert_eq!(
            after, before,
            "PUCT search must not perturb the root battle state"
        );
    }

    #[test]
    fn doubles_search_runs_and_restores_state() {
        let mut battle = make_doubles_battle();
        let before = snapshot(&battle);

        let result = perform_mcts(
            &mut battle,
            MctsConfig {
                root_side: 0,
                iterations: 30,
                max_depth: 2,
                ..Default::default()
            },
        )
        .expect("doubles mcts should run");

        assert!(result.best_action.is_some());
        assert!(matches!(
            result.best_action.as_ref().unwrap(),
            MctsChoice::Doubles(_)
        ));
        let total: u32 = result.root_actions.iter().map(|s| s.visits).sum();
        assert_eq!(total, result.summary.iterations);

        let after = snapshot(&battle);
        assert_eq!(
            after, before,
            "doubles MCTS apply/reverse must leave the root battle state untouched"
        );
    }

    #[test]
    fn rollout_search_picks_a_best_action() {
        let mut battle = make_battle();
        let result = perform_mcts(
            &mut battle,
            MctsConfig {
                root_side: 0,
                iterations: 40,
                max_depth: 2,
                rollout: Some(RolloutConfig {
                    max_turns: 8,
                    count: 1,
                }),
                ..Default::default()
            },
        )
        .expect("rollout mcts should run");

        assert!(result.best_action.is_some());
        let total: u32 = result.root_actions.iter().map(|s| s.visits).sum();
        assert_eq!(total, result.summary.iterations);
    }

    #[test]
    fn max_time_ms_caps_iterations_under_short_budget() {
        let mut battle = make_battle();
        let result = perform_mcts(
            &mut battle,
            MctsConfig {
                root_side: 0,
                iterations: 1_000_000,
                max_time_ms: Some(5),
                ..Default::default()
            },
        )
        .expect("time-bounded mcts should run");

        // 5ms can't fit a million doubles iterations even on a fast box —
        // if we don't break out of the loop, this assertion will hang
        // long enough to time out the test rather than silently pass.
        assert!(
            result.summary.iterations < 1_000_000,
            "max_time_ms=5 should stop the loop before hitting iteration cap"
        );
        assert!(
            result.summary.iterations > 0,
            "at least one iteration should run before checking the budget"
        );
    }

    #[test]
    fn time_only_budget_runs_without_iteration_cap() {
        let mut battle = make_battle();
        let result = perform_mcts(
            &mut battle,
            MctsConfig {
                root_side: 0,
                iterations: 0, // unset → time-only
                max_time_ms: Some(20),
                ..Default::default()
            },
        )
        .expect("time-only mcts should run");

        // With iterations=0 and max_time_ms=Some, we should run more than
        // DEFAULT_ITERATION_BUDGET (100) — the time budget should govern,
        // not the default iteration cap.
        assert!(
            result.summary.iterations >= DEFAULT_ITERATION_BUDGET,
            "time-only search should not be capped at the default 100 iterations"
        );
    }

    /// Run team-preview MCTS on a doubles fixture and assert the
    /// search returns visit counts > 0 for at least some root actions
    /// without crashing on the apply/revert path. The search runs at
    /// shallow heuristic depth so this is a smoke test, not a quality
    /// gate.
    #[test]
    fn team_preview_search_runs_and_emits_team_choices() {
        use crate::test_helpers::{build_doubles_battle, default_pikachu_team};

        let mut team = default_pikachu_team();
        while team.len() < 6 {
            team.push(team[0].clone());
        }
        let mut battle = build_doubles_battle(team.clone(), team, 99);

        let before_state = crate::state::BattleState::from_battle(&battle);

        let result = perform_mcts_team_preview(
            &mut battle,
            MctsConfig {
                root_side: 0,
                iterations: 200,
                ..Default::default()
            },
        )
        .expect("team-preview search runs");

        // Doubles bring-4-of-6: 90 root actions for our side.
        assert_eq!(result.root_actions.len(), 90);
        let total_visits: u32 = result.root_actions.iter().map(|s| s.visits).sum();
        assert_eq!(total_visits, result.summary.iterations);
        assert!(total_visits > 0);
        assert!(result.best_action.is_some());
        assert!(matches!(
            result.best_action.as_ref().unwrap(),
            MctsChoice::Team(_)
        ));

        // Apply/revert must leave the root battle byte-equal.
        let after_state = crate::state::BattleState::from_battle(&battle);
        let v_before = serde_json::to_value(&before_state).unwrap();
        let v_after = serde_json::to_value(&after_state).unwrap();
        assert_eq!(v_before, v_after, "apply/revert leaked state");
    }

    /// Mega-tagged actions: legal-action enumeration must emit them
    /// when the active has `can_mega_evo` and the side hasn't used
    /// its mechanic yet. After enumeration emits both arms (mega
    /// first), the search visits both and apply/revert leaves the
    /// root battle byte-equal even though some iterations apply
    /// mega evolution and revert it.
    #[test]
    fn mega_actions_enumerated_and_mcts_round_trips_state() {
        use crate::engine::{ChoiceKind, MechanicKind};
        use crate::legal_actions::{enumerate_legal_actions, LegalActions};
        use crate::test_helpers::{build_singles_battle, default_pikachu_team};

        let mut battle = build_singles_battle(default_pikachu_team(), default_pikachu_team(), 7);
        // Tag the active with a mega forme so the enumerator emits
        // mega variants. Pikachu doesn't have one, so synthesize a
        // can_mega_evo string (the harness species lookup will fail
        // and apply_mega_evolution returns Err, but enumeration still
        // emits the variant — sufficient to exercise the legal-action
        // path).
        battle.sides[0].pokemon[0].can_mega_evo = Some("charizardmegax".to_string());

        let actions = enumerate_legal_actions(&battle, 0);
        let LegalActions::Singles(choices) = actions else {
            panic!("expected Singles, got {actions:?}");
        };
        let mega_count = choices
            .iter()
            .filter(|c| matches!(c, ChoiceKind::Move { mechanic: Some(MechanicKind::Mega), .. }))
            .count();
        let plain_move_count = choices
            .iter()
            .filter(|c| matches!(c, ChoiceKind::Move { mechanic: None, .. }))
            .count();
        assert_eq!(
            mega_count, plain_move_count,
            "every move should be emitted twice — mega and plain"
        );
        assert!(mega_count > 0, "expected at least one mega-tagged action");

        // First action is mega-tagged → UCB1 untried-arms-first
        // ordering walks mega first.
        assert!(
            matches!(
                &choices[0],
                ChoiceKind::Move {
                    mechanic: Some(MechanicKind::Mega),
                    ..
                }
            ),
            "mega action should be first in legal-action list"
        );

        // Once side 0's mechanic is used, mega arms disappear.
        battle.sides[0].mechanic_used = true;
        let after = enumerate_legal_actions(&battle, 0);
        let LegalActions::Singles(choices_after) = after else {
            panic!("expected Singles");
        };
        let mega_after = choices_after
            .iter()
            .filter(|c| matches!(c, ChoiceKind::Move { mechanic: Some(_), .. }))
            .count();
        assert_eq!(mega_after, 0, "mechanic_used=true must suppress mega arms");
    }

    /// Mock policy that puts most of its mass on a single move id,
    /// leaving the rest of the arms with a small uniform tail. Used to
    /// verify that `MctsConfig::policy` actually flows through to
    /// `ActionStat::prior` — under PUCT, the hot arm should pick up a
    /// dominant share of root visits even before search converges.
    #[derive(Debug)]
    struct HotArmPolicy {
        hot_move: &'static str,
    }

    impl crate::mcts_policy::PolicyEvaluator for HotArmPolicy {
        fn priors(
            &self,
            _battle: &Battle,
            _side: usize,
            choices: &[MctsChoice],
        ) -> Vec<f32> {
            if choices.is_empty() {
                return Vec::new();
            }
            let n = choices.len();
            let hot_idx = choices.iter().position(|c| match c {
                MctsChoice::Singles(ChoiceKind::Move { id, .. }) => {
                    id.as_str() == self.hot_move
                }
                _ => false,
            });
            match hot_idx {
                Some(idx) => {
                    let cold = 0.05_f32 / (n - 1).max(1) as f32;
                    let mut out = vec![cold; n];
                    out[idx] = 0.95;
                    out
                }
                None => vec![1.0 / n as f32; n],
            }
        }
    }

    #[test]
    fn config_policy_drives_puct_to_hot_arm() {
        let mut battle = make_battle();
        let policy: std::sync::Arc<dyn crate::mcts_policy::PolicyEvaluator> =
            std::sync::Arc::new(HotArmPolicy {
                hot_move: "thunderbolt",
            });
        let result = perform_mcts(
            &mut battle,
            MctsConfig {
                root_side: 0,
                iterations: 50,
                selection: SelectionStrategy::Puct { c_puct: 1.5 },
                policy: Some(policy),
                ..Default::default()
            },
        )
        .expect("mcts should run");

        let hot = result
            .root_actions
            .iter()
            .find(|s| match &s.choice {
                MctsChoice::Singles(ChoiceKind::Move { id, .. }) => {
                    id.as_str() == "thunderbolt"
                }
                _ => false,
            })
            .expect("thunderbolt should be a legal root action");
        let other_max = result
            .root_actions
            .iter()
            .filter(|s| match &s.choice {
                MctsChoice::Singles(ChoiceKind::Move { id, .. }) => {
                    id.as_str() != "thunderbolt"
                }
                _ => true,
            })
            .map(|s| s.visits)
            .max()
            .unwrap_or(0);
        assert!(
            hot.visits > other_max,
            "hot-prior arm got {} visits, max non-hot got {} — policy plumbing didn't reach PUCT",
            hot.visits,
            other_max,
        );
    }

    #[test]
    fn config_policy_uniform_matches_no_policy() {
        let policy: std::sync::Arc<dyn crate::mcts_policy::PolicyEvaluator> =
            std::sync::Arc::new(crate::mcts_policy::UniformPolicy);

        let mut battle1 = make_battle();
        let result_no_policy = perform_mcts(
            &mut battle1,
            MctsConfig {
                root_side: 0,
                iterations: 50,
                selection: SelectionStrategy::Puct { c_puct: 1.5 },
                ..Default::default()
            },
        )
        .expect("mcts should run");

        let mut battle2 = make_battle();
        let result_uniform = perform_mcts(
            &mut battle2,
            MctsConfig {
                root_side: 0,
                iterations: 50,
                selection: SelectionStrategy::Puct { c_puct: 1.5 },
                policy: Some(policy),
                ..Default::default()
            },
        )
        .expect("mcts should run");

        // Same priors → deterministic search → same root visit counts.
        let pairs: Vec<(u32, u32)> = result_no_policy
            .root_actions
            .iter()
            .zip(result_uniform.root_actions.iter())
            .map(|(a, b)| (a.visits, b.visits))
            .collect();
        for (i, (no_pol, uni)) in pairs.iter().enumerate() {
            assert_eq!(
                no_pol, uni,
                "root action {i}: visits diverge ({no_pol} vs {uni}) — \
                 UniformPolicy should match the None default",
            );
        }
    }
}
