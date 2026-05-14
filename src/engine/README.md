# Rust Engine Layout

The canonical Rust engine module path is `champions_engine::engine`. There are no public
module aliases for the engine.

The source tree is organized by concern:

- `core/` — shared config, branching primitives, choice types, IDs, and
  execution context helpers
- `combat/` — targeting, accuracy, protect, grounding, modifiers, damage
  calculation, weather, and terrain combat interactions
- `effects/` — abilities, items, statuses, forms, HP helpers, PP, paradox, and
  suppression-linked behavior
- `flow/` — turn execution order, prechecks, move flow, switching, singles and
  doubles orchestration, and end-of-turn handling
- `state/` — read-after-write helpers used to reason about branch-local state

High-signal entry points:

- `mod.rs` — public engine surface and top-level orchestration
- `flow/singles.rs` — singles turn generation flow
- `flow/doubles.rs` — doubles queue execution flow
- `flow/end_turn.rs` — end-of-turn sequencing
- `state/state_after.rs` — branch-local state reconstruction helpers
