# Step 55 · Draw the Atmosphere as haze, not cloud

Read [shared conventions](CONVENTIONS.md) and [Bevy 0.20 notes](BEVY-0.20-NOTES.md), especially "Found in step 53" and "Found in step 54". Index: [Phase 5](README.md#phase-5--fluid-visuals-and-viscosity).

**Prerequisites**:

- Step 52: the view fog, `fog_for` and its ease.
- Step 53: the measuring method, and Oxygen's tint of 0.001.
- Step 54: the faint path, the clouds' reach through the view fog, and the measurements this step improves on.

## Goal

Step 54 left one case far over the frame budget, and the human decided how to fix it.

- **The case.** With the eyes in the Carbon Dioxide pocket of step 53's scene, frames took 48.8 ms in step 54, against 13.6 ms with `clouds 0`.
- **The cause.** Oxygen, this World's Atmosphere, fills every cloud volume within reach. Most volumes also hold a trace of Steam or Hydrogen, so they stay on the full march. Their Oxygen is too faint for any ray to stop early, so every pixel marches the whole reach in 0.5 m steps with billows.
- **The human's vision.** The game will become multi-planetary, and each Planet will have its own Atmosphere. Some will be mostly Hydrogen, Carbon Dioxide or Chlorine. On a Planet poor in Oxygen, the player must be able to see a pocket of Oxygen as a cloud.

So what isn't drawn as cloud is **the Atmosphere's gas**, not Oxygen as such.

- **The Atmosphere's gas is never drawn as cloud.** Seen from inside it, it is a light **haze**: the view fog, with a strength that belongs to the Atmosphere and not to the gas's tint.
- **Every other gas is drawn by its own tint.** That includes Oxygen on a Planet whose Atmosphere is something else.
- **Oxygen's tint goes up to 0.04**, so a pocket of it is clearly visible. Step 53 lowered it to 0.001 only because Oxygen was the Atmosphere, and its view fog read as a fog bank. The haze takes over that job, at the same 0.001.

The targets:

- **Frame time.** With the eyes in the CO₂ pocket, the mean frame time is at most 3 ms above the same view with `clouds 0`. This is step 54's unmet target.
- **What must not change.** Steady play keeps step 54's frame time, within 0.5 ms, and looks the same: the view fog in Oxygen and every cloud are unchanged.
- **The vision.** On a pretend Planet whose Atmosphere is Carbon Dioxide, a pocket of Oxygen reads as a pale blue cloud.

Every World is still the one Oxygen-Atmosphere world that world generation makes. A Planet's own Atmosphere, storing it in the World save, and multi-planetary play are out of scope.

## Starting point

- [crates/worldgen/src/lib.rs](../../crates/worldgen/src/lib.rs): the private `const OXYGEN: &str = "Oxygen"` fills the Atmosphere and the caves. The game can't name it yet.
- [src/render/clouds.rs](../../src/render/clouds.rs):
  - `CloudLooks::new(elements)` gives each gas with a tint its `CloudLook`, and `look()` turns away the `hidden` eye gas.
  - `use_cloud_looks` rebuilds every cloud when `Elements` changes.
  - Step 54 added `is_faint`, `march_for`, `reach_through_fog` and `cloud_reach`. `cloud_reach` calls `fog_for`.
- [src/render/view_fog.rs](../../src/render/view_fog.rs): `fog_for(fluid, elements)` fogs a gas by `gas_opacity` of its Mass, which reads its tint. `fog_the_view` calls it every frame. Its tests keep their own copy of the shipped table, Oxygen at 0.001.
- [src/render/mod.rs](../../src/render/mod.rs): `ChunkMeshPlugin` adds `CloudPlugin` and `ViewFogPlugin` and inits `FluidEffects`. It re-exports `CloudVolume`, so a harness can count volumes.
- **Where tint is read.** Only `view_fog.rs` (through `gas_opacity`) and `clouds.rs` read `Element::tint`. Since Oxygen is this World's Atmosphere, its new tint shows nowhere in it.
- [src/render/test_support.rs](../../src/render/test_support.rs): `elements()` gives Oxygen tint 0.001. Setting it to 0.04 fails exactly two tests, `oxygen_at_the_shipped_tint_is_faint` and `a_cloud_is_faint_only_when_both_snapshots_are`, and the other 197 pass. This was checked while writing this plan.
- [crates/sim/tests/elements.rs](../../crates/sim/tests/elements.rs): `every_fluid_is_tinted_in_the_shipped_file` pins Oxygen at 0.001.
- **Measuring.** Steps 53 and 54's Results describe the scene, the camera and the alternating-runs method. Step 54's harness was removed. Write a new temporary one from those descriptions, and remove it again at the end.

Files to modify: `crates/worldgen/src/lib.rs`, `src/render/mod.rs`, `src/render/clouds.rs`, `src/render/view_fog.rs`, `src/render/test_support.rs`, `assets/elements.ron`, `crates/sim/tests/elements.rs`, and `docs/plans/README.md`.

## Design

1. **The Atmosphere's gas** (`worldgen`, pure).

   ```rust
   /// The gas that fills the Atmosphere of every generated world, by name.
   pub const ATMOSPHERE_GAS: &str = OXYGEN;
   ```

   It changes no Cell, so `RULES_REVISION` stays.

2. **How the Atmosphere is drawn** (`src/render/mod.rs`).

   ```rust
   /// How the World's Atmosphere is drawn. Its gas is never drawn as cloud. Seen from inside it,
   /// it is a haze, in place of the view fog its tint would give.
   #[derive(Resource, Clone, Debug, PartialEq)]
   pub struct AtmosphereLook {
       /// The name of the Atmosphere's gas. `None`, or a name the Element table lacks, draws
       /// every gas as cloud, as before step 55.
       pub gas: Option<String>,
       /// The view fog's opacity per metre at two atmospheres while the eyes are in the
       /// Atmosphere's gas, by the same rule as `Element::tint`.
       pub haze: f32,
   }
   ```

   - **The default** is `gas: Some(worldgen::ATMOSPHERE_GAS.into())` and `haze: 0.001`, Oxygen's tint until this step. `ChunkMeshPlugin` inits it, so every World uses it.
   - **Later.** The multi-planetary step will insert each Planet's own `AtmosphereLook` when its World opens, beside `Elements` in `start_simulation`.
   - **Resolving.** `fn gas_id(&self, elements: &ElementTable) -> Option<ElementId>` resolves the name each time it is needed. That way a hot-reloaded table or a changed `AtmosphereLook` is always taken up.
   - **A term.** "Haze" is a drawing setting, as `tint` is, so it doesn't go into `CONTEXT.md`. "Atmosphere" is already defined there.

3. **Clouds** (`clouds.rs`).
   - **Building.** `CloudLooks::new(elements, atmosphere: Option<ElementId>)` gives the Atmosphere's gas no `CloudLook`, as for a gas with tint 0. Its Cells are then transparent and still in every built volume, and they take a neighbour's colour at an edge. A Chunk holding nothing but the Atmosphere gets no volume.
   - **Drift.** `gas_grams` is unchanged, so the Atmosphere still counts as gas pressure, and other gases drift into it as before.
   - **Rebuilding.** `set_up_clouds` reads the `AtmosphereLook`. `use_cloud_looks` runs when `Elements` or `AtmosphereLook` changes, and still rebuilds only if the looks differ.
   - **The eye.** The `hidden` eye gas works as before. With the eyes in the Atmosphere, both rules hide the same gas.
   - **Step 54's faint path stays.** Only traces are faint now: Oxygen up to about 7 g, since 0.04 × √(7 ÷ 2,860) ≈ 0.00198, and CO₂ at 1 g. It costs nothing when unused.

4. **View fog** (`view_fog.rs`).
   - **The haze.** `fog_for(fluid, elements, atmosphere: &AtmosphereLook)` fogs the Atmosphere's gas by `opacity_at(mass, atmosphere.haze, element.full_cell_grams())`. Every other gas fogs by its tint, and liquids as before.
   - **Callers.** `fog_the_view` and `clouds::cloud_reach` both pass the resource.
   - **Unchanged here.** At haze 0.001 the fog with the eyes in Oxygen is exactly step 54's, at every Mass. The clouds' reach with the eyes in Oxygen stays the full `cloud_distance`.

5. **Oxygen's tint** (`assets/elements.ron`): 0.001 becomes **0.04**, Hydrogen's.
   - **What it looks like.** One atmosphere is 0.04 × √0.5 ≈ 0.028 per metre. A pocket 4 m deep then hides 1 − 0.972⁴ ≈ 11% of what is behind it, and 10 m deep 25%.
   - **The comment.** It says this is how a pocket of Oxygen looks where Oxygen isn't the Atmosphere. Where it is, the Atmosphere's haze sets the view fog (step 55).
   - **Older Worlds.** Development builds load a World with the table it was saved with, so older Worlds keep 0.001. With Oxygen as their Atmosphere, they look the same.
   - **Tuning.** If the look check in design 7 finds the pocket too faint or too thick, tune within 0.02–0.08 and record why.

6. **Measuring** (temporary harness, then removed). Build the step 54 build (commit 3310467) and this one as separate binaries, as step 54 did, and alternate them over at least three rounds. Configurations:
   - steady play, every effect on;
   - the eyes in the CO₂ pocket;
   - the eyes in the CO₂ pocket with `clouds 0`. This one is the reference for the target.

   Record each configuration's mean frame time and frames over 16.7 ms per 10 s, as in step 54's table. Also count the cloud volumes in reach with the eyes in CO₂ (`crate::render::CloudVolume`), and say which gases keep them.

   **Expectation.** The eyes in CO₂ should then cost about what steady play does. There, Oxygen is hidden as the eye's gas, and clouds cost about 2.5 ms (step 53). **If the target isn't met**, stop and report to the human with the measurements and the volume counts. The cost left would be the Steam and Hydrogen that steady play already draws within its budget.

7. **Look check.** Take screenshots of the same view, at the same time after building the scene, from the step 54 build and this one:
   - **Steady play.** It looks the same: the view fog, the Steam plume and the CO₂ cup. Sampled sky and terrain pixels differ by at most 3 levels per channel.
   - **Eyes in the CO₂ pocket.** Away from the Steam plume, this build's sky and terrain pixels are within 3 levels of step 54's with `clouds 0`. There, the faint Oxygen haze was all the clouds drew.
   - **A pretend Planet whose Atmosphere is Carbon Dioxide.** The harness sets `AtmosphereLook { gas: Some("Carbon Dioxide"), haze: 0.001 }`.
     - It fills the scene's cleared space with CO₂ at one atmosphere instead of Oxygen, widened to x −8…28, z −20…20, y 0…20. With `cloud_distance 16`, no ray in view then reaches the World's own Oxygen.
     - It holds a 4 × 4 × 4 pocket of Oxygen at one atmosphere about 10 m in front of the camera, against the Granite ledge, refilled every 0.2 s as the eye's CO₂ is.
     - **Expected.** The pocket reads as a pale blue cloud. Granite seen through it is visibly lighter and bluer than beside it, by about 11%. Compare with the same view without the pocket.

### Considered, not chosen

- **Not drawing Oxygen, by name.** It fails on a Planet whose Atmosphere is something else, where Oxygen must show.
- **Skipping billows per sample in full volumes** (step 54's other option). Every pixel would still march the whole reach in 0.5 m steps, for a haze too faint to see. It also wouldn't help an Atmosphere thicker than the faint limit, such as Hydrogen at 0.04.
- **Drawing the Atmosphere on step 54's faint path.** That measured 18.9 ms without the Steam plume, over the target. An Atmosphere thicker than 0.002 per metre isn't faint at all.
- **Taking the Atmosphere to be whatever gas fills most Cells near the camera.** It would change as the player moves. A Planet's Atmosphere is fixed data.
- **Storing the Atmosphere in the World save now.** Every World's Atmosphere is Oxygen until Planets differ. The multi-planetary step adds it with the rest of a Planet's local conditions.
- **Removing step 54's faint path.** It still covers traces at no cost, and the human may yet add a thin gas.

## Tests

Run `cargo test -p blocks_not_included --lib`, then `cargo test --workspace` and `cargo clippy --workspace --all-targets`.

First, set Oxygen's tint to 0.04 in `assets/elements.ron`, in `every_fluid_is_tinted_in_the_shipped_file`, in `view_fog.rs`'s copy of the shipped table, and in `test_support::elements()`. Then move step 54's two faint tests off Oxygen:

- **The faint gas.** Add a test-only gas locally, as step 54's test 5 adds Carbon Dioxide: `Element::new("Thin Gas").phase(Phase::Gas).color([0.75, 0.85, 1.0]).density(1.43).tint(0.001)`.
- **Renamed tests.** `oxygen_at_the_shipped_tint_is_faint` becomes `a_gas_at_tint_0_001_is_faint_at_any_mass`, with the same worked example, A = 23 and 25 or 26. `a_cloud_is_faint_only_when_both_snapshots_are` and `one_cell_of_steam_makes_a_cloud_not_faint` fill their Chunk with that gas instead of Oxygen.
- **Callers.** Existing calls to `CloudLooks::new` and `fog_for` pass no Atmosphere (`None`, and an `AtmosphereLook` with `gas: None`), so they keep their meaning.

New tests:

1. **`the_atmospheres_gas_is_not_drawn_as_cloud`** (`clouds.rs`):
   - Setup: `CloudLooks::new(&elements(), Some(oxygen))`.
   - A Chunk all of Oxygen at 1,430 g: `cloud_texels` gives `None`.
   - The same with Steam at 600 g at (3, 4, 5): its texel (4, 5, 6) has A ≈ 143, as step 50's test found. The Oxygen beside it, texel (5, 5, 6), is transparent and takes the Steam's colour, `[242, 242, 242, 0]`.
2. **`without_an_atmosphere_every_gas_is_drawn`** (`clouds.rs`):
   - With `CloudLooks::new(&elements(), None)`, Oxygen at 1,430 g is drawn.
   - Its A = round(∛(0.04 × √0.5) × 255) = round(∛0.02828 × 255) = round(77.7) = 78. Within 1, for the f32 roots.
3. **`the_view_fog_in_the_atmospheres_gas_is_its_haze`** (`view_fog.rs`), with `AtmosphereLook { gas: Some("Oxygen"), haze: 0.001 }`:
   - Oxygen at 1,430 g: α = 0.001 × √0.5 ≈ 0.000707, density −ln(1 − 0.000707) ≈ 0.000707. That is step 54's fog, not that of the new tint.
   - With `gas: None`, the same eye fogs by the tint: α ≈ 0.02828, density −ln(1 − 0.02828) ≈ 0.02869.
   - Carbon Dioxide at 1,980 g is unchanged either way: density ≈ 0.08867, as in step 54's test 5.
4. **`clouds_reach_only_as_far_as_the_view_fog_lets_show`** (step 54's test 5), updated:
   - Oxygen at one atmosphere, as the Atmosphere with haze 0.001, still reaches 64 m.
   - As a gas that isn't the Atmosphere, Oxygen at 0.04 reaches 3.912 ÷ 0.02869 ≈ 136 m, so the 64 m draw distance holds.
5. **`every_generated_world_has_an_oxygen_atmosphere`** (`crates/worldgen/tests/generation.rs`): `ATMOSPHERE_GAS` is `"Oxygen"`, and `shipped_elements()` has it.

The shader doesn't change. The measurement and the look check stand in for the drawing.

## Results

Measured on 2026-12-13 on this laptop (GTX 1650 through `prime-run`), development builds, in a 1920 × 1080 window with vsync off and `WinitSettings::continuous()`. A temporary harness rebuilt step 53's scene from World Seed 53053, held the camera at (−6.5, 5.5, 0.5) from the spawn's feet Cell looking at (12.5, 2, 1.5), waited 30 s after building the scene, and recorded `Time<Real>` deltas for 10 s. The step 54 build (commit `3310467` plus the same harness) and this build ran as separate binaries across 3 alternating rounds, reversed each round (18 runs in all, 0 discarded).

| Configuration | Step 54 build: mean frame (ms) | This build: mean frame (ms) | This build: frames > 16.7 ms per 10 s |
|---|---|---|---|
| Steady play, every effect on | 14.96 (14.84–15.18) | 15.03 (14.78–15.37) | 156 (139–171) |
| Eyes in the CO₂ pocket | 50.84 (50.52–51.21) | 14.88 (14.59–15.41) | 133 (110–154) |
| Eyes in the CO₂ pocket, `clouds 0` | 13.41 (12.48–14.12) | 12.61 (11.95–13.16) | 58 (29–88) |

Means are over runs, with the range of runs in brackets.

- **CO₂ target met.** With the eyes in the CO₂ pocket, frames take 14.88 ms — 35.96 ms faster than step 54's 50.84 ms, and **2.27 ms** above this build's `clouds 0` (12.61 ms), well within the 3 ms target (and 1.47 ms above step 54's `clouds 0`, 13.41 ms).
- **Steady play unchanged.** 15.03 ms against step 54's 14.96 ms (+0.07 ms, within the 0.5 ms target), with 46 cloud volumes in both builds and nearly identical frames over 16.7 ms (156 vs 155 per 10 s).

**Cloud volumes in reach with the eyes in CO₂, and the gases that keep them:** 24 volumes (down from 42 in step 54; all 18 Oxygen-only volumes are gone). They are kept solely by **Hydrogen** from underground cave pockets (22 volumes: 20 Hydrogen-only and 2 Hydrogen+Steam, ~7,194 Cells) and **Steam** from the plume (4 volumes: 2 Steam-only and 2 Hydrogen+Steam, ~2,382 Cells).

**Oxygen's tint after the look check:** **0.04** (unchanged; reads clearly as a pale blue cloud against Granite without feeling opaque).

### Look check

Screenshots of the same view, 35 s after building the scene (and 12 s after building the pretend Planet):

- **Steady play: holds.** View fog, the Steam plume and the CO₂ cup look the same as in step 54. Sampled sky pixels differ by 0 levels per channel across a 700 × 350 patch, terrain and Granite pixels by 0–1, and the CO₂ cup interior by at most 2 (billow phase), all within 3 levels per channel.
- **Eyes in the CO₂ pocket: holds.** Away from the Steam plume, sky pixels differ by 0 levels and terrain pixels by 0–1 from step 54 with `clouds 0` (within 3 levels per channel), while the Steam plume draws cleanly.
- **Pretend Planet whose Atmosphere is Carbon Dioxide: holds.** With `AtmosphereLook { gas: Some("Carbon Dioxide"), haze: 0.001 }`, the eyes in 1,980 g CO₂ see through a light 0.001 haze rather than CO₂'s heavy 0.12 fog, and CO₂ is not drawn as cloud. A 4 × 4 × 4 pocket of Oxygen at 1,430 g about 10 m in front of the camera against the Granite ledge reads clearly as a pale blue cloud.
  - Note on `cloud_distance`: at `cloud_distance 16` (`CLOUD_FADE_M` is also 16 m), the draw-distance fade (`1 − smoothstep(0, 16, t)`) starts right at the camera and attenuates a pocket at 9.5–13.5 m by about 80% (+3 RGB levels). Checked at `cloud_distance 32` (fade from 16 to 32 m, unattenuated at 10–14 m), bare Granite beside the pocket and the same spot without the pocket both average RGB (87.3, 91.0, 105.2), while through the pocket it rises to (102.5, 107.0, 119.9) (+15 R, +16 G, +15 B on average, up to +23 on denser billows — about 11–13% blend, matching 1 − 0.972⁴ ≈ 11%).

## Done when

- [x] Tests 1–5 pass, with step 54's faint tests moved to the test gas. `cargo test --workspace` and `cargo clippy --workspace --all-targets` are clean.
- [x] With the eyes in the CO₂ pocket, the mean frame time is at most 3 ms above the same view with `clouds 0`, measured by alternating runs against the step 54 build.
- [x] Steady play's mean frame time is within 0.5 ms of the step 54 build's.
- [x] The look check in design 7 holds, the pretend Planet included.
- [x] Phase 5's shared decision "Every gas is visible" in `README.md` reads: every gas but the Atmosphere's is drawn as cloud, and the Atmosphere is a haze.
- [x] The measuring harness is removed.
- [x] A "Found in step 55" section in `BEVY-0.20-NOTES.md` records anything that surprised you.
- [x] The README row for step 55 reads **done**.
