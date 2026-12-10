# Step 53 · Hold fluid visuals to the frame budget

Read [shared conventions](CONVENTIONS.md) and [Bevy 0.20 notes](BEVY-0.20-NOTES.md), especially "Measuring frame time on this laptop" under step 13. Index: [Phase 5](README.md#phase-5--fluid-visuals-and-viscosity).

**Prerequisites**: steps 45–52.

## Goal

Measure what Phase 5 costs and bring it within budget. In steady play, with a waterfall (rain and swirls), a Steam cloud and a Carbon Dioxide pocket in view, the mean frame time with every fluid effect on may grow by at most 2 ms over the step 44 build. Frames over 16.7 ms may not become more common than in that build.

Record the results in this file. Tune the defaults, and the starting tints if they read wrong, until the budget and the in-game look both hold. The step ends with measured numbers and any tuning committed. New effects and new optimisations beyond the tuning listed below are out of scope.

## Starting point

- **Console switches** (steps 46–52): `glide`, `rain`, `slopes`, `swirls`, `clouds`, `cloud_distance` and `fog` turn each effect off, or shorten it, at run time.
- **`DepthPrepass`** sits on the player camera (step 50, `src/player/mod.rs`). Removing it means building the game without it.
- **Per-step reports** in steps 50 and 51 give first figures for clouds and for the prepass.
- **Baseline.** The step 44 build: `git worktree add ../bni-step44 <step-44 commit>`, then `cargo build`.
- **Measuring.** Step 13's method in [13-fluid-rendering.md](13-fluid-rendering.md): alternate builds, run with `WinitSettings::continuous()`, and wait about 30 s after spawn before measuring. Steps 46 and 50 noted the cost drivers: meshing CPU competing with the main thread, and raymarch cost on the GPU.

## Design

1. **A fixed scene.** Write a temporary measuring harness, as step 13 did, and remove it afterwards. It makes a Sandbox World from a fixed World Seed and places the player at a fixed position and view. Through `SimBridge` Edits it builds:
   - a 3 × 3 Water source pouring off a 6 m ledge into a pool (rain, swirls and slopes);
   - a 3 × 3 patch of Water boiled into a Steam cloud in view (clouds and drift);
   - a Carbon Dioxide pocket in view.

   It waits 30 s, then records frame times for 10 s, by the existing frame-time diagnostics or by `Time` deltas.

2. **Runs to make.** For each configuration, take at least three alternating 10 s runs. Report the mean frame time and the count of frames over 16.7 ms:
   - the step 44 build (baseline);
   - all effects on;
   - each effect off in turn (`glide 0`, `rain 0`, `slopes 0`, `swirls 0`, `clouds 0`, `fog 0`);
   - `cloud_distance 32`;
   - the eye inside the CO₂ pocket, where Oxygen clouds fill the reach. This is the worst case for clouds.

3. **Tuning if over budget.** Apply in this order, re-measuring after each, and stop as soon as it fits:
   1. Lower the default `cloud_distance` to 32 m (the agreed fallback).
   2. Raise the cloud march step from 0.5 m to 0.75 m.
   3. Cap cloud builds at 4 starts a frame instead of 8, so they compete less with Chunk meshing (`MESHING_STARTS_PER_FRAME`).
   4. Cap swirls at 128.

   If it still doesn't fit, stop and report to the human with the measurements. Further cuts change the agreed look.

4. **Look check.** With the tuned defaults, confirm in game:
   - The Oxygen haze outdoors is subtle, not a fog bank.
   - CO₂ reads as a dark haze from outside.
   - Steam is clearly white.
   - Magma's crust is visibly thicker than Water's sheet.

   If a tint or Magma's Viscosity reads wrong, retune it in `assets/elements.ron` (hot reload) and update the shipped-value tests in `crates/sim/tests/elements.rs` to match.

## Tests

No new automated tests, apart from the shipped-value tests updated by any retuning. `cargo test --workspace` and `cargo clippy --workspace --all-targets` must stay clean.

The measurement is the test: setup (design 1), action (design 2), and expected result (the budget in the Goal). Record it below.

## Results

_To be filled in by the implementer:_

| Configuration | Mean frame (ms) | Frames > 16.7 ms per 10 s |
|---|---|---|
| Step 44 baseline | | |
| All effects on | | |
| … | | |

Tuning applied:

## Done when

- [ ] The results table is filled in for every configuration in design 2, measured by alternating runs.
- [ ] With every effect on and the tuned defaults, the mean frame time is at most 2 ms above the step 44 baseline, and frames over 16.7 ms are no more common than the baseline's.
- [ ] Any tuning (defaults, tints, Viscosity) is committed, with its tests updated.
- [ ] The look check in design 4 holds in game.
- [ ] The measuring harness is removed.
- [ ] A "Found in step 53" section in `BEVY-0.20-NOTES.md` records what dominated the cost.
- [ ] The README row for step 53 reads **done**.
