# Step 60 · Generate ore veins

Read [shared conventions](CONVENTIONS.md). Index: [Phase 6](README.md#phase-6--a-livelier-planet).

**Prerequisites**: [57](57-new-elements.md) (the ore Elements) and [59](59-shallow-floor.md) (the −128 floor these height ranges fit in).

## Goal

Small blobs of ore, a few Cells across, replace Granite underground. Each ore has its own height range and rarity:

| Ore | y range | Rarity |
|---|---|---|
| Coal Ore | −50 to +30 | common |
| Copper Ore | −80 to −10 | uncommon |
| Iron Ore | −110 to −30 | uncommon |
| Gold Ore | −116 to −80 | rare |

Ores replace only Granite: never Dirt, Sand, Sandstone, Ice, pockets, caves, the Perlite shell or the Magma band. Every ore stays at or above y = −116, even in a gap in the shell, where step 59 leaves Granite at −119 to −117. Biomes don't change where ore appears. Ore Cells take the ground's temperature like the Granite they replace. Gold Ore touching nothing hotter than its surroundings stays solid: the shell keeps the Magma's heat off it. Over a gap, heat creeps up through the Granite in play, so Gold Ore there may melt in time. Like every Planet field, the veins continue across each Seam. `worldgen::RULES_REVISION` becomes 4.

The values are tuning proposals.

## Starting point

- [crates/worldgen/src/layout.rs](../../crates/worldgen/src/layout.rs):
  - `Terrain` holds one `FastNoiseLite` per field.
  - `Terrain::new` seeds each with `noise(seed, salt::…, frequency)`. The salts live in `mod salt`, values 1–6.
  - `Terrain::pocket(column, y)` shows the pattern for a 3D blob field sampled through `column.samples.sample(|x, z| field.get_noise_3d(x, y, z))`, which makes it seamless on a Planet.
  - `POCKET_FREQUENCY = 1/16` and `POCKET_THRESHOLD = 0.7` give "small blobs, a few Cells across".
- [crates/worldgen/src/lib.rs](../../crates/worldgen/src/lib.rs): `Generator::intended`, after step 59. Below the surface, the order is Magma band, Perlite shell, caves, the Dirt layer, then `match self.terrain.pocket(column, pos.y)`, whose `None` arm is Granite. `Generator` finds each Element by name in `with_bounds`, and reports any missing through `MissingElements`.
- [crates/worldgen/tests/generation.rs](../../crates/worldgen/tests/generation.rs):
  - `underground_there_are_oxygen_caves_and_pockets_…` is the model for a census test.
  - The `Planet` helper (line 423) reads Cells by any address.
  - `caves_and_pockets_continue_across_each_seam_and_the_corner` (line 857) is the model for a seam test.
  - `seam_pairs` (line 508).
  - Both fingerprint tests.

Files to modify: `crates/worldgen/src/layout.rs`, `crates/worldgen/src/lib.rs`, `crates/worldgen/tests/generation.rs`.

## Design

1. **The fields** (`layout.rs`). One blob field per ore, each with its own salt (7–10: step 59's shell gaps took 6), sharing one frequency:

   ```rust
   /// Ore replaces Granite where its blob field lies above its threshold, within its heights.
   /// Each blob is a few Cells across. Rarer ores have higher thresholds.
   const ORE_FREQUENCY: f32 = 1.0 / 12.0;

   #[derive(Clone, Copy, Debug, PartialEq, Eq)]
   pub(crate) enum Ore {
       Coal,
       Copper,
       Iron,
       Gold,
   }

   /// Each ore, from rarest to most common: where blobs overlap, the rarer ore wins.
   pub(crate) const ORES: [(Ore, std::ops::RangeInclusive<i32>, f32); 4] = [
       (Ore::Gold, -116..=-80, 0.80),
       (Ore::Iron, -110..=-30, 0.72),
       (Ore::Copper, -80..=-10, 0.72),
       (Ore::Coal, -50..=30, 0.62),
   ];
   ```

   Add `ores: [FastNoiseLite; 4]` to `Terrain`, in `ORES` order, seeded in `Terrain::new`, and:

   ```rust
   /// The ore at `y` in `column`, if Granite there gives way to one.
   pub fn ore(&self, column: &Column, y: i32) -> Option<Ore> {
       let yf = f64::from(y);
       ORES.iter().zip(&self.ores).find_map(|((ore, heights, threshold), field)| {
           (heights.contains(&y)
               && column.samples.sample(|x, z| field.get_noise_3d(x, yf, z)) > *threshold)
               .then_some(*ore)
       })
   }
   ```

2. **The generator** (`lib.rs`). Find `"Coal Ore"`, `"Copper Ore"`, `"Iron Ore"` and `"Gold Ore"` in `with_bounds`. In `intended`, let a pocket win, then an ore, then Granite:

   ```rust
   match self.terrain.pocket(column, pos.y) {
       Some(Pocket::Water) => self.water,
       Some(Pocket::CarbonDioxide) => self.carbon_dioxide,
       Some(Pocket::Hydrogen) => self.hydrogen,
       None => match self.terrain.ore(column, pos.y) {
           Some(Ore::Coal) => self.coal_ore,
           Some(Ore::Copper) => self.copper_ore,
           Some(Ore::Iron) => self.iron_ore,
           Some(Ore::Gold) => self.gold_ore,
           None => self.granite,
       },
   }
   ```

   Update the module docs, then bump `RULES_REVISION` to 4 and re-pin both fingerprints.

3. **Tune the thresholds against the census test** (Tests, 1). If a share falls outside its bounds, adjust only that ore's threshold, and record the measured shares in a comment beside `ORES`.

## Tests

Run `cargo test -p worldgen`, then `cargo test --workspace`.

In `crates/worldgen/tests/generation.rs`, sample the sandbox generator (seed 21) in Chunk layers −4 to 0, at the columns `(0, 0), (5, -3), (-11, 8), (40, 17), (-63, -50), (90, 2), (-20, 70), (33, -88)`:

1. **`each_ore_lies_only_within_its_heights_and_some_of_each_appears`**:
   - Count each ore's Cells, and the Granite plus ore Cells, by y.
   - Every ore Cell lies within its own range.
   - Each ore makes up a share of its range's Granite plus ore Cells within these bounds: Coal 2–12%, Copper 0.5–6%, Iron 0.5–6%, Gold 0.1–3%.
   - Gold's share is below Iron's.
2. **`ore_lies_only_where_granite_would`**: with `Planet` on `FIRST_PLANET_BOUNDS` (seed 21), for every ore Cell in the sampled columns:
   - it lies at least `Planet::dirt_depth(x, z)` Cells below `Planet::surface_y(x, z)`, so never in the Dirt layer. (A flat 5 Cells, the thickest Dirt, fails where the Dirt is 3 or 4 Cells thick and Coal lies right under it.) Where a cave breaks through the surface, both helpers shrink together, so the check stays sound;
   - it lies at or above y = −116, so never in the Perlite shell or the Magma band.

   Also check that every Element but Granite fills exactly as many Cells in those Chunks as at step 59, and that Granite plus ore fills as many as Granite did: caves, pockets, Dirt, the shell and the band are decided before ore.
3. **`ore_veins_continue_across_each_seam_and_the_corner`**: on `FIRST_PLANET_BOUNDS`, use `seam_pairs` as in the caves test. Across each seam pair, ore Cells on one side have ore of the same kind on the other side at least as often as within the Planet's interior, within the same tolerance that test uses.
4. **`a_generator_names_every_element_the_layout_needs_that_the_table_lacks`**: a table without the four ores is refused, naming all four.
5. **`the_first_tick_…_makes_no_phase_transition`** keeps passing. Add a focus at `(0, -100, 0)`, among the Gold and Iron.
6. **Fingerprints**: re-pin both at revision 4.

## Done when

- [x] `RULES_REVISION` is 4, and `ORES` documents the measured shares.
- [x] Tests 1–6 pass, `cargo test --workspace` passes, and `cargo clippy --workspace --all-targets` is clean.
- [ ] **In game** (new Sandbox World):
  - With the Element Overlay on, fly down through a cave system. Coal shows near the surface, Copper and Iron further down, and Gold only near the Perlite shell.
  - Digging an ore Cell in Survival takes 6 s (30 Ticks).
- [ ] The README row for step 60 reads **done**.
