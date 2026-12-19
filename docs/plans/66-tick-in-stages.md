# Step 66 · Run a Tick in stages

Read [shared conventions](CONVENTIONS.md). Index: [Edits that land mid-Tick](README.md#edits-that-land-mid-tick).

**Prerequisites**: none among these steps. It builds on the edit-latency fixes of 2026-12-19 (a running Mass total per Chunk, and `Bounds::is_canonical_cell`), which the latency measurement in [tests/edit_latency.rs](../../tests/edit_latency.rs) relies on. The decision is [ADR 0008](../adr/0008-edits-apply-partway-through-a-tick.md); **Edit** in [CONTEXT.md](../../CONTEXT.md) now says it applies "between Ticks, or partway through one".

## Goal

`Simulation` can run a Tick one stage at a time, so a caller can apply Edits between two stages. A Tick has five stages, in this order:

1. heat;
2. gas layering and Displacement (rules 4 and 5 of `gas.rs`);
3. gas spreading (rules 2 and 3);
4. liquid, all five of its passes;
5. Loose solids falling, Phase Transitions, and settling.

Gas is split in two because it was the longest phenomenon: about 26 ms of a 50 ms Tick, on 3 threads, with nothing else running. Its two halves take about 13 ms each, so no stage is longer than that. `Simulation::tick()` runs all five stages and gives exactly the result it gives today.

Between two stages the simulation is in a valid state: every stage plans from the state at its own start and conserves Mass. An Edit applied there is the same kind of change as one between Ticks. It wakes its Chunk, and the stages still to run see it.

This step ends at `crates/sim`. The bridge uses it in [step 67](67-bridge-edits-mid-tick.md).

## Starting point

- [crates/sim/src/simulation.rs](../../crates/sim/src/simulation.rs):
  - `Simulation` (line 77) holds `active`, `changed`, `ticks`, `threads` and `pool`. Both constructors, `with_bounds` (line 125) and `restore_with_bounds` (line 178), list every field.
  - `Simulation::tick` (line 561) builds the rayon pool if needed, then in one `pool.install` runs `TickStart::record`, `heat::conduct`, `gas::flow`, `liquid::flow`, `loose::fall`, `phase_transition::transform` and `start.settle`. Afterwards it extends `changed` with every Chunk whose `touched` is set, and adds 1 to `ticks`.
  - `apply` (line 459) says "The game calls this between Ticks."
  - Methods that must not run mid-Tick:
    - `checkpoint` (line 275): a checkpoint is taken between Ticks, and restoring one runs whole Ticks.
    - `focus_on` (line 401): it moves the Active Region.
    - `set_settings` (line 323) and `replace_elements` (line 369): they change the rules under the stages still to run.
- [crates/sim/src/gas.rs](../../crates/sim/src/gas.rs): `flow` (line 53) runs `swap_layers` (rule 4), then Displacement (`pushes_into` planned with `Grid::plan`, then `displace`, rule 5), then `spread` (line 135, private; rules 2 and 3).
- [crates/sim/src/settled.rs](../../crates/sim/src/settled.rs): `TickStart::record` (line 25) clears every Chunk's `touched` and copies the Cells of every awake Chunk. `TickStart::settle` (line 38) decides which Chunks are Settled for the next Tick. A Chunk created or written mid-Tick is handled already: `Simulation::set` clears `settled`, and `Chunk::write` sets `touched`.
- [crates/sim/src/edit.rs](../../crates/sim/src/edit.rs) line 6: "applied between Ticks with `Simulation::apply`".

Files to modify: `crates/sim/src/simulation.rs`, `crates/sim/src/gas.rs`, `crates/sim/src/edit.rs`.

New file: `crates/sim/tests/tick_stages.rs`.

## Design

1. **Split gas** (`gas.rs`). Replace `flow` with two functions the Tick calls in turn, and update the module doc: "Each Tick runs three passes…" becomes two stages, the first holding layering and Displacement.

   ```rust
   /// Rules 4 and 5: layering by Density, then Displacement. The first of gas's two stages.
   pub(crate) fn layer_and_displace(
       chunks: &mut ActiveChunks,
       elements: &ElementTable,
       tick: u64,
       settings: &SimSettings,
   ) { /* today's swap_layers call, then the pushes and displace() */ }

   /// Rules 2 and 3: spreading into Vacuum and evening out. The second of gas's two stages.
   pub(crate) fn spread(
       chunks: &mut ActiveChunks,
       elements: &ElementTable,
       tick: u64,
       settings: &SimSettings,
   ) { /* today's private spread(), reading settings.gas_evening_out_fraction */ }
   ```

2. **Stages** (`simulation.rs`, new private items):

   ```rust
   /// The stages of a Tick, in the order they run. Between two of them the simulation is in a
   /// valid state, and Edits may apply (ADR 0008).
   #[derive(Clone, Copy, Debug, PartialEq, Eq)]
   enum Stage {
       Heat,
       GasLayeringAndDisplacement,
       GasSpreading,
       Liquid,
       LooseTransitionsAndSettling,
   }

   const STAGES: [Stage; 5] = [
       Stage::Heat,
       Stage::GasLayeringAndDisplacement,
       Stage::GasSpreading,
       Stage::Liquid,
       Stage::LooseTransitionsAndSettling,
   ];

   /// A Tick partway done: the Chunks awake as it began, and how many stages have run.
   struct TickInProgress {
       start: TickStart,
       stages_run: usize,
   }
   ```

   Add `in_progress: Option<TickInProgress>` to `Simulation`, set to `None` in both constructors.

3. **The stepping interface** (`simulation.rs`). `tick()` becomes `begin_tick` and then `advance_tick` until it says the Tick is finished:

   ```rust
   /// Starts a Tick, recording which Chunks are awake as it begins. Run its stages with
   /// [`advance_tick`](Self::advance_tick). Until the last one finishes, the Tick is in
   /// progress: Cells may change, through [`apply`](Self::apply), [`set`](Self::set),
   /// [`place_solid`](Self::place_solid) and [`exhale`](Self::exhale), and the stages still to
   /// run see the change. [`checkpoint`](Self::checkpoint), [`focus_on`](Self::focus_on),
   /// [`set_settings`](Self::set_settings) and [`replace_elements`](Self::replace_elements)
   /// panic.
   ///
   /// # Panics
   ///
   /// If a Tick is in progress already.
   pub fn begin_tick(&mut self) { … }

   /// Runs the next stage of the Tick in progress, and says whether that finished the Tick. Once
   /// it has, the Tick count has risen by one, and every Chunk the Tick changed is listed for
   /// [`take_changed_chunks`](Self::take_changed_chunks).
   ///
   /// # Panics
   ///
   /// If no Tick is in progress.
   pub fn advance_tick(&mut self) -> bool { … }

   /// Whether a Tick has begun and not yet finished.
   pub fn is_mid_tick(&self) -> bool {
       self.in_progress.is_some()
   }

   /// Advances the Active Region by one Tick: all its stages, with nothing between them.
   pub fn tick(&mut self) {
       self.begin_tick();
       while !self.advance_tick() {}
   }
   ```

   Keep the pool as `tick` builds it today, in a small private helper both methods use. Each method runs its work in its own `pool.install`:
   - `begin_tick` runs `TickStart::record`.
   - `advance_tick` runs the next stage's phenomenon calls, unchanged.

   Only the last stage does the rest: it runs `loose::fall`, `phase_transition::transform` and `start.settle`, extends `changed` with every touched Chunk, adds 1 to `ticks`, and clears `in_progress`. The stages read `ticks` before it rises, as the phenomena do today, so tie-breaks don't change.

4. **Guards.** At the top of `checkpoint`, `focus_on`, `set_settings` and `replace_elements`:

   ```rust
   assert!(!self.is_mid_tick(), "focus_on is called between Ticks, not partway through one");
   ```

   `load`, `stats`, `get`, `chunk_cells`, `take_changed_chunks`, `apply`, `set`, `place_solid`, `exhale` and `advance_body` stay allowed. Their behaviour mid-Tick needs no change.

5. **Docs.** `apply` (line 454) and `Edit` (`edit.rs` line 6) say the game applies an Edit "between Ticks, or between two stages of a Tick in progress". Update `tick`'s doc comment to name the stages.

## Tests

Run `cargo test -p sim --test tick_stages`, then `cargo test -p sim` (every phenomenon test goes through `tick()` and must still pass unchanged), then `cargo test --workspace`.

New `crates/sim/tests/tick_stages.rs`, using `common` (`cell`, `test_wall`, `test_gas`, `SealedBox`, `Invariants`). The common `test_gas` conducts no heat, so a gas Cell's temperature changes only when Mass moves.

1. **`a_tick_runs_in_five_stages_and_counts_once_the_last_one_finishes`**:
   - Setup: gas spreading in a sealed box.
   - Action: `begin_tick`, then `advance_tick` five times.
   - Expected: the first four calls return `false`, with `is_mid_tick()` true and `stats().tick_count` still 0. The fifth returns `true`, `is_mid_tick()` is false, and `tick_count` is 1.
2. **`stepping_a_tick_stage_by_stage_gives_the_same_cells_as_tick`**:
   - Setup: two simulations built the same way, with gas, a liquid pool, a hot spot and Sand over Vacuum, run 10 Ticks.
   - Action: run one with `tick()`, the other with `begin_tick` and `advance_tick`.
   - Expected: the same `chunk_cells` in every Chunk, compared with `==` and by `temperature_k.to_bits()`, the same `stats()`, and the same `take_changed_chunks()`. This pins the contract for any later change to how `tick` is built.
3. **`gas_placed_after_the_heat_stage_spreads_in_that_same_tick`**:
   - Setup: a sealed 5 × 1 × 1 box of Vacuum.
   - Action: `begin_tick`, `advance_tick` once (heat), then `apply(Edit::Place)` 100,000 g of gas at the box's centre, then finish the Tick.
   - Expected: the centre holds less than 100,000 g and both of its neighbours hold gas. Total Mass is the Mass before plus exactly 100,000 g.
4. **`gas_placed_after_both_gas_stages_waits_for_the_next_tick`**:
   - Setup: as test 3.
   - Action: place the gas after the third stage.
   - Expected: at the Tick's end the centre still holds exactly 100,000 g and its neighbours are Vacuum. After one more `tick()` the gas has spread.
5. **`an_edit_between_stages_wakes_a_settled_chunk_for_the_rest_of_the_tick`**:
   - Setup: gas against a `test_wall` Cell with Vacuum beyond it, all in one Chunk. Run until `stats().settled_chunks` counts that Chunk.
   - Action: `begin_tick`, one stage, `apply(Edit::Dig)` the wall Cell, then finish the Tick.
   - Expected: the dug Cell holds gas at the Tick's end, and the Chunk is awake in `stats()`.
6. **`an_edit_between_stages_is_listed_as_changed_at_once_and_again_when_the_tick_ends`**:
   - Action: `take_changed_chunks()` to empty the list, `begin_tick`, one stage, an Edit at `pos`.
   - Expected: `take_changed_chunks()` is `[ChunkPos::of(pos)]` straight away. After the Tick finishes, the list holds that Chunk again.
7. **`a_checkpoint_partway_through_a_tick_panics`** and **`moving_the_focus_partway_through_a_tick_panics`**: `#[should_panic(expected = "between Ticks")]`, after `begin_tick` and one stage.

## Done when

- [x] `Simulation::begin_tick`, `advance_tick` and `is_mid_tick` exist, and a Tick has exactly the five stages above.
- [x] `tick()` gives the same result as before: every existing `crates/sim` test passes unchanged, and test 2 passes.
- [x] Tests 1–7 pass.
- [x] `checkpoint`, `focus_on`, `set_settings` and `replace_elements` panic mid-Tick.
- [x] `crates/sim` stays Bevy-free (ADR 0003).
- [x] `cargo test --workspace` passes and `cargo clippy --workspace --all-targets` reports no warnings.
- [x] This step's row in [README.md](README.md) reads **done**.
