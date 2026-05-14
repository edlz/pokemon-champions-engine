# champions-engine

A Rust battle simulator and Monte Carlo Tree Search (MCTS) for the
Gen 9 Champions Pokémon format. The engine emits the full
distribution of stochastic outcomes for any `(P1 choice, P2 choice)`
pair, and a DUCT search walks that distribution down a shared tree
to pick a move.

```text
$ cargo run --release --example mcts_sample
depth: 2
root_side: 0
iterations: 100
summary_max_depth: 2
best_action: move thunderbolt

root actions:
- move thunderbolt     visits=34 mean=0.5052
- move quickattack     visits=33 mean=0.5003
- switch 2 (Pikachu)   visits=33 mean=0.4975
```

## Layout

| Path | Purpose |
|---|---|
| `src/` | Battle engine, MCTS search, evaluator |
| `tests/` | Integration tests (engine regressions, instruction symmetry, chance branches, legal actions) |
| `examples/` | `mcts_sample` — runnable end-to-end MCTS demo |
| `data/` | Static dex data loaded at startup (moves, items, abilities, species, learnsets, format rules) |

## Build · run · test

```sh
cargo build --release
cargo run --release --example mcts_sample
cargo test --release
```

The demo builds a singles battle, runs MCTS at two depths, and prints
each root action with its visit count and mean value.

## Engine surface

| Module | What |
|---|---|
| `battle.rs` / `side.rs` / `field.rs` / `pokemon.rs` | Core battle state |
| `instruction.rs` | Apply / reverse instruction stream |
| `engine/` | Branch-generation engine — deterministic + chance branches with apply/reverse symmetry |
| `legal_actions.rs` + `legal_action_cache.rs` | Legal-action enumeration + per-state cache |
| `dex/` | Move / item / ability / species / typechart data |
| `mcts.rs` | UCB1 / PUCT search, chance-node expansion, root-parallel + shared-tree variants |
| `mcts/evaluate.rs` | Heuristic leaf evaluator (in-battle + team-preview) |
| `mcts/policy.rs` + `mcts/value.rs` | Pluggable evaluator traits |
| `prng.rs` | StdRng-backed deterministic PRNG |
| `state.rs` | JSON snapshot / restore |

## MCTS design

The search is **DUCT** (Decoupled UCT) with two node kinds sharing one arena:

- **State** nodes hold two independent UCB1 bandits, one per side.
  Picking each side's UCB1 winner produces a joint action; the
  matching child is a chance node.
- **Chance** nodes hold every stochastic branch the engine emits for
  that joint action (each with its probability and instruction list).
  On a visit, a chance node samples a branch by probability — over
  many iterations, visit mass accumulates in proportion to branch
  weights, integrating the chance distribution by Monte Carlo.

A single mutable `Battle` is walked down the tree via
`apply_instructions` and back up via `reverse_instructions`. The
search never clones state. Backpropagation feeds the root's value
`v` into the root-side bandit and `1 - v` into the opponent's so each
side maximizes its own perceived reward.

## Evaluator

`mcts/evaluate.rs` is a deterministic heuristic that returns a value
in `[0, 1]` from the root side's POV:

- Terminal: `1.0` win / `0.0` loss / `0.5` draw.
- Otherwise: per-side scores normalized via
  `perspective / (perspective + opponent)`.

Each side aggregates:

- **Per-pokemon score**: `20 + 80 × hp_fraction`, plus a small active
  bonus, boost score, item-held bump, and status penalty
  (Brn/Par/Psn `−6`, Tox `−8`, Slp/Frz `−10`).
- **Side conditions**: screens `+2`, Tailwind / Aurora Veil `+3`,
  hazards `−1.5..−2`.
- **Active matchup**: best STAB-type effectiveness vs. opp active
  types (4×: `+10`, 2×: `+5`, 0.5×: `−3`, 0.25×: `−6`, immune: `−12`).

The team-preview variant adds offensive move coverage, defensive
pressure, speed-pair edges, and STAB-typed bench backup, then runs
the score difference through a sigmoid so MCTS has signal to
differentiate on at game start when both boards are intact.

## License

MIT.
