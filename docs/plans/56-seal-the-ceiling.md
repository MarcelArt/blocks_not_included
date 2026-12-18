# Step 56 · Seal the world's ceiling and find the rising Steam

Read [shared conventions](CONVENTIONS.md). Index: [Phase 6](README.md#phase-6--a-livelier-planet).

**Prerequisites**: none. Land this step first. Its in-game reproduction needs a World saved before [59](59-shallow-floor.md), which bumps the generation rules and stops older saves opening. The **Atmosphere** entry in [CONTEXT.md](../../CONTEXT.md) already says gas gathers under a sealed ceiling.

## Goal

Two outcomes:

1. **Gas stays under the ceiling.** Gas that rises to the top layer of the world (y = 255) stays there and keeps every gram. Gas no longer escapes to space. The `gas_escape_fraction` setting and the "Lost to space" total go away. Older settings files and saves that still name the setting keep reading.
2. **The rising Steam is explained, and fixed if it's a bug.** The user followed a Steam cloud that kept rising while the readout showed them at y ≈ 400. The code review found nothing that stores, simulates or draws a Cell above y = 255:
   - The Active Region is clipped at the limits (`Placement::region`, [region.rs](../../crates/sim/src/region.rs)).
   - Loading refuses layers outside them (`Simulation::load`, `stored_mut`).
   - Restoring rejects them (`CheckpointError::ChunkOutsideWorld`).
   - Each cloud is drawn inside its own Chunk's box ([clouds.rs](../../src/render/clouds.rs)).

   A probe that restored the user's Sandbox save and ticked it saw Steam stop at the top of the Active Region. Then, with the region at the top, the Steam stopped at y = 255 and leaked away. This step reproduces what the user saw before changing anything, tells a simulation fault from a drawing fault, and fixes whichever it finds.

This step changes `crates/sim`, the game's debug panel, and docs. It changes nothing in world generation, so `worldgen::RULES_REVISION` stays at 2.

## Starting point

- **Escape**:
  - [crates/sim/src/gas.rs](../../crates/sim/src/gas.rs): `escape_to_space` (line 85). The module docs at the top mention the ceiling.
  - [crates/sim/src/simulation.rs](../../crates/sim/src/simulation.rs):
    - `Simulation::tick` (line 566) calls it between `gas::flow` and `liquid::flow`, and adds the result to `self.mass_lost_to_space_grams`.
    - `SimStats::mass_lost_to_space_grams` (line 61) is documented as the second named exception to Mass conservation.
    - The private field (line 100) is restored from `checkpoint.mass_lost_to_space_grams` (line 225).
- **Setting**: [crates/sim/src/settings.rs](../../crates/sim/src/settings.rs):
  - `SimSettings::gas_escape_fraction` (line 41), with `#[serde(default, deny_unknown_fields)]` on the struct.
  - Default 0.01 (line 54); validated at lines 111–114.
  - [assets/sim_settings.ron](../../assets/sim_settings.ron) line 27 sets it.
  - Settings are parsed from RON in `SettingsFile::parse` ([src/sim_files.rs](../../src/sim_files.rs) line 104). Saves store them as RON text ([src/saves/format.rs](../../src/saves/format.rs) line 208, read at line 616).
- **Checkpoint and save**:
  - `Checkpoint::mass_lost_to_space_grams` ([crates/sim/src/checkpoint.rs](../../crates/sim/src/checkpoint.rs) line 46).
  - `format.rs` writes it as a `u64` (line 502) and reads it back (line 674). `FORMAT = 8` (line 58).
- **Game**: [src/debug_panel.rs](../../src/debug_panel.rs) line 302 shows a "Lost to space" row. [src/sim_bridge.rs](../../src/sim_bridge.rs) line 959 reads the stat.
- **Docs**:
  - Module docs in `region.rs` ("# World limits") and `bounds.rs` ("# Vertical limits") say gas in the top layer escapes.
  - [CONVENTIONS.md](CONVENTIONS.md) lists "gas lost past the world ceiling" as an exception to Mass conservation.
  - [06-active-region.md](06-active-region.md) introduced the setting. Leave historical plans as they are.
- **Tests that use the escape**:
  - `gas_in_the_top_layer_of_the_world_escapes_and_stats_report_exactly_the_mass_lost` ([crates/sim/tests/active_region.rs](../../crates/sim/tests/active_region.rs) line 266).
  - `check_mass` and `a_restored_simulation_carries_on_exactly_as_uninterrupted_play_after_the_focus_wandered` ([crates/sim/tests/checkpoint.rs](../../crates/sim/tests/checkpoint.rs) lines 178–250).
  - The `SimStats` literals in [crates/sim/tests/pipeline.rs](../../crates/sim/tests/pipeline.rs) (lines 183, 199).
  - `hot_reloaded_save` in [tests/world_store.rs](../../tests/world_store.rs) (line 615).
- **The user's saves**: in `~/.local/share/blocks_not_included.dev/saves/`. The Sandbox World "sdssdsaads" (`815ee168b232679c.world`, saved 13 December) holds 161 Steam Cells, the highest at y = 219, about 195 m above the saved player position (y = 24). Work on a copy, never the original.

Files to modify:
- `crates/sim/src/gas.rs`, `simulation.rs`, `settings.rs`, `checkpoint.rs`, `region.rs`, `bounds.rs`
- `src/debug_panel.rs`, `src/sim_bridge.rs`, `src/saves/format.rs`
- `assets/sim_settings.ron`, `docs/plans/CONVENTIONS.md`
- The tests listed above

New file: `crates/sim/tests/ceiling.rs`.

## Design

### 1. Reproduce first (before any code change)

Follow the `diagnosing-bugs` skill.

1. Back up the save directory. Run `cargo run` on the current build and open "sdssdsaads".
2. Turn on the Element Overlay. It colours real Cells, not drawn clouds, and hides clouds and fog.
3. Fly up beside the Steam, as the user did, and note four things every ~20 m:
   - the readout's Cell position;
   - whether the Overlay shows Steam Cells there;
   - whether a cloud is still drawn with the Overlay off;
   - the Active Region's y range, from the debug panel or console.
4. Classify what you see:
   - **(a) Active Region chase (by design).** Steam Cells stop about 32 m above you at the region's top, then rise as you climb, and stop for good at y = 255. Nothing is ever shown above y = 255. Then only part 2 is needed.
   - **(b) Simulation fault.** The Overlay or readout shows a gas Cell at y ≥ 256. Write a failing test at the `Simulation` seam that reproduces it, before fixing.
   - **(c) Drawing fault.** A cloud, fog or haze is drawn where the Overlay shows no gas Cell, for example one that keeps pace with the camera above y = 255. Write a failing unit test in the responsible module of `src/render/` (clouds, view fog or haze), then fix it.
5. Record the observations, the class and any fix in an **Implementation notes** section at the end of this file.

### 2. Seal the ceiling

1. Delete `gas::escape_to_space` and its call in `Simulation::tick`. The Tick becomes: heat, gas, liquid, Phase Transitions. Update `tick`'s doc comment and the `gas.rs` module docs. The top layer already reads the ceiling as `Cell::SEALED_EDGE` (`grid.rs`), so gas flow stops there with no new code.
2. Remove `SimStats::mass_lost_to_space_grams` and the private field. Update every construction, including `stats()` and both restore paths, and the `pipeline.rs` literals.
3. Keep `Checkpoint::mass_lost_to_space_grams`, so the save layout and `FORMAT = 8` don't change. Document it as retired: "Gas no longer leaves the world (step 56). Always written as 0; a value read from an older save is ignored." `Simulation::checkpoint` writes 0, and restore ignores it.
4. Remove the setting, but keep reading files that still name it. Deserialize `SimSettings` through a private mirror that accepts the retired key and drops it:

   ```rust
   // crates/sim/src/settings.rs
   #[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
   #[serde(from = "SettingsFile")]
   pub struct SimSettings {
       pub conduction_multiplier: f32,
       // … every remaining field, unchanged …
       pub active_region_chunks: [u32; 3],
   }

   /// What a settings file may hold: every field of [`SimSettings`], each optional, and
   /// `gas_escape_fraction`, retired in step 56. It is still accepted, so settings files and
   /// World saves written before then read as they did, and ignored: gas no longer leaves the
   /// world.
   #[derive(Deserialize)]
   #[serde(default, deny_unknown_fields)]
   struct SettingsFile {
       conduction_multiplier: f32,
       // … the same fields as SimSettings, with SimSettings::default() as their defaults …
       active_region_chunks: [u32; 3],
       #[serde(rename = "gas_escape_fraction")]
       _retired_gas_escape_fraction: Option<f64>,
   }

   impl Default for SettingsFile { /* from SimSettings::default() */ }
   impl From<SettingsFile> for SimSettings { /* copy every field; drop the retired one */ }
   ```

   `Serialize` stays derived on `SimSettings`, so new saves no longer write the key. Remove the `validate` arm and the field from `assets/sim_settings.ron`.

   Under `RulesPolicy::Shipped`, an older save's settings now compare equal to the shipped ones only if every other value matches. That's correct, because the retired key no longer exists after reading.
5. Remove the "Lost to space" row from `src/debug_panel.rs` and the stat read in `src/sim_bridge.rs`.
6. Docs:
   - In `region.rs` and `bounds.rs`, say the ceiling is sealed: gas gathers in the top layer and stays.
   - In `CONVENTIONS.md` → Invariants, the only exception left to Mass conservation is god-tool Edits.

## Tests

Run `cargo test -p sim`, then `cargo test --workspace`.

New `crates/sim/tests/ceiling.rs`. Use `common::{test_gas, test_wall, SealedBox, Invariants, run_ticks}`. Every Ticking test checks `Invariants` after each Tick, which now means exact Mass conservation.

1. **`gas_in_the_top_layer_stays_and_keeps_every_gram`** replaces the active_region.rs test, which is deleted:
   - Setup: the same walled column of `TestGas`, 10,000 g at y = 250–255, focus (0, 250, 0), with `active_region().max().y == 7`.
   - Action: 200 Ticks.
   - Expected: every Cell still holds 10,000 g (they were equal, so nothing flows), and the column totals 60,000 g.
2. **`rising_gas_gathers_under_the_ceiling`**:
   - Setup: in a 1 × 32 × 1 sealed shaft from y = 224 to 255, focus (0, 240, 0). A light `TestGas` (Density 0.09), 50,000 g at y = 224, under 31 Cells of Vacuum.
   - Action: up to 2,000 Ticks, until `assert_at_rest`.
   - Expected:
     - The shaft totals 50,000 g.
     - y = 255 holds gas.
     - `sim.get(CellPos::new(0, 256, 0)) == Cell::VACUUM`.
     - No key in `sim.checkpoint().chunks` has `y >= 8`.
3. **`a_focus_far_above_the_world_stores_nothing_above_its_top`** (the user's y ≈ 400 case):
   - Setup: start with gas just under the ceiling as in test 1. Move the focus to y = 300, then 400, then 500, running 50 Ticks at each.
   - Expected:
     - `active_region().is_empty()` at each of these foci. At y = 300, the best-centred 2-layer box is Chunk layers 8–9, entirely above layer 7.
     - Every key in `sim.checkpoint().chunks` lies in `Bounds::INFINITE.chunk_layers()`.
     - The gas Cells keep their Mass.
     - Back at focus (0, 250, 0), the column is unchanged.
4. **`a_settings_file_naming_the_retired_gas_escape_fraction_still_reads`**:
   - `ron::from_str::<SimSettings>("(gas_escape_fraction: 0.01, conduction_multiplier: 2.0)")` is `Ok`, with `conduction_multiplier == 2.0` and everything else at its default.
   - `ron::to_string(&SimSettings::default())` doesn't contain `"gas_escape"`.
   - An unknown key such as `"(gas_scape: 1.0)"` is still refused.
5. **`checkpoint.rs`**:
   - Replace `check_mass` with an exact check, `assert_eq!(stats.total_mass_grams, start_grams)`.
   - Delete the `mass_lost_to_space_grams > 0` assertion.
   - Rename the fixture comment to say the gas sits under the ceiling.
   - Add `assert_eq!(sim.checkpoint().mass_lost_to_space_grams, 0)`.
6. **`tests/world_store.rs`**: in `hot_reloaded_save`, change `settle_threshold_k: 0.02` instead of `gas_escape_fraction`, so the test still saves settings that differ from the shipped ones.
7. **If step 1 found (b) or (c)**, keep the failing test it produced, which now passes, in the module where it belongs.

## Done when

- [x] Implementation notes at the end of this file record the reproduction, its class (a/b/c) and any fix.
- [x] Nothing named `escape_to_space`, `gas_escape_fraction` (except the retired, ignored key in `SettingsFile`) or `mass_lost_to_space` (except the retired checkpoint field) remains in `crates/` or `src/`.
- [x] Tests 1–7 pass, `cargo test --workspace` passes, and `cargo clippy --workspace --all-targets` is clean.
- [ ] **In game**: open the copy of "sdssdsaads" and place a large block of Steam at about y = 240 with the god tools. Fly up with it to y = 255 and wait a minute of play.
  - The Overlay shows Steam gathered in the top layer, not shrinking. Where it cools below 372 K, it condenses into Water that falls.
  - Above y = 256 the readout says "Not loaded", and no Steam is drawn there.
  - The debug panel has no "Lost to space" row.
- [ ] The README row for step 56 reads **done**.

## Implementation notes

### Reproduction (Design step 1)

**How it was reproduced.** This session could not drive the game window, so nobody flew in the game. The reproduction ran at the `Simulation` seam instead, on a copy of "sdssdsaads". The originals are backed up in `~/.local/share/blocks_not_included.dev/saves-backup-step56/`.

A throwaway probe, not committed, did the following:
- It restored the save through the game's own `WorldStore` (`RulesPolicy::AsSaved`), `Generation::generator` and `Simulation::restore_with_bounds`, on the pre-change build.
- It climbed the focus beside the Steam in 20 m steps, running 25 Ticks (5 s of play) at each step.
- After each step it logged the Active Region, the Steam Cells and every Chunk in `checkpoint().chunks`.

The save held 161 Steam Cells (481 kg), the highest at y = 219.

| Focus y | Active Region y | Highest Steam Cell | Chunks stored above y = 255 |
|---|---|---|---|
| 24 | 0–63 | 219 | none |
| 64 | 32–95 | 219 | none |
| 124 | 96–159 | 219 | none |
| 184 | 160–223 | 223 | none |
| 224 | 192–255 | 248 | none |
| 244 | 224–255 | 255 | none |
| 264 | 224–255 (hysteresis) | 255 | none |
| 284 to 404 | empty | 255 (Dormant) | none |

The Overlay and the drawing could not be watched, so the drawing path was checked by reading the code:
- **The view.** It holds only Chunks the simulation sends, within render distance (3 Chunk layers each way) of the focus's layer, cut off at the vertical limits (`ChunkBox::around`, `render_distance_stops_at_a_planets_own_vertical_limits`). With the focus at y ≥ 352 (layer 11), no layer at or below 7 is in reach, so the view holds nothing.
- **Clouds.** A cloud volume is built only for a Chunk in the view, and sits in that Chunk's own box (`volume_centre`).
- **Fog and haze.** The view fog and the Atmosphere's haze take the eye Cell from the view, which reads `None` above y = 255, so there is no fog there.

Nothing in that path keeps pace with the camera.

**Class: (a), the Active Region chase, by design.** Steam stays Dormant until the Active Region reaches it. Then it rises to the region's top, 30–40 m above the focus, and rises again each time the region moves up. It stops for good at y = 255. Once the focus is above about y = 280, the region is empty and the Steam is frozen there. From y ≈ 352 up, it lies beyond render distance and nothing is drawn. So no simulation or drawing fault was found, and no test for (b) or (c) was needed.

**What is not explained.** Steam seen *at* y ≈ 400 is not explained: nothing in the code can store or draw a Cell there. Most likely the Steam rose ahead of the player up to y = 255, and the readout was read later in the climb. If it happens again, turn on the Element Overlay and read the debug panel's Active Region: that tells a drawn cloud from a real Cell.

**Found in passing.** Once the Active Region reached the top layer, the old escape drained about 13.8 t of gas in 75 Ticks. Of that, only about 16 kg was Steam; the rest was mostly the Atmosphere's own gas. Sealing the ceiling stops that too.

### Deviations from the plan

- **The retired key.** `SettingsFile` reads `gas_escape_fraction` as an `f64`, not an `Option<f64>`. RON reads an `Option` only as `Some(…)`, unless the `implicit_some` extension is on, and older files wrote a bare number.
  - `SettingsFile` also reads under the name `SimSettings`. ron checks a struct name written in the file against serde's name, so a file that writes `SimSettings(…)` still reads.
  - Test 4 covers both.
- **The shaft's Tick limit.** `rising_gas_gathers_under_the_ceiling` runs up to 5,000 Ticks, not 2,000. The shaft comes to rest after 3,637 Ticks, falling 7 g per Cell from 1,671 g at y = 224 to 1,454 g at y = 255: 0.25 × 7 g / 2 open faces rounds down to nothing. The test pins that profile.
- **Tests the plan didn't list.** These also used the stat or the escape:
  - `gas_escapes_through_a_planets_own_ceiling_and_is_counted_as_lost` (`planet_limits.rs`) became `gas_stays_under_a_planets_own_ceiling_and_keeps_every_gram`.
  - `gas_on_the_world_floor_never_leaves_through_it` (`active_region.rs`) lost its stat assertion. `Invariants` already checks Mass.
  - In `crates/worldgen/tests`, `determinism.rs` and `checkpoint.rs` drop the stat, and `generation.rs` drops its assertion on it.
- **The save format round-trip.** `tests/world_store.rs` still round-trips a nonzero `mass_lost_to_space_grams` through the save format, because older saves may hold one and the format must still read it.
- **Older saves.** Copies of both of the user's saves, "sdssdsaads" and "survival", open and restore with the new code. Both had saved 0 g lost to space.

### Still to do

- The in-game check in **Done when** needs someone at the game.
- The README row stays open until that check passes.
