# Step 54 · March faint gas cheaply

Read [shared conventions](CONVENTIONS.md) and [Bevy 0.20 notes](BEVY-0.20-NOTES.md), especially "Found in step 53". Index: [Phase 5](README.md#phase-5--fluid-visuals-and-viscosity).

**Prerequisites**:

- Step 50: cloud volumes, `cloud_texels`, `CloudMaterial` and `assets/shaders/clouds.wesl`.
- Step 51: `build_cloud`, the `previous` texture and the drift texture.
- Step 53: the measurements this step improves on, and Oxygen's tint of 0.001.

## Goal

Step 53 found one case far over the frame budget:

- **The case.** With the eyes in any gas but Oxygen, Oxygen fills every cloud volume within `cloud_distance`. With the eyes in the CO₂ pocket of step 53's scene, frames took 68.4 ms, against 13.6 ms with `clouds 0`.
- **The cause.** Oxygen at tint 0.001 hides at most about 6% along any ray, so no ray ever becomes opaque enough to stop early. Every pixel marches the whole reach at 0.5 m. Each sample takes five texture reads and three to six octaves of value noise (six where the gas drifts), for billows nobody can see in a haze that faint.

This step draws a **faint** cloud cheaply: one whose every texel, now and a Tick ago, is at most 0.2% opaque per metre.

- **How.** A faint cloud is marched in 4 m steps, without billows or drift.
- **The target.** With the eyes in the CO₂ pocket of step 53's scene, the mean frame time is at most 3 ms above the same view with `clouds 0`: about 16.6 ms, near 60 frames a second.
- **What must not change.** Steady play keeps step 53's frame time, within 0.5 ms. The Oxygen haze seen from inside CO₂ looks the same as in the step 53 build.

Nothing changes for any cloud that isn't faint. With the shipped Element table, only Oxygen is ever faint. New effects, a lower-resolution cloud pass and changes to which gases are visible are out of scope.

## Starting point

- [src/render/clouds.rs](../../src/render/clouds.rs):
  - `cloud_texels` stores each texel's A as the cube root of its opacity per metre, as a byte.
  - `build_cloud(now, before, looks, hidden)` returns a `CloudBuild { now, before, drift }`. `Before::Same` reuses the texels of now.
  - `finish_building` puts a build's textures and `glide` on a new or existing `CloudMaterial`.
  - `CloudMaterial` binds textures and samplers 0–1 and 3–6 and uniforms 2 (`params`) and 7 (`glide`). Binding 8 is free.
- [assets/shaders/clouds.wesl](../../assets/shaders/clouds.wesl): `STEP` (0.5 m) sets the sample spacing, the jitter's lattice and the exponent of `step_alpha`. Each sample reads `blended` (2 textures), `own` (2 `textureLoad`s), `drift` (1 texture) and `drifting_billows` (two copies of `billows`, three octaves each).
- [src/render/view_fog.rs](../../src/render/view_fog.rs): `fog_for(fluid, elements)` gives the view fog's colour and density for the eyes' fluid. Fallback 1 uses it.
- [src/render/test_support.rs](../../src/render/test_support.rs): `elements()` still gives Oxygen tint 0.005, while the shipped file now says 0.001. Setting it to 0.001 keeps all 193 game unit tests passing: this was checked while writing this plan.
- Measuring: step 53's Results describe the scene, the camera, the harness and the alternating-runs method. Its harness was removed, so write a new temporary one from that description, and remove it again at the end.

Files to modify: `src/render/clouds.rs`, `assets/shaders/clouds.wesl`, `src/render/test_support.rs`, plus `src/render/view_fog.rs` only if fallback 1 is needed.

## Design

1. **What is faint** (`clouds.rs`, pure).

   ```rust
   /// The most opaque a faint cloud's gas may be, per metre. Along the longest path through a
   /// volume, its diagonal of 32√3 ≈ 55.4 m, that hides at most 1 − 0.998^55.4 ≈ 10.5%: too
   /// little for billows to show.
   pub const FAINT_OPACITY: f32 = 0.002;

   /// Whether every texel of each of `textures` is at most [`FAINT_OPACITY`] opaque. A holds
   /// the cube root of the opacity, so this holds for A ≤ 32: (32 / 255)³ ≈ 0.00198, and
   /// (33 / 255)³ ≈ 0.00217.
   pub fn is_faint(textures: &[&[u8]]) -> bool
   ```

   Oxygen at the shipped tint is faint at any Mass. Its opacity peaks at 0.001 per metre from two atmospheres up (A = 26), so a volume of it hides at most about 5.7%. Steam, Carbon Dioxide and Hydrogen are faint only below about a gram a Cell: CO₂, for one, needs 0.12 × √(m ÷ 3,960) ≤ 0.002, so m ≤ 1.1 g.

2. **Building** (`clouds.rs`). `CloudBuild` gains `pub faint: bool`. `build_cloud` sets it from `is_faint` over the texels now and a Tick ago, leaving out a side that is `None`.
   - **No drift for a faint build.** A faint build doesn't call `drift_texels`: its `drift` is `None`, which `build_textures` already turns into the `still` image. This also saves the building of every Oxygen volume on the CPU.
   - **Both snapshots count.** The cloud blends from a Tick ago to now, so a volume whose Steam has just left stays on the full march until the Tick after.

3. **The material** (`clouds.rs`). `CloudMaterial` gains a field:

   ```rust
   /// x: metres between samples, [`STEP_M`] or [`FAINT_STEP_M`]; y: 1 to billow and drift, 0
   /// for a faint cloud; z, w unused.
   #[uniform(8)]
   pub march: Vec4,
   ```

   - **Constants.** `STEP_M = 0.5` (today's `STEP`) and `FAINT_STEP_M = 4.0`.
   - **Choosing.** A pure `fn march_for(faint: bool) -> Vec4` gives `(4.0, 0.0, 0.0, 0.0)` for a faint cloud and `(0.5, 1.0, 0.0, 0.0)` otherwise.
   - **Setting it.** `finish_building` sets `march` from each build, on a new material and an existing one alike, beside `glide`.

4. **The shader** (`clouds.wesl`).
   - **Binding.** Declare `@group(constants::MATERIAL_BIND_GROUP) @binding(8) var<uniform> march: vec4<f32>;`. Read `let step = march.x;` once, and use it wherever `STEP` is used today: the jitter's lattice, `t += step`, and the exponent in `step_alpha`.
   - **Billows only when wanted.** Wrap the `own`/`thin` loads, the drift sample and `drifting_billows` in `if march.y > 0.5 { … }`. A faint sample is then `blended` and the cube of its A, faded with distance.
   - **Control flow.** `march` is the same for every fragment of a draw, so the branch is uniform. `textureSampleLevel` doesn't need that, but keep it that way.
   - **Lattices.** Volumes keep sampling on lattices fixed along the ray, so a faint volume beside a full one neither doubles nor misses a stretch.
   - **Edge error.** Each volume may count up to one step more or less of its own segment. At 4 m and at most 0.2% per metre, that is at most 1 − 0.998⁴ ≈ 0.8% opacity: invisible.
   - **Loop bound.** `MAX_STEPS` (112) stays: a faint volume needs at most 14 steps.

5. **Measuring** (temporary harness, then removed). Build the step 53 build and this one as separate binaries, as step 53 did, and alternate them over at least three rounds. Configurations:
   - steady play, every effect on;
   - the eyes in the CO₂ pocket;
   - the eyes in the CO₂ pocket with `clouds 0`. This one is the reference for the target.

   Record each configuration's mean frame time and frames over 16.7 ms per 10 s, as in step 53's table.

6. **If the target isn't met**, apply these in order, re-measuring after each, and stop as soon as it fits:
   1. **Reach no further than the view fog lets show.** While `fog` is on, clouds reach `reach_through_fog(cloud_distance, fog_for(eye, elements))` instead of `cloud_distance`. That is how far the eyes' view fog leaves 2% of what lies beyond, −ln 0.02 ÷ its density, and never less than 16 m.
      - `follow_reach` and `set_cloud_params` both use it, so the fade ends where the reach does.
      - With the eyes in one atmosphere of CO₂ this gives 44.1 m, and with them in Oxygen it is `cloud_distance` itself (about 5,500 m by the formula).
      - It shrinks the CO₂ case's volumes to roughly (44 ÷ 64)³ ≈ a third.
   2. **Raise `FAINT_STEP_M` to 8 m.**
   3. **Stop and report** to the human with the measurements.

7. **Look check.** Take screenshots of the same view, at the same time after building the scene, from the step 53 build and this one:
   - **Eyes in the CO₂ pocket.** The haze looks the same. Sampled sky and terrain pixels differ by at most 3 levels per channel.
   - **Steady play.** The Steam plume and the CO₂ cup look the same: neither is faint, so nothing about them changed.

### Considered, not chosen

- **Not drawing Oxygen, or any gas below some tint, as cloud.** This is the cheapest option, but it drops step 50's agreed "every gas is visible". If the human prefers it, it replaces this step.
- **A longer step for every cloud.** It would coarsen the Steam and CO₂ billows in steady play, which is already within budget.
- **Fewer billow octaves.** That saves at most half the noise, and none of the texture reads. It isn't enough to bring 68 ms down to about 16.
- **Drawing clouds at half resolution and scaling up.** That needs a render pass of its own, which the Bevy notes advise against.

## Tests

Run `cargo test -p blocks_not_included --lib`, then `cargo test --workspace` and `cargo clippy --workspace --all-targets`.

First, set `test_support::elements()`'s Oxygen to the shipped tint, 0.001. Every existing test still passes.

In `src/render/clouds.rs`:

1. **`oxygen_at_the_shipped_tint_is_faint`**:
   - Setup: a neighbourhood all of Oxygen at 1,430 g (one atmosphere). Then the same at 2,860 g.
   - Expected: `cloud_texels` gives texels that `is_faint` accepts, at both Masses.
   - Worked example: one atmosphere is 0.001 × √0.5 ≈ 0.000707 per metre, so A = round(∛0.000707 × 255) = round(22.7) = 23, which is at most 32. Two atmospheres is 0.001, and ∛0.001 × 255 = 25.5, so A is 25 or 26 depending on rounding. Assert faintness, not the byte.
2. **`one_cell_of_steam_makes_a_cloud_not_faint`**:
   - Setup: the same Oxygen, with Steam at 600 g at (3, 4, 5).
   - Expected: not faint. That texel's A is 143, as step 50's test 6 found, far above 32.
3. **`a_cloud_is_faint_only_when_both_snapshots_are`**, through `build_cloud`:
   - Oxygen now and a Tick ago: `faint` is true and `drift` is `None`.
   - Oxygen now but Steam at 600 g a Tick ago: `faint` is false.
   - Steam now: `faint` is false and `drift` is `Some`.
4. **`a_faint_cloud_marches_in_long_steps_without_billows`**: `march_for(true)` is `(4, 0, 0, 0)`, and `march_for(false)` is `(0.5, 1, 0, 0)`.

Only if fallback 1 is applied:

5. **`clouds_reach_only_as_far_as_the_view_fog_lets_show`**:
   - One atmosphere of CO₂: opacity 0.12 × √0.5 ≈ 0.08485, density −ln(1 − 0.08485) ≈ 0.08867, so the reach is 3.9120 ÷ 0.08867 ≈ 44.1 m. Tolerance 0.05 m, for f32 logarithms.
   - Oxygen at one atmosphere, or no fog at all: the reach is `cloud_distance`, 64 m.
   - Steam at two atmospheres, density ≈ 0.2877: 13.6 m by the formula, clamped to 16 m.

The shader can't be tested headlessly. The measurement and the look check stand in for it.

## Results

Measured on 2026-12-12 on the same laptop and in the same way as step 53: GTX 1650 through `prime-run`, development builds, a 1920 × 1080 window, vsync off, `WinitSettings::continuous()`. A new temporary harness rebuilt step 53's scene from its description, from World Seed 53053, with the camera at (−6.5, 5.5, 0.5) from the spawn's feet Cell looking at (12.5, 2, 1.5). It waited 30 s after building the scene and recorded `Time<Real>` deltas for 10 s. The step 53 build (commit 80f93de plus the same harness) and this one ran as separate binaries in alternating rounds, reversed each round: 3 rounds before the fallbacks, 3 more with fallback 1, and 3 with fallback 2.

- **Discarded runs.** By step 53's rule, a run was dropped when its median frame sat over 2 ms above its configuration's median: 8 of 72. Each time, neighbouring runs of both builds shifted together. The laptop was in use meanwhile, with a busy browser and load averages up to 13.
- **Three builds of this step.** "No fallback" is the design as planned. "Fallback 1" adds the fog's reach (design 6.1); it is what this step leaves in the code. "Fallbacks 1 + 2" also marched faint clouds in 8 m steps; that saved nothing, so it was taken out again.

| Configuration | Step 53 build: mean frame (ms) | This build: mean frame (ms) | This build: frames > 16.7 ms per 10 s |
|---|---|---|---|
| Steady play, every effect on | 15.66 (14.72–17.07) | 15.62 (14.85–17.40) | 150 (97–244) |
| Eyes in the CO₂ pocket, no fallback | 72.43 (71.73–73.31) | 56.45 (56.07–57.50) | every frame (about 178) |
| Eyes in the CO₂ pocket, fallback 1 | | 48.78 (42.39–52.14) | every frame (about 208) |
| Eyes in the CO₂ pocket, fallbacks 1 + 2 | | 50.10 (46.90–51.90) | every frame (about 201) |
| Eyes in the CO₂ pocket, `clouds 0` | 12.66 (12.51–12.96) | 13.56 (11.92–16.53) | 106 (27–227) |
| Eyes in CO₂, no Steam plume (extra), no fallback | 64.94 (64.80–65.15) | 22.56 (22.02–22.95) | 443 (435–453) |
| Eyes in CO₂, no Steam plume (extra), fallback 1 | | 18.93 (18.35–19.56) | 429 (349–501) |

Means are over runs, with the range of runs in brackets. Steady play and `clouds 0` don't depend on the fallbacks, so all of this step's builds count there.

Fallbacks applied: 1 (clouds reach no further than the view fog lets show), kept. 2 (8 m faint steps) was tried and measured, saved nothing, and was removed. 3: stopped and reported to the human.

- **The target is not met.** With the eyes in the CO₂ pocket, frames take 48.8 ms, 35 ms over `clouds 0` against the 3 ms allowed. This step saves 16 ms of step 53's 72.4, and fallback 1 another 7.7.
- **Why: most volumes in reach aren't faint.** A temporary count with the eyes in CO₂ found 76 volumes in reach, only 32 of them faint. The other 44 also held Steam spread from the plume (about 2,500 Cells, up to tens of kilograms a Cell) or Hydrogen from cave pockets (about 19,000 Cells). Any visible gas but Oxygen, a gram of it anywhere in a volume or its padding, makes it full: a gram of Steam is 0.25 × √(1 ÷ 1,200) ≈ 0.0072 opaque per metre, over 3 times the faint limit.
  - A full volume marches its Oxygen in 0.5 m steps with billows, as in step 53. The Oxygen never lets a ray stop early, so the full volumes cost nearly what every volume did before.
  - With fallback 1, 42 volumes are in reach, 14 of them faint.
- **The plan's own case nearly fits.** Without the Steam plume, frames take 22.6 ms instead of step 53's 64.9, and 18.9 ms with fallback 1. That is 6 ms over this scene's `clouds 0`, against 3 allowed. Most likely the Hydrogen pockets in caves within reach still keep some volumes full there; this run wasn't counted.
- **Fallback 2 saves nothing.** The faint volumes aren't where the time goes: 50.10 ms against 50.08 ms for fallback 1 in the same rounds, and 19.8 against 19.1 ms without Steam.
- **Steady play holds.** 15.62 ms against step 53's 15.66, within the 0.5 ms allowed. In the calmest set of rounds, which ran both builds, it was 15.13 against 15.07. No volume in steady play is faint, and with the eyes in Oxygen fallback 1 reaches the whole `cloud_distance`, so nothing there changed.

### Look check

Screenshots of the same view, 35 s after building the scene, from the step 53 build and this one (fallback 1, 4 m faint steps):

- **Eyes in the CO₂ pocket: holds.** The haze looks the same. Sampled sky pixels differ by at most 3 levels per channel, and almost all by 2 or less. Granite walls, the ledge and the far hills differ by at most 2. The plume differs in shape between any two runs, and flooded floor differs where the water spread differently.
- **Steady play: holds.** The Steam plume and the CO₂ cup look the same. Sky pixels are identical, and the remaining differences are moving water, rain and the plume.

## Done when

- [x] Tests 1–4 pass (and 5, if fallback 1 was applied). `cargo test --workspace` and `cargo clippy --workspace --all-targets` are clean. _Fallback 1 was applied; test 5 passes. One more test pins the limit at A ≤ 32._
- [ ] With the eyes in the CO₂ pocket, the mean frame time is at most 3 ms above the same view with `clouds 0`, measured by alternating runs against the step 53 build. _Not met: 48.8 ms against 13.6 ms; see Results. The human chose to carry the target to [step 55](55-atmosphere-haze.md), which stops drawing the Atmosphere's gas as cloud._
- [x] Steady play's mean frame time is within 0.5 ms of the step 53 build's.
- [x] The look check in design 7 holds.
- [x] The measuring harness is removed.
- [x] A "Found in step 54" section in `BEVY-0.20-NOTES.md` records anything that surprised you.
- [ ] The README row for step 54 reads **done**. _It says the target is carried to step 55._
