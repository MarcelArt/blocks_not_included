# Step 38 · Control play through the Debug Console

Read [shared conventions](CONVENTIONS.md) and the [Phase 4 scope](../phase-4-plans.md). For game code consult the [Bevy version notes](BEVY-0.20-NOTES.md).

**Prerequisites** — 33, 35 and 37.

## Goal

Inspect and change a running World through one rebindable console in either mode.

## Implementation

1. Add help and typed commands to get/set health, body temperature, gravity, local time and Tick rate. Show accepted units and ranges. Support pause, resume and single-step using the existing src/debug_panel.rs controls. Keep the debug readout and console synchronized.
2. Route changes to their owners: movement gravity on the game side, vitals and clock through the worker, Tick pacing through the scheduler. Expose editable vitals in Sandbox without enabling Survival damage. Persist health, temperature and local time. Reset gravity and Tick rate on reopening. Each Tick advances 0.2 simulated seconds.
3. Reject invalid, nonfinite and out-of-range arguments without changing state. Report the applied value after acknowledgement. Handle pause and text focus so typing never digs, flies or selects slots.

## Using the console

Press Backquote to open the console and Esc to close it. The shortcut is listed under Debug Console in Settings. Type `help` for units and ranges. For example, `pause`, `set time 18:00`, `get time`, and `step` let you inspect dusk one Tick at a time. The pause menu still freezes the whole World.

Health, body temperature and local time are saved in both modes. Gravity starts each session at 25 m/s² and the scheduler targets 5 Ticks/s. Changing the target changes wall-clock pacing. Each completed Tick still represents 0.2 simulated seconds.

## Seams and tests

- Test valid and invalid commands, help, focus capture and read-after-write in both modes. Change time while paused and verify lighting updates without advancing physics.
- Save after changing all five values, reopen and check persistence separately for each. Run equal Tick counts at two rates and compare the simulated result.

## Done when

- [x] All five controls work in both modes and save/reopen matches the documented persistence rules.
