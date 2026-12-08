# Step 42 · Clear a Cell along neighbouring fluid for placement and exhaling

Read [shared conventions](CONVENTIONS.md). The term this step implements is **Clearing** in [CONTEXT.md](../../CONTEXT.md). It sits beside, and does not change, **Displacement**, the rule each Tick runs. Index: [Phase 4 follow-ups](README.md#phase-4-follow-ups).

**Prerequisites**: step 34 (player displacement), which this step replaces. Step 43 builds on it.

## Goal

In Survival the player can almost never place a solid, and sees "No lighter neighbouring Cell for the displaced gas". After this step, placing a solid into a Cell holding gas or liquid succeeds whenever the fluid can go anywhere nearby:

1. **Direct.** The fluid merges into a face neighbour holding the same Element or Vacuum, *whatever that neighbour's Mass*. Liquid still fills neighbours up to Capacity, least full first, then overflows. Gas goes into the lowest-Mass neighbour.
2. **Along a route.** Otherwise, the game finds the shortest line of neighbouring fluid Cells, at most 8 Cells long. Each Cell along it takes the place of the next, and the last merges into a neighbour holding its own Element or Vacuum. Any fluid may take a Cell another fluid left: a liquid may move into a former gas Cell and the reverse. Ordinary flow and Displacement sort out buoyancy on later Ticks.
3. **Sealed.** If there is no such route, nothing changes, and the game shows **"Overpressurized"**, for gas and liquid alike.

Exhaling uses the same Clearing (step 43 limits *when* it happens). Every gram is kept. Sandbox Edits are unchanged. The step ends in `crates/sim` and the refusal text in the bridge.

Worked example (from the request): dirt is placed into a Cell of Carbon Dioxide whose six neighbours are Oxygen. No neighbour holds Carbon Dioxide or Vacuum, so one Oxygen neighbour merges into an Oxygen Cell next to it. That leaves its Cell free, and the Carbon Dioxide moves there.

## Starting point

- [crates/sim/src/player_displacement.rs](../../crates/sim/src/player_displacement.rs): `replace(sim, tick, pos, incoming) -> bool` is the whole mechanism.
  - It returns false for a target that isn't editable (a Planet's floor, or outside the Active Region), for zero Mass, or for a bad temperature.
  - It writes straight into Vacuum. When the incoming fluid is the target's own Element, it merges.
  - Otherwise the target must hold gas, or liquid when placing a solid. It collects *exits*: distinct face neighbours holding Vacuum or the target's Element, and **when placing a solid, only those holding less Mass than the target**. That rule is why placement fails in uniform air and water.
  - Exits are sorted by Mass, and ties rotate with `pick(len, tick, pos, TieBreak::Exit)` from [crates/sim/src/transfer.rs](../../crates/sim/src/transfer.rs).
  - Gas merges whole into the first exit. Liquid is spread up to Capacity (`crate::liquid::capacity`) and then to `u32::MAX`, and if it still doesn't fit the call fails. Nothing is written before the whole transfer is planned. Each `sim.set` wakes the Chunk it touches.
- [crates/sim/src/simulation.rs](../../crates/sim/src/simulation.rs): `place_solid(pos, solid)` and `exhale(head, grams, temperature_k)` both call `replace`.
- [src/sim_bridge.rs](../../src/sim_bridge.rs), `SimThread::handle`, `SimCommand::PlaceCarried`. When `inv.place` fails, the refusal note depends on the target's Phase: Gas → "No lighter neighbouring Cell for the displaced gas", Liquid → "No room nearby for the displaced liquid", Solid → "A solid occupies this Cell", Vacuum → "This Cell is outside the editable region".
- Tests: [crates/sim/tests/player_displacement.rs](../../crates/sim/tests/player_displacement.rs). Helpers are in [crates/sim/tests/common/mod.rs](../../crates/sim/tests/common/mod.rs) (`cell`, `test_gas`, `test_liquid`, `test_wall`, `SealedBox`, `cuboid`, `Invariants`, `run_ticks`, `grams_by_element`).

Files to modify: `crates/sim/src/player_displacement.rs`, `crates/sim/src/lib.rs` (export the new constant), `src/sim_bridge.rs`, `crates/sim/tests/player_displacement.rs`.

## Design

Keep `replace` as the single entry point, with the same signature and the same all-or-nothing contract. It now plans in three stages and writes only once a plan is complete.

```rust
/// The most Cells a Clearing route runs through, after the Cell being cleared.
pub const CLEARING_REACH: usize = 8;

/// What Clearing will write: every Cell it changes and what it will hold, planned against the
/// Cells as they stand. `replace` applies it only once it is complete.
struct Plan(Vec<(CellPos, Cell)>);
```

1. **Unchanged early outs.** These stay as they are: the editable check, zero Mass, bad temperature, writing into Vacuum, and merging a fluid into its own Element. The target must still hold gas, or liquid when placing a solid; exhaling into liquid still fails.

2. **Direct exits** (no Mass rule). Collect the distinct, editable, canonical face neighbours that hold Vacuum or the target's Element, whatever their Mass. Sort them by Mass and rotate ties with `pick(…, TieBreak::Exit)`, as today.
   - **Gas:** take the first exit where `merged(held, source, source.mass_grams)` doesn't overflow `u32`.
   - **Liquid:** keep today's two-pass spread (Capacity, then `u32::MAX`).
   - If every gram is placed, that is the plan. Otherwise go on to stage 3.

3. **Shortest route.** Search outward from the target through editable fluid Cells, breadth first, visiting faces in `FACES` order:

   ```rust
   // P0 = target. A route P0, P1, …, Pn (1 < n ≤ CLEARING_REACH) is usable when
   // - P1 … P(n-1) each hold a gas or liquid (not Vacuum, not solid) and are distinct;
   // - Pn holds Vacuum, or the Element P(n-1) holds, and merging P(n-1)'s whole Cell into it
   //   fits in u32.
   // Applying it, from the far end inwards:
   //   Pn       ← merged(Pn, P(n-1))      // Mass-weighted temperature
   //   Pi       ← P(i-1) as it was, for i = n-1 down to 1   // a whole Cell moves one step
   //   P0       ← incoming
   ```

   Each Cell keeps the first predecessor that reached it. Among the usable routes of the smallest `n`, pick the one whose `Pn` holds the least Mass; break remaining ties by sorting the candidates by position (`key` from `transfer.rs`) and rotating with `pick(len, tick, target, TieBreak::Exit)`. Stop searching at depth `CLEARING_REACH`.

4. **No plan → return false**, with every Cell unchanged.

5. **Write the plan** with `sim.set` for each planned Cell: through canonical addresses, so a route crossing a Seam and Chunks on both sides wake.

6. **Refusal text** (`src/sim_bridge.rs`). Pull the note's choice into a small function, so it can be unit-tested, and use it in `PlaceCarried`:

   ```rust
   /// Why a placement into a Cell of this Phase was refused.
   fn placement_refusal(phase: Phase) -> &'static str {
       match phase {
           Phase::Gas | Phase::Liquid => "Overpressurized",
           Phase::Solid => "A solid occupies this Cell",
           Phase::Vacuum => "This Cell is outside the editable region",
       }
   }
   ```

Update the module comment of `player_displacement.rs` to describe Clearing and to link `CONTEXT.md`.

## Tests

`crates/sim/tests/player_displacement.rs`, through `Simulation::place_solid` and `Simulation::exhale`. Check Mass and temperature with literal numbers, and give the arithmetic in comments. Run with `cargo test -p sim --test player_displacement`.

New tests:

- **`placing_into_uniform_oxygen_merges_the_gas_into_an_equal_neighbour`**. Fill a sealed 3 × 3 × 3 room with Oxygen at 1,000 g and 300 K, and place a 123 g wall Cell in the centre. It succeeds. Exactly one neighbour holds 2,000 g at 300 K, and the World's Mass rose by 123 g (Oxygen 27,000 g is unchanged). Before this step it failed, because no neighbour held less than 1,000 g.
- **`carbon_dioxide_walled_in_by_oxygen_takes_the_place_of_merged_oxygen`** (the worked example). A sealed 5 × 5 × 5 room of Oxygen at 1,000 g / 290 K, with the centre holding Carbon Dioxide at 50 g / 310 K. Placing a solid in the centre succeeds:
  - exactly one face neighbour of the centre now holds `cell(co2, 50, 310.0)`;
  - exactly one Cell next to *that* neighbour holds Oxygen at 2,000 g / 290 K;
  - Oxygen totals 124 × 1,000 g and Carbon Dioxide 50 g, as before.
- **`surface_water_moves_up_into_the_cell_an_oxygen_merge_frees`**. In a sealed column, the target holds 600 kg of Water with walls below and on four sides, and above it are two Oxygen Cells of 1,000 g. Placing succeeds: the Cell above holds the 600 kg of Water, and the top Cell holds 2,000 g of Oxygen. Then run 2 Ticks with `Invariants::record(…).with_capacity(water, 1_000_000)`.
- **`a_gas_bubble_takes_the_place_of_water_that_overflows_its_neighbour`**. The target holds 30 g of Carbon Dioxide. Its only open neighbour is Water at 1,000,000 g, which has another full Water Cell beyond it, then one Vacuum Cell, and everything else is wall. The Vacuum gives the overflow somewhere to shed, since liquid flow doesn't model compression. Placing succeeds: the first Water Cell now holds the Carbon Dioxide, and the second Water Cell holds 2,000,000 g, an overflow liquid flow later sheds. Run 2 Ticks with the Capacity invariant.
- **`a_route_of_eight_cells_clears_and_nine_is_overpressurized`**. A sealed straight corridor. The target holds Oxygen, followed by alternating Carbon Dioxide and Oxygen Cells of 1,000 g, so no two neighbours share an Element. With Vacuum at P8, placing succeeds: P8 holds the Carbon Dioxide that was at P7, and each Cell holds what its neighbour nearer the target held. With the Vacuum moved to P9 (P8 holding gas), placing fails and `sim.checkpoint()` is unchanged.
- **`a_clearing_route_crosses_a_seam`**. Reuse `VacuumSource` with `Bounds::wrapped(8, 8)`. Wall in the target at x = 0 (`SealedBox::build(&mut sim, wall, target, target)`), then replace the wall at x = −1 with 50 g of Carbon Dioxide. Beyond it, `VacuumSource` leaves Vacuum. The target holds Oxygen at 1,000 g. Placing at the target's far-lap address (`x = 256`) succeeds. The Cell at canonical x = 255 now holds the 1,000 g of Oxygen, a Vacuum neighbour of it holds the 50 g of Carbon Dioxide, and `take_changed_chunks()` includes the Chunks on both sides of the Seam.

Change these existing tests:

- `placing_a_solid_uses_lower_mass_water_before_overflowing` → rename it `placing_a_solid_fills_water_neighbours_least_full_first_then_overflows`. In the one-opening case the 600 kg neighbour is now eligible too:
  - the 500 kg neighbour fills to 1,000,000 g at 300 K: (500 × 280 + 500 × 320) / 1,000;
  - the 600 kg neighbour takes the last 100 kg: 700,000 g at about 285.714 K, i.e. (600 × 280 + 100 × 320) / 700.

  The two-opening case keeps `[350000, 950000]`.
- `a_blocked_or_unrepresentable_transfer_changes_no_cells`. The fluid neighbour `inside` now leads on to the Vacuum outside the box, so Clearing would succeed. Build the box around both `inside` and `target` (`SealedBox::build(&mut sim, wall, inside, target)`), so neither has anywhere else to go. Assert the existing refusals and an unchanged checkpoint.
- `exhaling_in_uniform_oxygen_moves_one_whole_cell_and_then_merges_breaths` and `two_openings_with_350_kg_of_room_share_600_kg_before_overflow` pass unchanged; they were already direct merges.

A unit test in `src/sim_bridge.rs` (`mod tests`) checks `placement_refusal`: `Phase::Gas` and `Phase::Liquid` both give "Overpressurized".

Manual check (`cargo run`, Survival World): dig into a hillside and place Dirt into the open air of the tunnel, under water and against Carbon Dioxide pooled in a pit. Each placement succeeds. Seal a single air Cell with Dirt on all sides but one, then fill that last face from outside: the crosshair note reads "Overpressurized" and nothing changes.

## Done when

- [x] Placing a solid into gas or liquid succeeds whenever a direct merge or a route of at most 8 fluid Cells exists, including into another Phase's Cell and across a Seam.
- [x] A sealed pocket refuses with "Overpressurized" and leaves every Cell unchanged. "No lighter neighbouring Cell for the displaced gas" and "No room nearby for the displaced liquid" no longer appear anywhere.
- [x] Every placement and exhale keeps total Mass (plus the placed solid) and mixes temperature by Mass. Later Ticks hold the per-Tick invariants.
- [x] `cargo test --workspace` and `cargo clippy --workspace --all-targets` are clean.
