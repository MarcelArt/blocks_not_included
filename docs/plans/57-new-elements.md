# Step 57 · Add Grass, ores, Sand, metals and Perlite

Read [shared conventions](CONVENTIONS.md). Index: [Phase 6](README.md#phase-6--a-livelier-planet).

**Prerequisites**: none. It can land before or after [56](56-seal-the-ceiling.md).

## Goal

Fourteen new Elements ship in `assets/elements.ron`, and how long each solid takes to dig becomes data. Nothing generates the new Elements yet (steps 59–61 do), but every one of them can be placed from the Sandbox palette, dug and carried in Survival, heated and melted:

| Element | Phase | Melts or turns into | Freezes into | Dig Ticks |
|---|---|---|---|---|
| Grass | solid | Dirt above 333.15 K | — | 10 |
| Sand | solid | Magma above 1500 K | — | 5 |
| Sandstone | solid | Magma above 1500 K | — | 15 |
| Coal Ore | solid | never | — | 15 |
| Copper Ore | solid | Molten Copper above 1358 K | — | 30 |
| Iron Ore | solid | Molten Iron above 1811 K | — | 30 |
| Gold Ore | solid | Molten Gold above 1337 K | — | 30 |
| Molten Copper | liquid, Viscosity 3 | — | Copper below 1357 K | — |
| Molten Iron | liquid, Viscosity 5 | — | Iron below 1810 K | — |
| Molten Gold | liquid, Viscosity 3 | — | Gold below 1336 K | — |
| Copper | solid | Molten Copper above 1358 K | — | 30 |
| Iron | solid | Molten Iron above 1811 K | — | 30 |
| Gold | solid | Molten Gold above 1337 K | — | 30 |
| Perlite | solid, conducts almost no heat | Magma above 3000 K | — | 100 |

An ore keeps all its Mass when it melts: there is no slag. Ice (5), Dirt (10), Granite (20) and Igneous Rock (20) keep their dig times. Bedrock still can't be dug.

Sand becomes **Loose** in step 58. The molten metals glow like Magma from step 65, and the new solids get tiles in steps 63–64. Until then they draw with the white fallback tile in their Element colour, and the molten metals use the flat liquid tile.

## Starting point

- [crates/sim/src/element.rs](../../crates/sim/src/element.rs):
  - `Element` (line 116), `#[serde(deny_unknown_fields)]`. `viscosity` (line 141) is the model for a defaulted field.
  - `Element::dig_ticks` (lines 156–165) is hard-coded by name: Ice 5, Dirt 10, other solids 20, and `None` for Bedrock and non-solids.
  - Its callers are all in [crates/sim/src/inventory.rs](../../crates/sim/src/inventory.rs): lines 147, 176, 208, 215 and 235.
  - The `static SEALED_EDGE: Element` literal (lines 419–430) lists every field.
  - `Element::new` (line 173) and its builders.
  - `ElementTable::validate_properties` range table (lines 561–579), and the `InvalidProperty` range text in `Display` (lines 387–392).
  - `Side::allows` (line 86) accepts a `high` transition only into a *less* condensed Phase, and a `low` one only into a *more* condensed Phase. So Grass → Dirt, solid to solid, is refused today with `ElementError::WrongDirection`.
- [assets/elements.ron](../../assets/elements.ron): eleven Elements, Oxygen to Bedrock. Its header says to append, never reorder or rename, and documents each optional field.
- Saves store the Element table as RON text, so new defaulted fields need no `FORMAT` bump ([src/saves/format.rs](../../src/saves/format.rs), the comment near line 363). A development build restores each World with the table it was saved with (`RulesPolicy::AsSaved`). A shipped build refuses a save whose table differs from the shipped one (`check_rules`, [src/saves/mod.rs](../../src/saves/mod.rs) line 556). That's expected here.
- The Sandbox palette lists every non-Vacuum Element automatically (`draw_palette`, [src/tools/palette.rs](../../src/tools/palette.rs) line 176). `src/tools/slots.rs` (`icon`, line 5) has hand-made icons only for Granite, Dirt, Ice and Igneous Rock. The rest use its default, which is fine for now.
- Tests in [crates/sim/tests/elements.rs](../../crates/sim/tests/elements.rs) that pin today's file:
  - `steam_is_the_only_tinted_element_in_the_shipped_file`
  - `magma_is_ten_times_as_viscous_as_every_other_shipped_element`
  - `a_table_written_as_an_elements_file_reads_back_identical`
  - helpers `SHIPPED_ELEMENTS` (line 6), `element` (line 22), `file` (line 30), `rejection_naming` (line 35)
- [crates/sim/tests/inventory.rs](../../crates/sim/tests/inventory.rs) covers digging.

Files to modify: `crates/sim/src/element.rs`, `assets/elements.ron`, `crates/sim/tests/elements.rs`, `crates/sim/tests/inventory.rs`, `crates/sim/tests/phase_transitions.rs`.

## Design

1. **`dig_ticks` as data** (`element.rs`). Add a field after `viscosity`, defaulted so older files and saves read unchanged:

   ```rust
   /// How many Ticks a Survival player digs to take a whole Cell of this solid: from 1 to 1000,
   /// 20 when left out. Other Phases, and Bedrock, are never dug, whatever it says.
   #[serde(default = "default_dig_ticks")]
   pub dig_ticks: u32,

   fn default_dig_ticks() -> u32 {
       20
   }
   ```

   Rename the method so it doesn't shadow the field, and keep its contract:

   ```rust
   /// How many Ticks digging a Cell of this Element takes, or `None` if it can't be dug.
   pub fn ticks_to_dig(&self) -> Option<u32> {
       (self.phase == Phase::Solid && self.name != "Bedrock").then_some(self.dig_ticks)
   }
   ```

   Update the five callers in `inventory.rs`. Set `dig_ticks: 20` in `Element::new` and `SEALED_EDGE`, and add a builder `dig_ticks(mut self, ticks: u32)`. Validate it in `validate_properties`, as `("dig_ticks", element.dig_ticks as f32, (1..=1000).contains(&element.dig_ticks))`, with `Display` text "from 1 to 1000". Always serialize it, as `viscosity` is.

2. **Same-Phase transitions.** Let a threshold lead into the same Phase, so Grass can wither into Dirt. In `Side::allows`, accept `to >= from` for `Low` and `to <= from` for `High`. The Vacuum check (`condensation()` is `None`) and the hysteresis check in `validate_transition` are unchanged. Update the docs on `Transition`/`allows` and the `WrongDirection` message to say "into the same or a less condensed Phase" (and the reverse for low). The glossary's **Phase Transition** never required a change of Phase.

3. **The data** (`assets/elements.ron`). Append, in this order, after Bedrock. Values are tuning proposals from real minerals and metals. Density is kg/m³, specific heat J/(g·K), conductivity W/(m·K).

   ```ron
   (name: "Grass", phase: Solid, color: (0.30, 0.55, 0.18), density: 1400.0, specific_heat: 0.9,
    conductivity: 0.4, dig_ticks: 10,
    // Withers into the Dirt it grows on when scorched.
    high: Some((temperature_k: 333.15, into: "Dirt"))),
   (name: "Sand", phase: Solid, color: (0.86, 0.78, 0.55), density: 1600.0, specific_heat: 0.83,
    conductivity: 0.27, dig_ticks: 5, high: Some((temperature_k: 1500.0, into: "Magma"))),
   (name: "Sandstone", phase: Solid, color: (0.80, 0.66, 0.44), density: 2300.0,
    specific_heat: 0.92, conductivity: 1.7, dig_ticks: 15,
    high: Some((temperature_k: 1500.0, into: "Magma"))),
   (name: "Coal Ore", phase: Solid, color: (0.16, 0.15, 0.15), density: 1350.0,
    specific_heat: 1.26, conductivity: 0.26, dig_ticks: 15),
   (name: "Copper Ore", phase: Solid, color: (0.62, 0.42, 0.30), density: 4200.0,
    specific_heat: 0.54, conductivity: 4.5, dig_ticks: 30,
    high: Some((temperature_k: 1358.0, into: "Molten Copper"))),
   (name: "Iron Ore", phase: Solid, color: (0.52, 0.30, 0.24), density: 5200.0,
    specific_heat: 0.65, conductivity: 6.0, dig_ticks: 30,
    high: Some((temperature_k: 1811.0, into: "Molten Iron"))),
   (name: "Gold Ore", phase: Solid, color: (0.70, 0.62, 0.40), density: 3200.0,
    specific_heat: 0.40, conductivity: 2.0, dig_ticks: 30,
    high: Some((temperature_k: 1337.0, into: "Molten Gold"))),
   (name: "Molten Copper", phase: Liquid, color: (1.0, 0.45, 0.20), density: 8000.0,
    specific_heat: 0.53, conductivity: 160.0, tint: 0.95, viscosity: 3.0,
    low: Some((temperature_k: 1357.0, into: "Copper"))),
   (name: "Molten Iron", phase: Liquid, color: (1.0, 0.55, 0.25), density: 7000.0,
    specific_heat: 0.82, conductivity: 40.0, tint: 0.95, viscosity: 5.0,
    low: Some((temperature_k: 1810.0, into: "Iron"))),
   (name: "Molten Gold", phase: Liquid, color: (1.0, 0.75, 0.25), density: 17300.0,
    specific_heat: 0.13, conductivity: 100.0, tint: 0.95, viscosity: 3.0,
    low: Some((temperature_k: 1336.0, into: "Gold"))),
   (name: "Copper", phase: Solid, color: (0.85, 0.50, 0.30), density: 8960.0,
    specific_heat: 0.385, conductivity: 400.0, dig_ticks: 30,
    high: Some((temperature_k: 1358.0, into: "Molten Copper"))),
   (name: "Iron", phase: Solid, color: (0.60, 0.60, 0.62), density: 7870.0,
    specific_heat: 0.449, conductivity: 80.0, dig_ticks: 30,
    high: Some((temperature_k: 1811.0, into: "Molten Iron"))),
   (name: "Gold", phase: Solid, color: (1.0, 0.82, 0.30), density: 19300.0,
    specific_heat: 0.129, conductivity: 318.0, dig_ticks: 30,
    high: Some((temperature_k: 1337.0, into: "Molten Gold"))),
   (name: "Perlite", phase: Solid, color: (0.72, 0.70, 0.76), density: 2300.0,
    specific_heat: 1.0, conductivity: 0.00001, dig_ticks: 100,
    // Insulates: practically no heat crosses it, and it melts only far beyond any heat the
    // world holds.
    high: Some((temperature_k: 3000.0, into: "Magma"))),
   ```

   Write them in the file's existing multi-line style, one field per line. Add `dig_ticks: 5` to Ice and `dig_ticks: 10` to Dirt. Granite and Igneous Rock keep the default 20. In the header comment, document `dig_ticks` (1 to 1000, 20 when left out, solids only) and that a threshold may lead into the same Phase.

   Every pair has a 1 K hysteresis gap, for example Copper's high at 1358 K against Molten Copper's low at 1357 K. `validate_transition` accepts that because the opposite threshold lies strictly beyond. An ore's high leads to the molten metal, whose low leads to the refined metal, not back to the ore. That's legal: the hysteresis check looks only at the target's opposite threshold.

## Tests

Run `cargo test -p sim --test elements --test inventory --test phase_transitions`, then `cargo test --workspace`.

`crates/sim/tests/elements.rs`:

1. **`dig_ticks_is_20_when_left_out`**: a file Element without the field reads back with `dig_ticks == 20`.
2. **`dig_ticks_outside_1_to_1000_is_rejected`**: 0 and 1001 are refused with `InvalidProperty { property: "dig_ticks", .. }`. 1 and 1000 are accepted.
3. **`only_diggable_solids_have_ticks_to_dig`**: Granite built with `.dig_ticks(7)` gives `Some(7)`. A liquid with `.dig_ticks(7)` gives `None`. A valid Bedrock gives `None`.
4. **`a_threshold_may_lead_into_the_same_phase`**: a table with `TestTurf` (solid, high 330 K into `TestSoil`, solid) validates. A solid whose `low` leads into a liquid is still refused with `WrongDirection`.
5. **`the_shipped_file_holds_the_phase_six_elements`**: in `SHIPPED_ELEMENTS`, check each new name has the Phase, thresholds and `ticks_to_dig()` from the Goal table. Check the first eleven names are still Oxygen … Bedrock in their old order, since saves depend on positions.
6. **Update** `magma_is_ten_times_as_viscous_as_every_other_shipped_element` → **`shipped_viscosities`**: Magma 10, Molten Iron 5, Molten Copper and Molten Gold 3, every other Element 1.
7. **Update** the tinted-Elements test so it lists the liquids and gases that ship a tint, now including the three molten metals.
8. **Extend** `a_table_written_as_an_elements_file_reads_back_identical` with `.dig_ticks(12)` on one Element.

`crates/sim/tests/inventory.rs`:

9. **`digging_takes_each_elements_own_ticks`**: with a table of Sand (5), Granite (default 20) and Perlite (100), a `DigHold` on each finishes after exactly that many `advance` calls, and not one sooner. Its `progress` reports `(elapsed, total)` with that total.

`crates/sim/tests/phase_transitions.rs`:

10. **`copper_ore_melts_into_molten_copper_that_freezes_into_copper`**:
    - Setup: a sealed Cell of Copper Ore at 1400 K, in a table loaded from `assets/elements.ron`.
    - Action: one Tick. Then set the Cell's temperature to 1300 K and run one more.
    - Expected: Molten Copper with the ore's Mass unchanged, then Copper with the same Mass. Run with `Invariants::allowing_phase_transitions()`.
11. **`grass_withers_into_dirt_when_scorched`**: Grass at 340 K becomes Dirt after one Tick, and Grass at 330 K stays Grass.

## Done when

- [x] `assets/elements.ron` appends the fourteen Elements in the order above, documents `dig_ticks` and same-Phase thresholds, and the game loads it without errors, including after hot reload.
- [x] `Element::ticks_to_dig` replaces the name list. Ice 5, Dirt 10, Granite 20, Igneous Rock 20 and Bedrock `None` are unchanged.
- [x] Tests 1–11 pass, `cargo test --workspace` passes, and `cargo clippy --workspace --all-targets` is clean.
- [ ] **In game** (new Sandbox World):
  - Every new Element appears in the palette and places.
  - The heat brush turns Copper Ore into Molten Copper, which flows more slowly than Water, and back into Copper when cooled.
  - Grass heated past 60 °C becomes Dirt.
  - In a Survival World, digging Sand is visibly faster than Granite, and Perlite much slower.
- [ ] The README row for step 57 reads **done**.

## Implementation notes

### What was checked, and how

- **Tests.** Tests 1–11 pass, plus one the plan didn't list, `the_older_shipped_solids_keep_their_dig_times` (`elements.rs`), for the second **Done when** item. `cargo test --workspace` passes and `cargo clippy --workspace --all-targets` is clean.
- **Loading the file.** The game was started with `cargo run` and left on the main menu. It logged no error for `elements.ron`. Rewriting the file with identical bytes while it ran logged `Reloaded elements.ron`, with no rejection from the loader, which validates the table. No World was open, so the simulation never took the reloaded table up. Appending Elements to a running table is covered by `an_element_appended_at_the_end_is_accepted_and_cells_can_hold_it`.
- **Not checked.** This session couldn't drive the game window, so the palette, the heat brush, Grass withering and Survival dig speeds were not tried in game.

### Deviations from the plan

- **The tinted test** is called `every_fluid_is_tinted_in_the_shipped_file`, not `steam_is_the_only_tinted_element_in_the_shipped_file`. It now expects 0.95 for the three molten metals.
- **Other tests pinned the eleven-Element file** and were updated:
  - `the_shipped_elements_file_loads_with_all_ten_starter_elements` and the game's `sim_files::tests::the_elements_loader_parses_the_shipped_file` count 26 Elements with Vacuum, not 12.
  - `an_element_id_is_found_by_its_index_only_within_its_table` ends at index 25, Perlite.
  - `total_mass_is_unchanged_across_every_phase_transition_in_the_shipped_elements` runs 20 thresholds, not 7: the 13 new ones are the high of Grass, Sand, Sandstone, Perlite, the three ores and the three metals, and the low of the three molten metals.
- **A test relied on the name list.** `only_uninterrupted_ticks_on_the_same_solid_complete_a_dig` (`inventory.rs`) built a bare `Element::new("Ice")` and expected 5 Ticks. It now sets `.dig_ticks(5)`.
- **Save tests** (`tests/world_store.rs`):
  - `reloaded_elements` appended an Element called "Sand" to stand for a hot reload. The shipped file now holds Sand, so the table was refused as a duplicate. The appended Element is now "Clay".
  - `fresh_save_before_viscosity` describes Worlds saved before step 45, and the fixtures hold eleven Elements. It now builds that table: Oxygen to Bedrock, with the checkpoint's eleven names.

### Surprises

- **Older Worlds dig Ice and Dirt more slowly in a development build.** A save stores its Element table as RON text without `dig_ticks`, so every Element reads back the default of 20 Ticks. Ice and Dirt used to get 5 and 10 from the name list. A development build restores a World with its own table (`RulesPolicy::AsSaved`), so a World saved before this step digs Ice and Dirt in 20 Ticks. A release build refuses such a save anyway, since its table differs from the shipped one, and step 59 makes older Worlds incompatible. `fresh_save_before_viscosity` pins this with `.dig_ticks(20)`.

### Still to do

- The in-game check in **Done when** needs someone at the game.
- The README row stays open until that check passes.
