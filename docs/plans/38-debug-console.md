# Step 38 · Control play through the Debug Console

Read [shared conventions](CONVENTIONS.md) and the [Phase 4 scope](../phase-4-plans.md). For game code consult the [Bevy version notes](BEVY-0.20-NOTES.md).

**Prerequisites** — 33, 35 and 37.

## Goal

Inspect and change a running World through one rebindable console in either mode.

## Implementation

1. Add help and typed commands to get/set health, body temperature, gravity, local time and Tick rate. Show accepted units and ranges. Support pause, resume and single-step using the existing src/debug_panel.rs controls. Keep the debug readout and console synchronized.
2. Route changes to their owners: movement gravity on the game side, vitals and clock through the worker, Tick pacing through the scheduler. Expose editable vitals in Sandbox without enabling Survival damage. Persist health, temperature and local time. Reset gravity and Tick rate on reopening. Each Tick advances 0.2 simulated seconds.
3. Reject invalid, nonfinite and out-of-range arguments without changing state. Report the applied value after acknowledgement. Handle pause and text focus so typing never digs, flies or selects slots.

## Seams and tests

- Test valid and invalid commands, help, focus capture and read-after-write in both modes. Change time while paused and verify lighting updates without advancing physics.
- Save after changing all five values, reopen and check persistence separately for each. Run equal Tick counts at two rates and compare the simulated result.

## Done when

- [ ] All five controls work in both modes and save/reopen matches the documented persistence rules.
