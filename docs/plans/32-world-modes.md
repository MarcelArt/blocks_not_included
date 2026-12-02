# Step 32 · Choose a Game Mode at World creation

Read [shared conventions](CONVENTIONS.md) and the [Phase 4 scope](../phase-4-plans.md). For game code consult the [Bevy version notes](BEVY-0.20-NOTES.md).

**Prerequisites** — 31.

## Goal

Start and resume distinct Sandbox and Survival Worlds.

## Implementation

1. Extend the saved GameMode and pass the New Game choice through src/menu, src/session.rs and worker startup. Keep the original spawn as the respawn destination across saves. Existing compatible Worlds open as Sandbox.
2. In src/player gate flight by mode at the action handler and at restore. Keep walking, swimming and existing collision behavior. Establish a worker-owned Survival state saved at the same boundary as the Cells (ADR 0003 and 0005). Later steps extend this record. Keep snapshots read-only on the game side.
3. Version or default added save fields explicitly in src/saves. Preserve the current incompatibility handling for formats that already predate wrapped Planets.

## Seams and tests

- In tests/lifecycle.rs create each mode from New Game, save, quit and reopen. In tests/world_store.rs load a pre-Phase-4 wrapped Sandbox fixture and verify terrain, pose and Tick.
- Exercise the same flight binding in both modes after load.

## Done when

- [x] Both modes start through the menu, restore independently and enforce their movement rules.
