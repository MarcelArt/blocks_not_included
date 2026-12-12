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

Measured on 2026-12-12 on this laptop (GTX 1650, NVIDIA through `prime-run`), development builds, in a 1920 × 1080 window (the player's own setting) with vsync off and `WinitSettings::continuous()`. Each run opened a new Sandbox World from World Seed 53053, held the camera still, built the scene through `SimBridge` Edits, waited 30 s and recorded `Time<Real>` deltas for 10 s.

**The scene**, from the spawn's feet Cell, with the camera at (−6.5, 5.5, 0.5) looking at (12.5, 2, 1.5):

- A Granite floor at y = −1, cleared to air above, 37 × 25 m.
- A Granite ledge 6 m high with a channel on top. A 3 × 3 Water source on its lip is refilled to full every 0.2 s, and pours into a pool sunk 3 m into the floor. The pool fills and floods the floor within about 30 s.
- 3 × 3 full Cells of Water at 365 K in a Granite cup, warmed by 20 K every 0.2 s for 2 s. They boil into a Steam plume that rises past the top of the view.
- A Granite cup 2 Cells deep holding 32 Cells of Carbon Dioxide at one atmosphere. It stays put: every Cell still held 1,980 g after 20 s.
- Every configuration ran in alternating rounds, in reversed order each round. The step 44 build and "all effects on" ran in 8 rounds: the plan's three, then three more, then two. Every other configuration ran in 3.
- **Discarded runs.** A run was dropped when its median frame sat over 2 ms above its configuration's median: one `clouds 0` run and two `clouds 0` + no prepass runs, 3 of 57. The whole distribution shifted in each, so something else was loading the laptop at the time.

| Configuration | Mean frame (ms) | Frames > 16.7 ms per 10 s | Cloud volumes |
|---|---|---|---|
| Step 44 baseline | 15.49 (14.55–16.69) | 256 (207–314) | 0 |
| All effects on (64 m) | 15.36 (14.91–15.83) | 121 (73–165) | 46 |
| `glide 0` | 15.11 (14.82–15.37) | 106 (83–123) | 46 |
| `rain 0` | 14.96 (14.77–15.26) | 88 (84–94) | 46 |
| `slopes 0` | 15.32 (15.19–15.50) | 143 (138–153) | 46 |
| `swirls 0` | 15.34 (15.18–15.62) | 130 (88–173) | 46 |
| `clouds 0` | 12.87 (12.61–13.08) | 64 (41–88) | 0 |
| `fog 0` | 15.17 (15.06–15.32) | 126 (91–149) | 46 |
| `cloud_distance 32` | 13.08 (12.88–13.24) | 66 (43–80) | 12 |
| `clouds 0` and no `DepthPrepass` (extra) | 12.74 (12.18–13.18) | 59 (34–76) | 0 |
| Eye in the CO₂ pocket (worst case) | 68.40 (66.39–69.62) | every frame (about 146) | 66 |
| Eye in CO₂, `cloud_distance 32` (extra) | 46.80 (46.61–47.03) | every frame | 17 |
| Eye in CO₂, `clouds 0` (extra) | 13.62 (12.83–14.83) | 100 (48–158) | 0 |

Means are over runs, with the range of runs in brackets.

- **Budget.** With every effect on and the shipped defaults, the mean frame is 0.13 ms below the step 44 build's, well inside the 2 ms allowed. Frames over 16.7 ms are less than half as common as in step 44.
- **Where it goes.** Clouds are nearly all of Phase 5's cost here: `clouds 0` saves 2.5 ms, and `cloud_distance 32` saves 2.3 ms. Every other switch moves the mean by 0.4 ms or less, within the spread between runs. `DepthPrepass` costs about 0.1 ms.
  - Without clouds this build runs 2.6 ms faster than step 44. Step 44 still meshed the Steam plume as tinted faces every Tick, which most likely cost about what the clouds cost now. They also made long frames twice as common: the 95th percentile frame was about 22 ms there and 18.5 ms here.
- **The worst case is over budget.** The eye was held in Carbon Dioxide by refilling the 27 Cells around it every 0.2 s, with the camera where it is in every other run. Oxygen then fills every volume in reach.
  - Oxygen is too faint for a ray ever to stop early: transmittance stays above 0.01 over the whole 64 m. So every pixel marches the full reach: 68 ms a frame, and still 46.8 ms at 32 m.
  - At the tuned Oxygen tint these clouds are barely visible, and the CO₂ view fog hides most of the scene beyond 30 m anyway.
- **Tuning applied:** none. The budget held with the defaults, so step 3 of the design stopped before its first item. `cloud_distance` stays at 64 m. Its fallback to 32 m would save 2.3 ms here, but takes the worst case only from 68 ms to 46.8 ms. The listed cuts can't bring the worst case near budget; that needs a change to how clouds march faint gas, which is beyond this step.

### Look check

Checked with the harness at fixed views. Screenshots were compared with the same effect off, taken at the same time after building the scene. Render distance still fills at about 4 Chunks a second in this scene, so an earlier screenshot can lack the far hills.

- **Oxygen haze outdoors: retuned.** At tint 0.005 it read as a fog bank. A hillside about 50 m away, which the exponential fog should hide by about 17% (1.58 kg of Oxygen at the eye), went from (58, 52, 47) to (142, 149, 157): nearly the fully fogged colour. Against the sky, which isn't fogged, the hills turned into a pale wall.
  - Tint 0.002 still washed the hills out. At **0.001** they keep their colour under a light haze that deepens with distance.
  - `assets/elements.ron` ships Oxygen at 0.001. The shipped-value test `every_fluid_is_tinted_in_the_shipped_file` and the view-fog tests' copy of the shipped table follow it. The frame cost doesn't depend on tint: the last two rounds of step 44 and all-on runs used 0.001 and fell within the earlier spread.
  - Oxygen clouds, seen from inside another gas, are now five times fainter too.
- **CO₂ as a dark haze from outside: doesn't hold, waiting on the human.** Seen from outside, the cup of CO₂ barely changes the picture.
  - Clouds are drawn unlit, in the gas's colour × daylight. CO₂'s colour, 0.1 grey, is about as bright as shaded Granite, so in shade it lightens rather than darkens: (71, 74, 85) with clouds off, (77, 79, 87) at tint 0.12, (83, 84, 89) at tint 0.3.
  - No tint makes it read dark. A darker colour does: at 0.02 grey and tint 0.12, the same pixel went to (66, 69, 78), and the shaded cup reads a little darker.
  - The step allows retuning tints and Magma's Viscosity only. The colour also sets CO₂'s Element Overlay swatch and its view fog, so it is left at 0.1 for the human to decide.
- **Steam is white: holds.** The plume's dense core is neutral (194, 194, 195), the brightest thing in view apart from the sky. That is as white as tone mapping lets an unlit colour of 0.95 show.
- **Magma's crust is thicker than Water's sheet: holds, modestly.** One Cell of each was placed on a raised Bedrock floor, the Magma at 1,900 K over Bedrock at 1,300 K so it stayed molten.
  - After 40 s, Magma had settled at 180–204 kg a Cell, 7–8% of its 2,600 kg Capacity, and draws as a distinct orange slab.
  - Water had thinned to 7–10 kg a Cell, about 1%, and is drawn at the 5% floor as a film.
  - Magma's edge advances only from a Cell holding at least 10% of Capacity more than its neighbour, so the crust settles below 10% deep. Step 45's README row says "at least 10%"; here it settled at 7–8%. Viscosity is unchanged.

### Found while measuring

- **Rain off this lip is faint.** Even with the source on the lip, each Falling Cell holds well under a quarter of a Cell. Rain is then drawn in its sparsest band, faint streaks against the rock; with `rain 0` the same pour shows as thin plates about 1.5 m apart.
- **White triangles.** Bright white triangles show on steep slope faces at the lip and in the pool, most likely the sun glinting off them. Not looked into.
- **The scene overloads the simulation.** Ticks take 175–425 ms against their 200 ms, and run at 3–4 a second. Both builds share this load, since Viscosity leaves Water unchanged.
- **Uninvited water.** A thin sheet of Water crosses the cleared floor even without the source, most likely from terrain outside it.

## Done when

- [x] The results table is filled in for every configuration in design 2, measured by alternating runs.
- [x] With every effect on and the tuned defaults, the mean frame time is at most 2 ms above the step 44 baseline, and frames over 16.7 ms are no more common than the baseline's.
- [ ] Any tuning (defaults, tints, Viscosity) is committed, with its tests updated. _Oxygen's tint and its tests are changed, not yet committed._
- [ ] The look check in design 4 holds in game. _Oxygen (after retuning), Steam and Magma hold. CO₂ doesn't read as a dark haze, and no tint can fix that: the human decides on its colour._
- [x] The measuring harness is removed.
- [x] A "Found in step 53" section in `BEVY-0.20-NOTES.md` records what dominated the cost.
- [ ] The README row for step 53 reads **done**. _It waits on the CO₂ look check._
