# Step 61 · Generate Temperate, Desert and Tundra Biomes

Read [shared conventions](CONVENTIONS.md). Index: [Phase 6](README.md#phase-6--a-livelier-planet).

**Prerequisites**:
- [57](57-new-elements.md): Grass, Sand, Sandstone.
- [58](58-loose-sand-falls.md): Sand is Loose, so the "nothing collapses on load" check means something.
- [59](59-shallow-floor.md): the 2 K/Cell gradient.
- [60](60-ore-veins.md): lands first, so the fingerprints are bumped in order.

The term **Biome** is defined in [CONTEXT.md](../../CONTEXT.md).

## Goal

A Planet's surface is split into three Biomes. Each has its own ground Elements and starting temperatures:

| Biome | Ground, from the surface down | Atmosphere | Ground surface |
|---|---|---|---|
| Temperate | 1 Cell of Grass, then Dirt, 3–5 Cells in all | 293 K | 288 K |
| Desert | 3–5 Cells of Sand, then 10–20 Cells of Sandstone | 318 K | 313 K |
| Tundra | a 1–2 Cell Ice sheet, then Dirt, 3–5 Cells in all | 253 K | 258 K |

- **Below the surface layers**, Granite, caves, pockets and ores are as before. The ground warms 2 K per Cell of depth from its Biome's surface temperature. So Tundra's shallow Water pockets come out as Ice, and the Desert's deep ones as Steam, by the existing Phase Transition rules.
- **Layout**: Biomes come from a seamless 2D noise along x and z. Each patch is roughly 128–256 Cells across, so the 512 × 512 Planet holds about 4–8.
- **Spawn**: the spawn column (0, 0) and everything within 64 Cells of it, measured around the Planet, is always Temperate.
- **Borders**: temperatures blend over about 32 Cells. Surface Elements switch along a slightly noisy edge.
- **No collapse on load**: a Sand Cell is never generated over a cave, so no Sand falls on the first Tick.
- `worldgen::RULES_REVISION` becomes 5.
- `worldgen::Biome` and `Generator::biome(x, z)` become public, for the readout in step 62.

## Starting point

- [crates/worldgen/src/layout.rs](../../crates/worldgen/src/layout.rs):
  - `Terrain::column(x, z)` returns `Column { surface_y, dirt_depth, samples }`.
  - `Samples::of(x, z, around)` and `Samples::sample` blend the four lap samples, so any 2D field sampled through them is seamless.
  - `DIRT_DEPTH_CELLS = (3, 5)`.
  - `ATMOSPHERE_TEMPERATURE_K = 293.0`, and `SURFACE_TEMPERATURE_K = 288.0` inside `ground_temperature(depth)`.
  - `mod salt` holds the noise salts. After step 60 the highest salt is 10: the ores took 7–10.
- [crates/worldgen/src/lib.rs](../../crates/worldgen/src/lib.rs):
  - `Generator::intended(pos, column)` returns `(self.oxygen, ATMOSPHERE_TEMPERATURE_K)` above the surface. Below it, it uses `ground_temperature(depth)`, and the Dirt layer is `depth < column.dirt_depth`.
  - `Generator` has no `ice`, `grass`, `sand` or `sandstone` fields yet. Ice appears today only through `Transitions::follow`.
  - The module docs describe "Rolling hills around y = 0 under an Oxygen Atmosphere; a few Cells of Dirt over Granite".
- Spawn: `just_above_surface(source, elements, bounds, 0, 0)` ([src/sim_bridge.rs](../../src/sim_bridge.rs) line 976) puts a new World's player above column (0, 0).
- [crates/worldgen/tests/generation.rs](../../crates/worldgen/tests/generation.rs):
  - `a_chunk_well_above_the_surface_is_all_oxygen_at_atmosphere_mass_and_temperature` (line 170) expects one Atmosphere temperature everywhere. Its Chunk sits over spawn, so 293 K still holds there.
  - `the_surface_and_the_dirt_continue_across_each_seam_and_the_corner` (line 804).
  - `hills_caves_and_pockets_fill_a_planet_halfway_round_as_beside_its_seams` (line 891).
  - `the_first_tick_…_makes_no_phase_transition` (line 315).
  - The `Planet` helper with `surface_y` (line 423).
  - Both fingerprint tests.
- Step 58's `loose::fall` runs in every Tick, so a generated Sand Cell over gas would fall on the first Tick.

Files to modify: `crates/worldgen/src/layout.rs`, `crates/worldgen/src/lib.rs`, `crates/worldgen/tests/generation.rs`.

New file: `crates/worldgen/src/biome.rs`.

## Design

1. **The Biome and its climate** (`biome.rs`, new, re-exported from `lib.rs`):

   ```rust
   /// A region of a Planet's surface with its own ground Elements and starting temperatures
   /// (`CONTEXT.md`).
   #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
   pub enum Biome {
       Temperate,
       Desert,
       Tundra,
   }

   impl Biome {
       pub fn name(self) -> &'static str { /* "Temperate", "Desert", "Tundra" */ }
       /// The Atmosphere's temperature over this Biome, and the ground's at its surface.
       pub(crate) fn temperatures_k(self) -> (f32, f32) {
           match self {
               Biome::Temperate => (293.0, 288.0),
               Biome::Desert => (318.0, 313.0),
               Biome::Tundra => (253.0, 258.0),
           }
       }
   }
   ```

2. **The fields** (`layout.rs`). Add three 2D fields with new salts (11–13):
   - `climate`, at frequency 1/192, which gives patches of about 128–256 Cells;
   - `border_jitter`, at frequency 1/24;
   - `sandstone_depth`, at frequency 1/32.

   Sample each through `samples.sample`. Then:

   ```rust
   /// Climate below −CLIMATE_SPLIT is Tundra, above CLIMATE_SPLIT Desert, and Temperate between.
   const CLIMATE_SPLIT: f32 = 0.3;
   /// Temperatures blend across at least `CLIMATE_BLEND_CELLS` either side of each split: where
   /// the climate changes steeply, the blend widens to match, so it spans about 32 Cells at any
   /// border. It also spans at least `CLIMATE_BLEND` of climate either side, so it never narrows
   /// to nothing where the climate is flat.
   const CLIMATE_BLEND: f32 = 0.1;
   const CLIMATE_BLEND_CELLS: f32 = 16.0;
   /// How far the noisy edge moves the split for surface Elements, not temperatures.
   const BORDER_JITTER: f32 = 0.06;
   /// Within this many Cells of the spawn column the climate is held Temperate, and it fades
   /// in fully by `SPAWN_FADE_CELLS.1`.
   const SPAWN_FADE_CELLS: (f32, f32) = (64.0, 160.0);
   ```

   - Hold spawn Temperate by scaling the raw climate by `smoothstep(64, 160, distance_to_spawn)`. Measure the distance around the Planet: on a wrapped Planet, `min(x, around_x − x)` along each axis. In the sandbox, use the plain distance from (0, 0).
   - Pick the Biome for surface Elements from `climate + jitter × BORDER_JITTER` against `±CLIMATE_SPLIT`.
   - Blend the temperatures from the climate *without* jitter, across `blend` either side of each split: `CLIMATE_BLEND.max(slope × CLIMATE_BLEND_CELLS)`, where `slope` is how much the climate changes per Cell, from central differences of the climate at the four neighbouring columns (canonical addresses, so across a seam too):

   ```rust
   /// The Atmosphere's and the ground surface's temperature at `climate`: each Biome's own away
   /// from the splits, blended smoothly across `blend` either side of each.
   fn temperatures_k(climate: f32, blend: f32) -> (f32, f32) {
       let lerp = |a: (f32, f32), b: (f32, f32), t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
       let step = |edge: f32| smoothstep(edge - blend, edge + blend, climate);
       let tundra_to_temperate = lerp(Biome::Tundra.temperatures_k(), Biome::Temperate.temperatures_k(), step(-CLIMATE_SPLIT));
       lerp(tundra_to_temperate, Biome::Desert.temperatures_k(), step(CLIMATE_SPLIT))
   }
   ```

   `Column` gains `biome: Biome`, `air_k: f32`, `surface_k: f32` and `sandstone_depth: i32` (10–20, chosen like `dirt_depth`). `ground_temperature(depth)` becomes `Column::ground_k(depth) = surface_k + TEMPERATURE_GRADIENT_K_PER_CELL × depth`. Only arithmetic, square roots and the existing noise go into these, which IEEE 754 rounds the same on every platform (ADR 0005).

   **Measured during implementation.** The first plan blended across a fixed ±0.15 of climate. Over the first Planet with seeds 0–11, the climate where it crosses a split changes by 0.016 per Cell at the median and up to 0.044, about 5.7 times its median slope over the whole Planet. So a fixed ±0.15 spanned only 18 Cells at the median border and 11 at the steepest tenth, and neighbouring columns' Atmospheres differed by up to 8.8 K, failing test 5. Tuning only the frequency and the blend passed test 5 at 1/320 and ±0.2, but borders then blended over 45 Cells at the median and up to 113, and patches grew 1.7 times wider with the frequency. Widening the blend to at least 16 Cells either side keeps 1/192: 9 borders in 10 blend over 32 Cells, the gentlest further, and neighbours differ by at most 3.3 K. A floor of 0.1 rather than 0.15 lets more Temperate columns start at 293 K; 0.05 lets neighbours differ by 4.0 K. The measurements are recorded beside the constants.

3. **The generator** (`lib.rs`):
   - Find `"Grass"`, `"Sand"`, `"Sandstone"` and `"Ice"` in `with_bounds`.
   - In `intended`, return `(self.oxygen, column.air_k)` above the surface.
   - Below the surface, keep the floor, band, shell and cave checks first. Then replace the Dirt layer with the Biome's layers:

   ```rust
   let surface_layers = match column.biome {
       Biome::Temperate if depth == 0 => Some(self.grass),
       Biome::Temperate | Biome::Tundra if depth < column.dirt_depth => Some(
           if column.biome == Biome::Tundra && depth < ice_sheet(column) { self.ice } else { self.dirt },
       ),
       Biome::Desert if depth < column.dirt_depth => Some(
           // Sand over a cave would fall on the first Tick, so it comes out as Sandstone.
           if self.terrain.is_cave(column, pos.y - 1, depth + 1) { self.sandstone } else { self.sand },
       ),
       Biome::Desert if depth < column.dirt_depth + column.sandstone_depth => Some(self.sandstone),
       _ => None,
   };
   ```

   Here `ice_sheet(column)` is 2 where `dirt_depth >= 4`, else 1. Pockets and ores, then Granite, follow when `surface_layers` is `None`. Every ground Cell takes `column.ground_k(depth)`.

   `Transitions::follow` still runs on every Cell. So Ice on a border warmer than 273.15 K comes out as Water, and Grass never sees 333 K, because the Desert's ground is at most 313 K.
4. **Public lookup**:

   ```rust
   /// The Biome of the column at `x`, `z`, by any address: what decides its surface Elements.
   pub fn biome(&self, x: i32, z: i32) -> Biome {
       let pos = self.bounds.canonical_cell(CellPos::new(x, 0, z));
       self.terrain.column(pos.x, pos.z).biome
   }
   ```

5. Update the module docs in `lib.rs` and `layout.rs`, then bump `RULES_REVISION` to 5 and re-pin both fingerprints. Tune `CLIMATE_BLEND` and the climate frequency only if tests 1 and 5 fail, and record what was measured beside the constants. (Test 5 failed; see **Measured during implementation** above.)

## Tests

Run `cargo test -p worldgen`, then `cargo test --workspace`. All tests use `FIRST_PLANET_BOUNDS` through `Planet` or `planet_generator`.

In `crates/worldgen/tests/generation.rs`:

1. **`a_planet_holds_all_three_biomes`**: for seeds 3, 7 and 11, sample `generator.biome(x, z)` every 8 Cells over the 512 × 512 Planet. Each Biome covers at least 10% of the samples.
2. **`the_spawn_is_always_temperate`**: for seeds 0–19, every column within 48 Cells of spawn is Temperate, measured around the Planet. That includes (0, 0), (40, 20), (511, 5), (3, 500) and (480, 490).
3. **`each_biome_has_its_own_surface_layers`**: for sampled columns whose Biome matches every column within 8 Cells, and where no cave lies within 25 Cells of the surface:
   - Temperate: Grass at `surface_y`, then Dirt, 3–5 ground Cells in all, then non-Dirt.
   - Desert: 3–5 Sand, then 10–20 Sandstone.
   - Tundra: 1–2 Ice, then Dirt, 3–5 in all.
4. **`each_biome_starts_at_its_own_temperatures`**: in columns 40 Cells inside their Biome (`TEMPERATURE_CORE_CELLS`), these hold within 0.01 K:
   - the Atmosphere Cell 10 above the surface is at 293 / 318 / 253 K;
   - the surface Cell at 288 / 313 / 258 K;
   - the Cell 20 Cells down at the surface temperature + 40 K.

   Test 3's 8 Cells is too shallow here. Borders blend over about 32 Cells, so only 1,405 of 2,023 such columns start at their Biome's own temperatures. At 32 Cells, 3 of 256 Temperate columns still lean towards a Biome whose climate comes close but never crosses.
5. **`temperatures_blend_across_biome_borders`**: along 4 full laps in x (z = 0, 100, 250, 400) and 4 in z, neighbouring columns' Atmosphere temperatures 10 Cells above the surface differ by at most 4 K. Comment: 65 K over about 32 Cells is about 2 K per Cell; the bound allows the noise's steeper spots.
6. **`no_sand_is_generated_over_anything_it_could_fall_into`**:
   - For every Sand Cell in Chunk layers −2 to 1 at 20 Desert-core columns, the Cell below is a solid.
   - Then, with `Simulation::with_bounds` over that generator, focus a fully Active Region on a Desert core column. Record every Sand position, run one Tick, and assert the positions are unchanged.
7. **`biomes_and_temperatures_continue_across_each_seam_and_the_corner`**: using `seam_pairs`, the two columns of each pair share a Biome at least as often as interior neighbours do, within the existing seam test's tolerance. Their Atmosphere temperatures differ by at most 4 K.

   Tests 5 and 7 read the Atmosphere at y = 50. The surface stays within 40 Cells of y = 0, so that is at least 10 Cells above it, and the Atmosphere is as warm all the way up a column.
8. **`the_first_tick_…_makes_no_phase_transition`**: add foci at one Desert-core and one Tundra-core surface column, found by scanning `biome()` for seed 13.
9. **`a_generator_names_every_element_the_layout_needs_that_the_table_lacks`**: Grass, Sand, Sandstone and Ice are each named when missing.
10. **Fingerprints**: re-pin both at revision 5.

Existing tests changed with the layout:

- `a_chunk_well_above_the_surface_…`: the sky is Oxygen at 1,430 g everywhere, as warm all the way up each column, from 253 K to 318 K, and 293 K over spawn.
- `the_surface_and_the_dirt_continue_…`: the `Planet` helper `dirt_depth` becomes `top_layer_cells`, counting Grass, Dirt and Sand. Ice is left out because Tundra Water pockets freeze into it. Layer depths are compared only between columns of one Biome; borders are test 7's.
- `ore_lies_only_where_granite_would`: re-pinned census for seed 21. It was measured with ore switched off and on, and only Granite and ore differ.
- Added `every_biome_is_named_as_the_glossary_names_it` for `Biome::name`.

## Done when

- [x] `worldgen::Biome` and `Generator::biome` are public, and `RULES_REVISION` is 5.
- [x] Tests 1–10 pass, `cargo test --workspace` passes, and `cargo clippy --workspace --all-targets` is clean.
- [x] **In game** (new World of each Game Mode):
  - You spawn on Grass.
  - Flying out a few hundred metres finds Sand dunes and an Ice sheet.
  - The readout's Cell temperature at head height reads about 45 °C over the Desert and about −20 °C over the Tundra, blending over roughly 30 m at a border.
  - Digging the Sandstone under Sand drops the Sand above it.
  - In Survival, the body cools noticeably faster standing in the Tundra than in the Temperate, as the Body panel's temperature shows.
- [x] The README row for step 61 reads **done**.

## In-game check

The user ran the in-game checks on 19 December 2026 and confirmed every item above.
