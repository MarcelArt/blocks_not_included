# Step 59 · Raise the floor to y = −128 over a hot Magma band

Read [shared conventions](CONVENTIONS.md). Index: [Phase 6](README.md#phase-6--a-livelier-planet).

**Prerequisites**: [57](57-new-elements.md), which adds Perlite to `assets/elements.ron`. Land this step after [56](56-seal-the-ceiling.md): it bumps the generation rules, so Worlds saved before it stop opening, and step 56 is checked in such a save.

## Goal

The world runs from y = −128 up to 256 instead of from −1024: 12 Chunk layers instead of 40. From the bottom up, a Planet with a floor holds:

| y | Contents | Temperature |
|---|---|---|
| −128 | Bedrock floor | the ground's, as today |
| −127 to −120 | Magma band, 8 Cells | 1600 K, whatever the depth |
| −119 to −117 | Perlite shell, 3 Cells, no gaps | the ground's |
| −116 up to the surface | Granite, caves and pockets, as today | 2 K warmer per Cell of depth |

A world without a floor (the sandbox) has the Magma band in its bottom 8 layers and the shell above that. `worldgen::RULES_REVISION` becomes 3, so Worlds saved earlier show as incompatible in the World list. That is accepted.

This step ends at `crates/sim` constants and `crates/worldgen`. Ores are step 60 and Biomes step 61. Neither is needed here.

## Starting point

- [crates/sim/src/region.rs](../../crates/sim/src/region.rs): `WORLD_BOTTOM_Y = -1024`, `WORLD_TOP_Y = 256`, with a `const _` check that both lie on Chunk borders. `Bounds::INFINITE` in [bounds.rs](../../crates/sim/src/bounds.rs) uses both.
- [crates/worldgen/src/lib.rs](../../crates/worldgen/src/lib.rs):
  - `FIRST_PLANET_BOUNDS = Bounds::wrapped(16, 16).with_vertical_limits(-1024, 256).with_floor()`. Its doc comment says the limits are the sandbox's.
  - `RULES_REVISION = 2`.
  - `Generator::with_bounds` sets `magma_top_y = bounds.bottom_y() + MAGMA_BAND_CELLS`.
  - `Generator::intended` checks, in order: the floor (Bedrock), above the surface (the Atmosphere), `pos.y < self.magma_top_y` (Magma), caves, the Dirt layer, then pockets or Granite. Every ground Cell takes `ground_temperature(depth)`.
  - The module docs describe "a band of Magma at the bottom of the world".
- [crates/worldgen/src/layout.rs](../../crates/worldgen/src/layout.rs):
  - `MAGMA_BAND_CELLS = CHUNK_SIZE` (the bottom Chunk layer).
  - `TEMPERATURE_GRADIENT_K_PER_CELL = 1.2`, documented as keeping the floor at least 1432 K so its Magma never freezes.
  - `ground_temperature(depth)`.
- Today, at y = −128 the gradient gives only about 288 + 1.2 × 128 ≈ 442 K. Magma freezes below 1400 K, so a band left on the gradient would generate as Igneous Rock. `the_floor_and_the_magma_band_follow_a_planets_own_bottom` already pins that for a −256 floor.
- Tests in [crates/worldgen/tests/generation.rs](../../crates/worldgen/tests/generation.rs) that this step changes:
  - `the_generated_terrain_is_pinned_to_the_rules_revision` and `the_saved_planets_terrain_is_pinned_to_the_rules_revision` (fingerprints).
  - `the_bottom_chunk_layer_is_magma`.
  - `going_down_the_average_temperature_of_solid_cells_rises_with_every_chunk_layer`, which expects at least 31 layers.
  - `the_first_tick_of_a_freshly_generated_fully_active_region_makes_no_phase_transition`.
  - `underground_there_are_oxygen_caves_and_pockets_of_water_steam_carbon_dioxide_and_hydrogen`, which samples from `BOTTOM_CHUNK_Y + 1` to −2. That is a single layer once the floor rises.
  - `the_first_planet_is_16_chunks_around_from_a_floor_at_y_minus_1024_up_to_256`.
  - `a_planets_floor_is_bedrock_that_conducts_no_heat_and_never_transitions_under_the_magma_band`, which expects Magma from −1023 to −993.
  - `the_floor_and_the_magma_band_follow_a_planets_own_bottom`.
- Sim tests that use the limits only through `WORLD_BOTTOM_Y` and `WORLD_TOP_Y` ([active_region.rs](../../crates/sim/tests/active_region.rs), [planet_limits.rs](../../crates/sim/tests/planet_limits.rs)) should keep passing unchanged. [wrap.rs:117](../../crates/sim/tests/wrap.rs) uses a literal `-1_024`: check whether it means the old floor and, if so, switch it to `WORLD_BOTTOM_Y`.

Files to modify: `crates/sim/src/region.rs`, `crates/worldgen/src/lib.rs`, `crates/worldgen/src/layout.rs`, `crates/worldgen/tests/generation.rs`, and possibly `crates/sim/tests/wrap.rs`.

## Design

1. **Limits** (`region.rs`). Set `pub const WORLD_BOTTOM_Y: i32 = -128;` and update its doc comment. In `worldgen/src/lib.rs`, build the first Planet from the constants so the two can't drift apart:

   ```rust
   /// How far the first generated Planet reaches: 16 Chunks around along x and z, 512 Cells, and
   /// from a Bedrock floor at y = −128 up to y = 256, the sandbox's vertical limits.
   pub const FIRST_PLANET_BOUNDS: Bounds = Bounds::wrapped(16, 16)
       .with_vertical_limits(sim::WORLD_BOTTOM_Y, sim::WORLD_TOP_Y)
       .with_floor();
   ```

2. **Layout values** (`layout.rs`). Replace the band and gradient constants, and say why in their docs:

   ```rust
   /// The Magma band at the bottom of the world is this many Cells thick, just above the floor
   /// if there is one.
   pub(crate) const MAGMA_BAND_CELLS: i32 = 8;
   /// The Magma band's temperature, whatever its depth: well above Magma's freezing point of
   /// 1400 K, so it comes out molten however shallow the floor is.
   pub(crate) const MAGMA_TEMPERATURE_K: f32 = 1600.0;
   /// The Perlite shell over the Magma band is this many Cells thick. It conducts almost no heat,
   /// so the band stays molten and the rock above stays on its gradient.
   pub(crate) const PERLITE_SHELL_CELLS: i32 = 3;
   /// About 288 K at the surface, and at most 288 + 2 × 156 = 600 K just above the shell under
   /// the highest hills. Water pockets deeper than (373.15 − 288) / 2 ≈ 43 Cells come out as
   /// Steam.
   const TEMPERATURE_GRADIENT_K_PER_CELL: f32 = 2.0;
   ```

3. **Generator** (`lib.rs`). Add a `perlite: ElementId` field, found by name like the others, so a table without Perlite is reported by `MissingElements`. Work out both tops from the bounds:

   ```rust
   // With a floor, the band starts just above it; without one, at the bottom layer.
   let band_bottom_y = bounds.bottom_y() + i32::from(bounds.floor_y().is_some());
   let magma_top_y = band_bottom_y + MAGMA_BAND_CELLS;
   let perlite_top_y = magma_top_y + PERLITE_SHELL_CELLS;
   ```

   In `intended`, keep the floor and Atmosphere checks first. Then return `(self.magma, MAGMA_TEMPERATURE_K)` below `magma_top_y`, and Perlite at the ground's temperature below `perlite_top_y`. Caves, Dirt and pockets follow unchanged. Neither the band nor the shell is carved by caves. Update the module docs to describe the floor, band and shell.

4. **Rules revision.** Bump `RULES_REVISION` to 3 and pin both new fingerprints. Its doc comment already explains why.

5. **Check the first Tick.** Magma at 1600 K borders Bedrock, which conducts no heat, and Perlite at 0.00001 W/(m·K). Perlite's high threshold is 3000 K, so no Phase Transition happens in the first Tick. The existing first-Tick test proves it once its floor foci move to `WORLD_BOTTOM_Y + 24`. That focus already uses the constant.

## Tests

Run `cargo test -p worldgen`, then `cargo test --workspace`.

In `crates/worldgen/tests/generation.rs`:

1. **Rename and update** `the_first_planet_is_16_chunks_around_from_a_floor_at_y_minus_1024_up_to_256` to `…_from_a_floor_at_y_minus_128_up_to_256`. Assert `FIRST_PLANET_BOUNDS == Bounds::wrapped(16, 16).with_vertical_limits(-128, 256).with_floor()` and that `chunk_layers()` is `-4..=7`, which is 12 layers.
2. **`a_planets_floor_is_bedrock_under_eight_cells_of_magma_at_1600_k_and_a_perlite_shell`** (replaces the Bedrock/Magma test). For each of the existing columns:
   - (x, −128, z) is Bedrock with 3,000,000 g.
   - y = −127 to −120 is Magma at exactly 1600 K.
   - y = −119 to −117 is Perlite.
   - y = −116 is neither Magma nor Perlite.
   - Keep the Bedrock conductivity and no-transition assertions.
3. **`the_band_and_the_shell_follow_a_planets_own_bottom`** (replaces `the_floor_and_the_magma_band_follow_a_planets_own_bottom`):
   - On `Bounds::wrapped(3, 5).with_vertical_limits(-256, 128).with_floor()`: −256 is Bedrock, −255 and −248 are Magma, −247 and −245 are Perlite.
   - The −256 band is now Magma, not Igneous Rock, because its temperature no longer follows the gradient.
   - Without a floor: −256 is Magma and −249 is the band's top Cell.
4. **`the_bottom_chunk_layer_is_magma`** becomes **`the_bottom_of_the_sandbox_is_magma_under_perlite`**: in the sandbox's bottom Chunk layer, every Cell at y −128 to −121 is Magma, and every Cell at −120 to −118 is Perlite.
5. **Update `going_down_the_average_temperature_…`**:
   - Expect at least 4 layers holding solids. Comment: 128 Cells below y = 0 is 4 layers, plus whatever hills above y = 0 add.
   - Exclude Magma from the average, since it's a liquid.
   - The bottom layer, holding Bedrock, Perlite and Granite, must still be warmer than the one above it.
6. **Update the pockets test.** Sample columns `(0, 0), (5, -3), (-11, 8), (40, 17), (-63, -50), (90, 2)` in layers −4 to −1 (all four underground layers), so Water, Steam, Carbon Dioxide, Hydrogen and Oxygen caves all still appear. Change the comment to "Water deeper than about 43 Cells … comes out as Steam".
7. **`a_generator_names_every_element_the_layout_needs_that_the_table_lacks`**: a table without Perlite is refused with `missing.names` containing `"Perlite"`.
8. **Fingerprints**: re-pin both pinned tests at revision 3.

## Done when

- [ ] `WORLD_BOTTOM_Y` is −128, `FIRST_PLANET_BOUNDS` is built from the sim constants, and `RULES_REVISION` is 3.
- [ ] Tests 1–8 and the rest of `cargo test --workspace` pass, and `cargo clippy --workspace --all-targets` is clean.
- [ ] **In game**:
  - Create a new World (either Game Mode). Use the Debug Console or flight to go down to y ≈ −110, then dig to the shell.
  - The readout shows Perlite at −117 to −119, Magma at 1600 K below it, and Bedrock at −128 that won't dig.
  - Worlds saved before this step show as incompatible in the World list instead of opening.
- [ ] The README row for step 59 reads **done**.
