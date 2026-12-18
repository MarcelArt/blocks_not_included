# Step 58 · Make Loose solids fall

Read [shared conventions](CONVENTIONS.md). Index: [Phase 6](README.md#phase-6--a-livelier-planet).

**Prerequisites**: [57](57-new-elements.md), which adds Sand. The terms **Loose** and **Falling** are defined in [CONTEXT.md](../../CONTEXT.md).

## Goal

An Element can be **Loose**, and Sand ships Loose. Every Tick, each run of Loose Cells stacked directly on a Cell it can fall into moves down by exactly one Cell, as a whole run. A run can fall into gas, Vacuum, or a liquid less dense than the run's bottom Cell. The fluid it falls into swaps up into the Cell the top of the run left, with its Element, Mass and temperature unchanged.

Loose Cells never slide sideways. They rest on any solid, on the Active Region's sealed edge, and on liquids at least as dense as themselves: Sand (1600 kg/m³) sinks through Water but rests on Magma.

The simulation doesn't know where the player's body is, so falling Sand ignores it. The player can already walk out of a solid that ends up inside their box (`move_and_collide`, [src/player/collision.rs](../../src/player/collision.rs) line 40), and a buried head holds its breath (step 43). The game draws each Tick's position. Drawing the fall smoothly is deferred.

This step ends at `crates/sim` and `assets/elements.ron`.

## Starting point

- [crates/sim/src/element.rs](../../crates/sim/src/element.rs):
  - `Element` (line 116), `deny_unknown_fields`. `dig_ticks` from step 57 sits after `viscosity`.
  - `ElementError` (line 248) and its `Display` (line 321).
  - `ElementTable::validate` (line 516) runs the per-Element checks.
  - The `SEALED_EDGE` literal (lines 419–430) needs every new field.
- [crates/sim/src/simulation.rs](../../crates/sim/src/simulation.rs): `Simulation::tick` (line 566). After step 56 the order is `TickStart::record`, `heat::conduct`, `gas::flow`, `liquid::flow`, `phase_transition::transform`, `start.settle`.
- [crates/sim/src/transfer.rs](../../crates/sim/src/transfer.rs): `swap_layers` (line 75) is the closest model.
  - It plans whole-Cell swaps with `Grid::plan`.
  - It writes them with `grid::write_cells` (`grid.rs` line 382), which requires that no Cell is listed twice.
  - It uses `UP`/`DOWN` (lines 23–24).
- [crates/sim/src/grid.rs](../../crates/sim/src/grid.rs):
  - `Grid::new` (line 137), `Grid::plan` (line 193).
  - `Cells::cell` (line 113) reads across Chunk borders and seams. Outside the Active Region it reads `Cell::SEALED_EDGE`, a solid.
  - `plan` visits every Cell of an awake Chunk, and the Cells of a Settled Chunk that share a face with an awake one. That's how a Settled Chunk's bottom row wakes when the Cell under it is dug.
- [crates/sim/src/liquid.rs](../../crates/sim/src/liquid.rs): `sinks_through` (line 205) ranks by Density. Mirror its comparison so Sand and liquids agree on what sinks.
- Tests:
  - [crates/sim/tests/common/mod.rs](../../crates/sim/tests/common/mod.rs): `cell`, `test_wall`, `test_gas`, `test_liquid`, `SealedBox`, `Invariants`, `run_ticks`, `assert_at_rest`.
  - [crates/sim/tests/elements.rs](../../crates/sim/tests/elements.rs): `element`, `file`, `rejection_naming`, `SHIPPED_ELEMENTS`.

Files to modify: `crates/sim/src/element.rs`, `crates/sim/src/simulation.rs`, `crates/sim/src/lib.rs` (module list), `assets/elements.ron`, `crates/sim/tests/elements.rs`.

New files: `crates/sim/src/loose.rs`, `crates/sim/tests/loose.rs`.

## Design

1. **The property** (`element.rs`), after `dig_ticks`:

   ```rust
   /// Whether this solid is Loose: not held in place, so a Cell of it falls whenever the Cell
   /// below holds gas, Vacuum or a liquid less dense than it. Only solids may be Loose.
   #[serde(default, skip_serializing_if = "std::ops::Not::not")]
   pub loose: bool,
   ```

   Set it `false` in `Element::new` and `SEALED_EDGE`, and add a builder `loose(mut self, loose: bool)`. In `validate`, refuse a non-solid with `loose: true` using a new `ElementError::LooseNotSolid { element: String }`, with the message `"{element} is Loose, but only a solid can be"`. Add `loose: true` to Sand in `assets/elements.ron`, and document the field in the header comment.

2. **The pass** (`loose.rs`). Plan from the state at the start of the pass, then write everything at once, as `swap_layers` does. Only the bottom Cell of a run plans, so each fluid Cell is claimed by at most one run, and runs never overlap:

   ```rust
   //! Loose solids falling (`CONTEXT.md`): each run of Loose Cells stacked on a Cell it can fall
   //! into moves down one Cell per Tick, and that Cell's fluid rises to where the run's top was.

   /// Whether a Loose Cell of `loose` falls into `below`: gas or Vacuum always, a liquid only if
   /// it is less dense.
   fn falls_into(elements: &ElementTable, loose: Cell, below: Cell) -> bool {
       let below_element = elements.get(below.element);
       match below_element.phase {
           Phase::Vacuum | Phase::Gas => true,
           Phase::Liquid => below_element.density < elements.get(loose.element).density,
           Phase::Solid => false,
       }
   }

   pub(crate) fn fall(chunks: &mut ActiveChunks, elements: &ElementTable) {
       let is_loose = |cell: Cell| elements.get(cell.element).loose;
       let writes = {
           let grid = Grid::new(chunks);
           grid.plan(is_loose, |cells, bottom, loose, writes| {
               let below_pos = bottom.offset(DOWN);
               let below = cells.cell(below_pos);
               // A Loose Cell resting on another is planned for by the bottom of its run.
               if is_loose(below) || !falls_into(elements, loose, below) {
                   return;
               }
               // Every Cell of the run moves down one; the fluid takes the top Cell's place.
               let mut pos = bottom;
               let mut cell = loose;
               while is_loose(cell) {
                   writes.push((pos.offset(DOWN), cell));
                   pos = pos.offset(UP);
                   cell = cells.cell(pos);
               }
               writes.push((pos.offset(DOWN), below));
           })
       };
       // Each run writes from the fluid Cell under it up to its own top Cell, so no Cell is
       // written twice, and every write reads the state at the start of the pass.
       write_cells(chunks, writes);
   }
   ```

   Use the canonical neighbour step (`Bounds::step`/`Cells` helpers) rather than raw `offset`, if `swap_layers` does, so runs work across a seam and Chunk borders. A run that reaches the Active Region's top ends at the sealed edge, which isn't Loose.

3. **The Tick** (`simulation.rs`). Call `loose::fall(chunks, elements)` after `liquid::flow` and before `phase_transition::transform`. Liquid settles first, Sand falls into the room it leaves, then temperatures decide Phase Transitions. Update `tick`'s doc comment. Writing through `write_cells` marks the Chunks touched, so a Chunk with a falling run never settles.

## Tests

Run `cargo test -p sim --test loose --test elements`, then `cargo test --workspace`.

New `crates/sim/tests/loose.rs`:
- A `test_sand()` is `Element::new("TestSand").density(1600.0).specific_heat(0.8).loose(true)`. A full Cell is 1,600,000 g.
- Run every Ticking test through `run_ticks` with `Invariants`, which checks exact Mass conservation and no NaN every Tick.
- Where temperatures are asserted, use `SimSettings { conduction_multiplier: 0.0, ..Default::default() }`, so conduction doesn't blur them.

1. **`a_loose_cell_falls_one_cell_per_tick_and_lands`**:
   - Setup: a sealed 1 × 6 × 1 shaft, y = 0–5. Sand at y = 5, Vacuum below.
   - Expected: after 1 Tick the Sand is at y = 4. After 5 Ticks it's at y = 0, and it's still there after 20 more Ticks. `assert_at_rest` holds.
2. **`a_stack_of_loose_cells_falls_together`**:
   - Setup: Sand at y = 3, 4 and 5 over Vacuum at 0–2.
   - Expected: after 1 Tick, Sand is at 2–4 and Vacuum at 5. After 3 Ticks, Sand is at 0–2.
3. **`the_gas_below_rises_into_the_cell_the_run_left`**:
   - Setup: Sand at 300 K at y = 1 over Oxygen-like `TestGas`, 1,430 g at 350 K, at y = 0. Conduction off.
   - Action: one Tick.
   - Expected: y = 0 is Sand at 300 K, and y = 1 is `TestGas` with 1,430 g at 350 K.
4. **`loose_cells_sink_through_lighter_liquid_and_rest_on_denser_liquid`**:
   - Setup: one shaft of Sand over `test_liquid("TestWater", 1000.0)`, and one of Sand over `test_liquid("TestMagma", 2600.0)`. Each liquid Cell is full.
   - Expected after one Tick: in the first, Sand is below and the liquid above, with the liquid's Mass unchanged. In the second, nothing moves.
5. **`a_loose_cell_never_slides_sideways`**:
   - Setup: Sand on a single `test_wall` pillar, with Vacuum on all four sides and below their level.
   - Expected after 50 Ticks: it's still on the pillar.
6. **`digging_the_support_makes_a_loose_cell_fall_on_the_next_tick`**:
   - Setup: Sand at y = 1 on `test_wall` at y = 0, over Vacuum at y = −1, in a sealed box. Run until at rest.
   - Action: `sim.apply(Edit::Dig { pos: CellPos::new(0, 0, 0) })`, then one Tick.
   - Expected: Sand at y = 0. After another Tick, Sand at y = −1.
7. **`a_settled_chunk_wakes_when_the_cell_under_its_loose_cell_is_dug`**:
   - Setup: Sand at y = 32 (the bottom row of Chunk layer 1) resting on `test_wall` at y = 31 (layer 0), with Vacuum at y = 30. Run Ticks until `stats().settled_chunks` counts both Chunks.
   - Action: dig y = 31, then one Tick.
   - Expected: Sand at y = 31.
8. **`a_solid_that_is_not_loose_never_falls`**: `test_wall` over Vacuum stays put for 20 Ticks.
9. **`falling_is_mirror_symmetric`**:
   - Setup: two Sand Cells at x = −1 and x = 1 over a shared Vacuum floor.
   - Expected after 3 Ticks: the state is mirror-symmetric about x = 0.

`crates/sim/tests/elements.rs`:

10. **`loose_is_false_when_left_out`**, and **`only_a_solid_may_be_loose`**: a liquid with `loose: true` is refused with `ElementError::LooseNotSolid`.
11. **`sand_is_the_only_loose_shipped_element`**.
12. **Extend** the round-trip test with one Loose Element.

## Done when

- [x] Sand ships Loose, and `loose` is documented in `assets/elements.ron`.
- [x] Tests 1–12 pass, `cargo test --workspace` passes, and `cargo clippy --workspace --all-targets` is clean.
- [ ] With the debug panel open, "Last Tick took" in a busy area isn't visibly higher than before this step. The pass visits only Loose Cells.
- [ ] **In game** (new Sandbox World):
  - Build a 3-high stack of Sand on Granite, then dig the Granite. The whole stack drops one Cell per Tick until it lands.
  - Sand dropped into a pool of Water sinks to the bottom, and the Water rises around it.
  - Sand placed on a pool of Magma rests on top.
  - Standing under the stack when it falls leaves you inside it. You can walk out, and while your head is buried, the readout shows "Holding breath".
- [ ] The README row for step 58 reads **done**.

## Implementation notes

### What was checked, and how

- **Tests.** Tests 1–12 pass, plus one the plan didn't list: `a_loose_cell_falls_into_a_chunk_of_nothing_but_vacuum` (`loose.rs`). `only_a_solid_may_be_loose` checks a gas as well as a liquid. `loose_is_false_when_left_out` also checks the builder. `cargo test --workspace` passes, 537 tests, and `cargo clippy --workspace --all-targets` reports no warnings.
- **Tick time.** The pass plans only for Loose Cells (`Grid::plan` keeps a Cell only if its Element is Loose), so it costs a scan of each awake Chunk, like every other pass. `cargo bench -p worldgen --bench tick` was run twice on the commit before this step and twice with it, on the shipped Elements, which have no Sand in generated terrain yet. The runs overlap: busy 174 and 98 ms before, 102 and 105 ms after; settled 59.8 and 59.5 ms before, 64.7 and 48.4 ms after; at rest 93 and 96 µs before, 100 and 76 µs after. Run-to-run noise on this machine is about ±20%, larger than any cost the pass adds. The in-game "Last Tick took" check is still open.
- **Not checked.** This session couldn't drive the game window, so none of the **In game** checks were tried.

### Deviations from the plan

- **`write_cells` stores a Chunk of nothing but Vacuum before writing into it** (`grid.rs`), as `transfer::apply` already did for Mass. Such a Chunk isn't stored until something enters it, and the plan's sketch would have panicked ("only stored Chunks are written") the first time Sand fell into one, such as open sky or an empty Chunk under a ledge. `a_loose_cell_falls_into_a_chunk_of_nothing_but_vacuum` pins it, and panics without the change.
- **Test 7 uses the Chunk border between y = −1 and y = 0**, not y = 31 and 32. The default Active Region around the origin spans Chunk layers −1 and 0, so y = 32 lies outside it.
- **Runs step up and down with plain `offset`**, as `swap_layers` does, not `Cells::neighbour`. y never wraps (`Bounds::step`), so a vertical step from a canonical address stays canonical.
- **The rejection quotes the name**, `"Slurry" is Loose, but only a solid can be`, like every other `ElementError` message.

### Surprises

- **A World saved between steps 57 and 58 keeps still Sand in a development build.** A save stores its Element table as RON text without `loose`, so its Sand reads back as not Loose. A development build restores a World with its own table (`RulesPolicy::AsSaved`), so placed Sand in such a World never falls. A release build refuses the save, since its table differs from the shipped one, and step 59 makes older Worlds incompatible anyway.

### Still to do

- The **In game** checks in **Done when**, including "Last Tick took", need someone at the game.
- The README row stays open until those checks pass.
