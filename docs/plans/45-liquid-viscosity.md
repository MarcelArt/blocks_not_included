# Step 45 · Give liquids a Viscosity

Read [shared conventions](CONVENTIONS.md). Index: [Phase 5](README.md#phase-5--fluid-visuals-and-viscosity).

**Prerequisites**: none. The term **Viscosity** is defined in [CONTEXT.md](../../CONTEXT.md).

## Goal

Every Element gains a `viscosity`, from 1 to 100. It is 1 when a file leaves it out, and only liquids use it. Within liquid flow, a liquid's Viscosity:

- divides the share of a Mass difference it moves sideways per Tick, and
- multiplies how much more a Cell must hold before its edge advances into Vacuum or gas, so a viscous pool stops in a thicker layer.

Falling, layering and shedding over Capacity are unchanged. Magma ships at 10. Water and every other liquid stay at 1, so they behave exactly as today.

This step ends at the simulation and `assets/elements.ron`. No game code changes, apart from Element tables picking up the field through hot reload.

## Starting point

- [crates/sim/src/element.rs](../../crates/sim/src/element.rs):
  - `Element` is a serde struct with `#[serde(deny_unknown_fields)]`. `tint` uses `#[serde(default)]` as the model for an optional field.
  - `Element::new` builds every field. The builder methods (`density`, `tint`, …) follow it.
  - The `static SEALED_EDGE: Element` literal lists every field, so it must gain the new one.
  - `ElementTable::validate_properties` checks each numeric property in one array of `(name, value, in_range)`. `ElementError::InvalidProperty` documents the property names. The `Display` arm maps `"tint"` to `"from 0 to 1"` (around line 366).
- [crates/sim/src/liquid.rs](../../crates/sim/src/liquid.rs):
  - `spreading_offers` reads `settings.liquid_spreading_threshold` (the edge threshold, as a fraction of Capacity) and passes `settings.liquid_spreading_fraction` to `share(from, to, faces, fraction)`.
  - `displace_gas` reuses `spreading_offers`, so Displacement into gas slows down too.
  - The module docs under "# How much moves sideways" describe both values.
- [crates/sim/src/settings.rs](../../crates/sim/src/settings.rs): `liquid_spreading_fraction` is above 0 and at most 0.5. Dividing it by a Viscosity of at least 1 keeps it in range, so nothing overshoots.
- [assets/elements.ron](../../assets/elements.ron): the header comment documents the optional fields. Magma is listed with `density: 2600.0`.
- Saves: [src/saves/format.rs](../../src/saves/format.rs) writes the Element table as RON text (`capture.elements.to_ron()`). Older saves have no `viscosity`, so the serde default reads it as 1. Leave `FORMAT` and `sim::RULES_REVISION` unchanged: the table is saved and checked separately.
- Tests:
  - [crates/sim/tests/elements.rs](../../crates/sim/tests/elements.rs): `a_tint_outside_0_to_1_is_rejected`, `steam_is_the_only_tinted_element_in_the_shipped_file`, `a_table_written_as_an_elements_file_reads_back_identical`, and the `file`/`element`/`rejection_naming` helpers.
  - [crates/sim/tests/liquid.rs](../../crates/sim/tests/liquid.rs): `FULL`, `SPREADING_THRESHOLD` and `column`.
  - [crates/sim/tests/common/mod.rs](../../crates/sim/tests/common/mod.rs): `test_liquid`, `SealedBox`, `Invariants`, `run_ticks` and `assert_at_rest`.

Files to modify: `crates/sim/src/element.rs`, `crates/sim/src/liquid.rs`, `assets/elements.ron`, `crates/sim/tests/elements.rs`, `crates/sim/tests/liquid.rs`.

## Design

1. **The field** (`element.rs`). Add it after `tint`, with a default of 1:

   ```rust
   /// How slowly a liquid of this Element spreads sideways, and how thick a layer it leaves when
   /// it stops: 1 (Water, as fluid as the simulation allows) to 100. It never changes how fast a
   /// liquid falls. Other Phases ignore it.
   #[serde(default = "default_viscosity")]
   pub viscosity: f32,

   fn default_viscosity() -> f32 {
       1.0
   }
   ```

   Set `viscosity: 1.0` in `Element::new` and in `SEALED_EDGE`. Add a builder `pub fn viscosity(mut self, viscosity: f32) -> Self`. Always serialize it, so `to_ron` round-trips the field the way it does `tint`.

2. **Validation.** Append `("viscosity", element.viscosity, (1.0..=100.0).contains(&element.viscosity))` to the array in `validate_properties`. NaN fails it, as with the others. Add `"viscosity" => "from 1 to 100"` to the `Display` arm, and add the name to the `InvalidProperty` doc comment.

3. **Flow** (`liquid.rs`, `spreading_offers`). Scale both values by the source Cell's Element. Both directions across a face hold the same Element, so mirror symmetry holds:

   ```rust
   let viscosity = f64::from(elements.get(source.element).viscosity);
   // Viscosity ≥ 1, so the fraction stays within (0, 0.5] and nothing overshoots.
   let fraction = settings.liquid_spreading_fraction / viscosity;
   // A viscous pool's edge stops in a thicker layer, never more than a full Cell.
   let threshold =
       (f64::from(capacity) * (settings.liquid_spreading_threshold * viscosity).min(1.0)) as u64;
   …
   let grams = share(source.mass_grams, fills_from, faces, fraction);
   ```

   Update the "# How much moves sideways" module docs to say both values are divided or multiplied by the source's Viscosity, and that falling isn't affected.

4. **Data** (`assets/elements.ron`). Add `viscosity: 10.0` to Magma. In the header comment, say that `viscosity` (1 to 100, 1 when left out) makes a liquid spread more slowly and stop in a thicker layer. The game picks it up through the existing hot reload (step 15).

## Tests

Run `cargo test -p sim --test elements --test liquid`, then `cargo test --workspace`.

`crates/sim/tests/elements.rs`:

1. **`a_viscosity_outside_1_to_100_is_rejected`**: files with `viscosity: 0.5`, `101` and `NaN` are each rejected with `ElementError::InvalidProperty { property: "viscosity", .. }`. Through the builder, 1.0 and 100.0 validate and 0.99 doesn't.
2. **`viscosity_is_1_when_left_out`**: a file Element without the field reads back with `viscosity == 1.0`.
3. **`magma_is_ten_times_as_viscous_as_every_other_shipped_element`**: in `SHIPPED_ELEMENTS`, Magma is 10.0 and every other Element is 1.0.
4. **Extend `a_table_written_as_an_elements_file_reads_back_identical`**: give Brine `.viscosity(3.5)` so the field is written and read back.

`crates/sim/tests/liquid.rs`. Add a `VISCOUS` test liquid, `test_liquid("TestLava", 1_000.0).viscosity(10.0)`, so its Capacity is also `FULL`. Each test runs Ticks through `run_ticks` with `Invariants`, which checks Mass conservation every Tick.

5. **`a_viscous_liquid_moves_a_tenth_as_much_sideways_per_tick`**:
   - Setup: a sealed corridor two Cells long, from (0, 0, 0) to (1, 0, 0). 200,000 g sits at x = 0 and x = 1 is Vacuum.
   - Action: one Tick.
   - Expected for Water: 100,000 / 100,000, since 0.5 × 200,000 ÷ 1 face = 100,000.
   - Expected for `VISCOUS`: 190,000 / 10,000, since 0.05 × 200,000 ÷ 1 = 10,000.
6. **`a_viscous_pool_evens_out_within_itself_more_slowly`**:
   - Setup: the same corridor with 200,000 g and 100,000 g of the same liquid.
   - Action: one Tick.
   - Expected: Water ends at 150,000 / 150,000. `VISCOUS` ends at 195,000 / 105,000, since 0.05 × 100,000 = 5,000.
7. **`a_viscous_edge_stops_in_a_thicker_layer`**:
   - Setup: a corridor three Cells long with 90,000 g at x = 0.
   - Expected for Water: some Mass reaches x = 1 in the first Tick, since 90,000 ≥ 1% of `FULL` = 10,000.
   - Expected for `VISCOUS`: nothing leaves x = 0 in 50 Ticks, since 90,000 < 10% of `FULL` = 100,000. `assert_at_rest` holds.
8. **`a_viscous_liquid_falls_one_cell_per_tick_like_water`**:
   - Setup: the 8-Cell `column`, with 500,000 g of `VISCOUS` at the top.
   - Expected: after 6 Ticks the bottom Cell is still Vacuum. After 7 it holds all 500,000 g. This matches `a_liquid_in_a_sealed_column_of_vacuum_ends_up_at_the_bottom`.
9. **`a_viscous_pool_covers_less_floor_than_water_and_comes_to_rest`**:
   - Setup: the 5 × 4 × 5 box from `liquid_in_a_flat_bottomed_sealed_box_settles_into_a_level_layer`, with two full Cells stacked in a corner.
   - Action: up to 3,000 Ticks.
   - Expected: Water covers all 25 floor Cells. `VISCOUS` covers fewer than 25, nothing remains above y = 0, and `assert_at_rest` holds.
   - The exact count depends on rounding, so assert only the inequality. Pin the measured value in a comment.

## Done when

- [ ] Tests 1–9 pass, along with every existing test in `crates/sim/tests/liquid.rs` (Water's Viscosity of 1 leaves them unchanged), and `cargo test --workspace` and `cargo clippy --workspace --all-targets` are clean.
- [ ] `assets/elements.ron` gives Magma `viscosity: 10.0`, and its header documents the field.
- [ ] **In game** (Sandbox):
  - Place a Cell of Magma and a Cell of Water side by side on flat ground with the god tools. The Water spreads into a thin sheet within a few seconds. The Magma creeps out over many seconds and stops as a visibly thicker crust.
  - With the game running, set Magma's `viscosity` to `1.0` in `assets/elements.ron`. Newly placed Magma then spreads like Water.
- [ ] The README row for step 45 reads **done**.
