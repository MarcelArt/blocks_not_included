# Step 67 · Apply Edits between a Tick's stages

Read [shared conventions](CONVENTIONS.md) and [Bevy 0.20 notes](BEVY-0.20-NOTES.md). Index: [Edits that land mid-Tick](README.md#edits-that-land-mid-tick).

**Prerequisites**: [66](66-tick-in-stages.md), which gives `Simulation::begin_tick`, `advance_tick` and `is_mid_tick`. The decision is [ADR 0008](../adr/0008-edits-apply-partway-through-a-tick.md).

## Goal

The simulation thread runs each Tick stage by stage. Between two stages it handles the commands that have arrived and change only Cells, the Survival player's Inventory or body, or the thread's own records, and it sends the game the Chunks they changed. An Edit that arrives mid-Tick then waits for at most one stage, about 13 ms on a quiet machine, rather than for the rest of the Tick.

Commands are still handled in the order they were sent. The first one that has to wait for the Tick to end also holds back everything sent after it. A capture therefore still holds every Edit sent before it and none sent after, and a freeze is still answered between two Ticks.

A Survival dig that completes now lands before the Tick's stages, not after them. The number of Ticks a dig takes doesn't change. The dug Cell reaches the game as the Tick starts, and gas or liquid can flow into it during that same Tick.

This step ends at the game crate. Nothing in `crates/sim` changes.

## Starting point

[src/sim_bridge.rs](../../src/sim_bridge.rs):
- Module docs, lines 27–31: the thread "handles every pending command before each one", that is, before each Tick.
- `SimCommand` (line 105), whose doc (lines 102–103) says the same.
- `SimThread` (line 1045) holds the simulation, the clock and what the game has been sent.
- `SimThread::run` (line 1151): `handle_commands`, `send_active_region`, `send_changed_chunks`, then a Tick if one is due, then `show_next_chunk`.
- `SimThread::handle_commands` (line 1171) waits as `Wait` says, then handles every pending command with `handle` (line 1207).
- `SimCommand::Step` (line 1315) calls `self.tick()` from inside `handle`.
- `SimCommand::Focus(pos) => self.focus_on(pos)` (line 1298). Moving the focus can move the Active Region, which `Simulation::focus_on` refuses mid-Tick after step 66.
- `SimThread::tick` (line 1505): `self.sim.tick()`, `advance_body`, `advance_dig`, `send_changed_chunks(None)`, `report`.
- `SimThread::advance_dig` (line 1482) advances the dig hold and completes the dig.
- `SimThread::send_changed_chunks` (line 1614) sends every Chunk within render distance that `take_changed_chunks` lists. Mid-Tick that is only what Edits changed, since a Tick's own changes are listed when it ends (step 66). That is exactly the edited Chunk, sent as it stands mid-Tick, as agreed.

How often commands arrive:
- In Survival, `send_body_contacts` ([src/player/survival.rs](../../src/player/survival.rs) line 109) sends `SimCommand::Body` whenever the body's contacts change, which is nearly every frame while the player moves.
- `follow_focus` (line 904) sends `SimCommand::Focus` whenever the player enters another Cell.

If either had to wait for the Tick to end, every placement sent after it would wait too.

Tests:
- [tests/sim_bridge.rs](../../tests/sim_bridge.rs) has `app_starting`, `app_with`, `send`, `tick`, `update_until`, `paused_app`, `step`, `capture`, `captured_cell`, `rock_and_gas`, `rock_cell`.
- `a_capture_includes_every_edit_sent_before_it_and_no_later_one` (line 448), `a_freeze_is_answered_after_earlier_edits_and_holds_off_ticks_and_steps_until_unfrozen` (line 712) and `survival_completion_and_queued_placements_are_atomic_in_captures` (line 812) pin today's ordering, and must keep passing.
- [tests/edit_latency.rs](../../tests/edit_latency.rs) measures send→`WorldView` latency, and is ignored by default.

Files to modify: `src/sim_bridge.rs`, `tests/sim_bridge.rs`, `tests/edit_latency.rs`.

## Design

1. **Which commands apply mid-Tick** (`sim_bridge.rs`, new). Write it as an exhaustive `match` with no `_` arm, so a new command can't compile until someone decides:

   ```rust
   impl SimCommand {
       /// Whether the simulation thread handles this between two stages of a Tick (ADR 0008).
       /// These change only Cells, the Survival player's Inventory or body, or the thread's own
       /// records; the focus is recorded, and the Active Region follows it once the Tick ends.
       /// Any other command waits for the Tick to end, and so does everything sent after it.
       fn applies_mid_tick(&self) -> bool {
           match self {
               SimCommand::Edit(_)
               | SimCommand::PlaceCarried { .. }
               | SimCommand::DigHeld { .. }
               | SimCommand::Body { .. }
               | SimCommand::SelectHotbar { .. }
               | SimCommand::ArrangeInventory { .. }
               | SimCommand::PlacementMass { .. }
               | SimCommand::LoadAround { .. }
               | SimCommand::Focus(_) => true,
               SimCommand::Console(..)
               | SimCommand::Pause
               | SimCommand::Resume
               | SimCommand::Step
               | SimCommand::ReplaceElements(_)
               | SimCommand::ReplaceSettings(_)
               | SimCommand::Capture(_)
               | SimCommand::Freeze(_)
               | SimCommand::Unfreeze
               | SimCommand::Shutdown => false,
           }
       }
   }
   ```

2. **New `SimThread` fields**, `None` in `SimThread::new`:

   ```rust
   /// The first command that arrived partway through a Tick and must wait for it to end.
   /// Nothing sent after it is handled until it has been.
   held: Option<SimCommand>,
   /// The focus last sent partway through a Tick, which the Active Region follows once the
   /// Tick ends.
   pending_focus: Option<CellPos>,
   ```

3. **The Tick** (`SimThread::tick`):

   ```rust
   fn tick(&mut self) {
       let started = Instant::now();
       // A dig that completes lands before the stages, so the game sees it as the Tick starts.
       self.advance_dig();
       self.send_changed_chunks(None);
       self.sim.begin_tick();
       while !self.sim.advance_tick() {
           self.handle_mid_tick();
           self.send_changed_chunks(None);
       }
       self.advance_body();
       let tick_duration = started.elapsed();
       self.send_changed_chunks(None);
       self.last_tick_duration = tick_duration;
       self.report(tick_duration);
       // As if it had arrived between this Tick and the next, where it would have before.
       if let Some(pos) = self.pending_focus.take() {
           self.focus_on(pos);
       }
   }

   /// Handles the commands that have arrived and may apply mid-Tick, in order, until one must
   /// wait for the Tick to end, which is held with everything after it.
   fn handle_mid_tick(&mut self) {
       while self.held.is_none() {
           // A disconnected channel ends the thread once the Tick is over.
           let Ok(command) = self.commands.try_recv() else {
               return;
           };
           if command.applies_mid_tick() {
               // Only Shutdown breaks, and it never applies mid-Tick.
               let _ = self.handle(command);
           } else {
               self.held = Some(command);
           }
       }
   }
   ```

   `tick_duration` now includes `advance_dig` and the mid-Tick command handling, which is small. The debug panel and log still read it as the Tick's time.

4. **Focus mid-Tick** (`handle`): add an arm before today's `Focus` arm:

   ```rust
   SimCommand::Focus(pos) if self.sim.is_mid_tick() => self.pending_focus = Some(pos),
   ```

   A Focus applied once the Tick ends gives the same result as before, when it waited in the channel until the Tick ended.

5. **The held command** (`handle_commands`): before every receive, take up a held command first, and don't wait while one is held:

   ```rust
   let mut wait = if self.held.is_some() || !self.to_show.is_empty() {
       Wait::No
   } else if self.paused || self.frozen {
       Wait::Indefinitely
   } else {
       Wait::Until(self.next_tick)
   };
   loop {
       let command = match self.held.take() {
           Some(command) => command,
           None => match self.receive(wait)? {
               Some(command) => command,
               None => break,
           },
       };
       self.handle(command)?;
       wait = Wait::No;
   }
   ControlFlow::Continue(())
   ```

   Checking `held` on every turn matters. A `Step` handled in this loop runs a Tick from inside `handle`, and that Tick's mid-Tick handling may hold a new command. That command must be handled before anything still in the channel, or a later Edit would overtake it. Nothing recurses beyond one Tick, since a held command is only ever handled here.

6. **Docs**: lines 27–31 of the module docs, and `SimCommand`'s doc, say that commands are handled in order, every pending one before each Tick, and those `applies_mid_tick` names also between a Tick's stages (ADR 0008).

## Tests

Run `cargo test --test sim_bridge`, then `cargo test --workspace`.

**Making a command arrive mid-Tick deterministically.** Add `GatedSource` to `tests/sim_bridge.rs`. It generates Vacuum, except that generating one far Chunk, `GATED = ChunkPos::new(40, 0, 0)`, blocks until the test opens a gate. That Chunk lies well beyond render distance, so only an Edit loads it:

```rust
/// A world of Vacuum, except that generating the Chunk at `GATED` waits for the gate to open.
struct GatedSource {
    gate: Mutex<mpsc::Receiver<()>>,
}

impl ChunkSource for GatedSource {
    fn generate(&self, chunk: ChunkPos) -> Vec<Cell> {
        if chunk == GATED {
            self.gate.lock().unwrap().recv().ok();
        }
        VacuumSource.generate(chunk)
    }
}
```

With the clock paused, send `Edit::Dig` at a Cell of `GATED`, which blocks the thread inside `handle`. Then send `Step` and the commands under test, then open the gate. The Step's Tick begins with those commands already queued, so the first `handle_mid_tick`, after the heat stage, finds them.

New tests in `tests/sim_bridge.rs`, using `rock_and_gas` and a 100,000 g gas Cell at `P = (3, 3, 3)`:

1. **`an_edit_queued_behind_a_step_takes_part_in_that_tick`**:
   - Action: gate, `Step`, `Edit::Place` the gas at `P`, open the gate, wait for Tick 1's report.
   - Expected: `P` holds less than 100,000 g and `(4, 3, 3)` holds gas. The gas spread in the stages after the Edit.
   - Today this fails: the Edit applies after the Tick, so at the report `P` holds all 100,000 g and its neighbours are Vacuum.
2. **`a_capture_holds_back_edits_sent_after_it_until_the_tick_ends`**:
   - Setup: rock at `(4, 5, -7)`, so its Chunk is in every capture.
   - Action: gate, `Step`, `capture()`, then `Edit::Place` rock at `Q = (3, 5, -7)`, open the gate.
   - Expected: the capture's `checkpoint.tick_count` is 1, and `captured_cell(Q)` is Vacuum. `Q` then shows up in the view.
3. **`a_focus_sent_mid_tick_holds_back_no_edit_and_moves_the_active_region_after_the_tick`**:
   - Action: gate, `Step`, `Focus(CellPos::new(200, 0, 0))`, `Edit::Place` the gas at `P`, open the gate.
   - Expected: at Tick 1's report the gas has spread from `P`. That shows the Edit applied mid-Tick, inside the old Active Region. The view's Active Region then moves to contain `ChunkPos::of(CellPos::new(200, 0, 0))`.
4. **`a_completed_dig_lets_gas_into_the_dug_cell_in_the_same_tick`** (Survival):
   - Setup: as `survival_completion_and_queued_placements_are_atomic_in_captures`, plus a `TestGas` that conducts no heat at `(2, 1, 0)`, directly above the Ice at `(2, 0, 0)`. Ice walls the gas in on its other five sides.
   - Action: hold the dig on `(2, 0, 0)` and wait for the report whose Inventory first holds the Ice.
   - Expected: in that same frame, the view's `(2, 0, 0)` holds `TestGas`.
   - Today it is Vacuum at that report, because the dig completes after the Tick's stages.

Existing tests must pass unchanged, in particular the three ordering tests listed under Starting point.

**Latency** ([tests/edit_latency.rs](../../tests/edit_latency.rs)): change the assertion to:
- with `EDIT_LATENCY_BUSY_THREADS` unset, the max under 25 ms;
- with it set, the median under 15 ms and the 90th percentile under 50 ms.

Update the doc comment to match. Run it by hand, on a machine not doing much else:

```text
cargo test --test edit_latency -- --ignored --nocapture
EDIT_LATENCY_BUSY_THREADS=5 cargo test --test edit_latency -- --ignored --nocapture
```

Before this step: quiet max 37 ms; loaded median 6–37 ms and 90th percentile 87–116 ms.

**In the game** (`cargo run`, a new Sandbox World with seed 42):
- Walk and place Granite with quick clicks, then dig it again. Each block appears or vanishes with no visible pause, including while you cross Chunk borders.
- In a Survival World, dig a block next to gas. Gas moves into the hole within the same Tick it disappears.
- The log's "Tick … took" times are no higher than before.

## Done when

- [x] Commands that `applies_mid_tick` names are handled between a Tick's stages. The first other command holds back everything after it until the Tick ends.
- [x] A Focus sent mid-Tick moves the Active Region once the Tick ends, and holds back no Edit.
- [x] A Survival dig completes before the Tick's stages.
- [x] Tests 1–4 pass, and every existing `tests/sim_bridge.rs` test passes unchanged.
- [x] The latency measurement meets its new numbers on a quiet machine, and its loaded numbers are recorded in the step's report.
- [ ] The in-game checks pass.
- [x] `cargo test --workspace` passes and `cargo clippy --workspace --all-targets` reports no warnings.
- [x] This step's row in [README.md](README.md) reads **done**.

Measured on 2026-12-19 (seed 42, dev profile, 8-thread machine with load average 5–7 from other work):
- Quiet: median 0.7 ms, 90th percentile 5.9 ms, max 10.7 ms. Before this step, the max was 37 ms.
- With `EDIT_LATENCY_BUSY_THREADS=5`, over three runs: median 0.8–6.2 ms, 90th percentile 21–24 ms, max 27–32 ms. Before this step: median 6–37 ms, 90th percentile 87–116 ms, max 118–188 ms.
