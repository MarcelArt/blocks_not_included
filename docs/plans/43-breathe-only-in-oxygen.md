# Step 43 · Breathe only with the head in Oxygen

Read [shared conventions](CONVENTIONS.md). Index: [Phase 4 follow-ups](README.md#phase-4-follow-ups).

**Prerequisites**: step 42. Exhaling into an Oxygen head Cell clears it with **Clearing** ([CONTEXT.md](../../CONTEXT.md)).

## Goal

The Survival player breathes in *and* out only while their head Cell holds Oxygen, at least one breath's worth (`Physiology::breath_grams`, 2 g). Anywhere else (water, Vacuum, Carbon Dioxide, Hydrogen, any gas but Oxygen) they hold their breath. The time since their last breath keeps counting, and after `breath_hold_ticks` (50 Ticks, 10 s) they lose 1 health per Tick, as now. A breath's Carbon Dioxide that couldn't be released stays held. It goes out the next time the head is in Oxygen, before the next in-breath. The HUD's Breath row reads "Holding breath · 4.2 s" while a due breath is missed. The step ends with the body's rules and that one HUD row.

## Starting point

- [crates/sim/src/physiology.rs](../../crates/sim/src/physiology.rs), `breathe(sim, vitals, head, rules) -> bool`:
  1. If `pending_exhale_grams > 0`, it tries `sim.exhale` *wherever the head is*. After step 42, that succeeds in almost any gas, so a held breath goes out into Nitrogen or Carbon Dioxide too.
  2. It counts down `ticks_until_breath`. When the breath is due and nothing is held, `inhale` takes `breath_grams` of Oxygen from the head Cell. `inhale` already refuses anything but Oxygen with enough Mass.
  3. After a successful in-breath, it exhales at once, holding the breath if that fails.
  4. Otherwise it increments `ticks_without_breath`.
- `Vitals` (`ticks_until_breath`, `ticks_without_breath`, `pending_exhale_grams`), `Vitals::hazards` (suffocating after `breath_hold_ticks`), `Physiology::default()` (interval 10, 2 g, hold 50).
- [src/readout.rs](../../src/readout.rs), `breath_text(vitals)`: "Exhale blocked (N g held)" when a breath is held, else "N.N s since last". Its unit test `the_body_shows_what_costs_it_health_and_a_held_breath` expects "10.2 s since last" at 51 Ticks.
- Tests: [crates/sim/tests/physiology.rs](../../crates/sim/tests/physiology.rs). `live` checks that Cells plus the held breath keep their Mass every Tick. `water_vacuum_and_other_gases_give_no_oxygen_so_health_falls_after_fifty_ticks` and `a_blocked_exhale_is_held_and_released_once_an_exit_opens` already cover the no-Oxygen and blocked-exhale paths.

Files to modify: `crates/sim/src/physiology.rs`, `src/readout.rs`, `crates/sim/tests/physiology.rs`.

## Design

1. **One test of where the head is** (`physiology.rs`). Factor the Oxygen check out of `inhale`:

   ```rust
   /// Whether the head Cell holds at least `grams` of Oxygen: the only place the body breathes.
   fn in_oxygen(sim: &Simulation, head: CellPos, grams: u32) -> bool {
       let Some(oxygen) = sim.elements().id_of("Oxygen") else { return false };
       let Some(pos) = changeable(sim, head) else { return false };
       let cell = sim.get(pos);
       cell.element == oxygen
           && sim.elements().get(oxygen).phase == Phase::Gas
           && cell.mass_grams >= grams.max(1)
   }
   ```

2. **Gate the whole breath on it** (`breathe`). Check once, at the start, against the Cells as they stand:

   ```rust
   fn breathe(sim: &mut Simulation, vitals: &mut Vitals, head: CellPos, rules: &Physiology) -> bool {
       vitals.ticks_until_breath = vitals.ticks_until_breath.saturating_sub(1);
       if !in_oxygen(sim, head, rules.breath_grams) {
           // Holding breath: nothing goes in or out.
           vitals.ticks_without_breath = vitals.ticks_without_breath.saturating_add(1);
           return false;
       }
       // A held breath goes out first, then a due breath is taken, as before.
       …
   }
   ```

   The rest is unchanged in order and Mass accounting. After releasing a held breath, the head Cell holds Carbon Dioxide, so an in-breath due that same Tick fails and is retried on later Ticks. That is the existing "a due breath stays due" rule.

3. **Update the module docs** of `physiology.rs` ("# Mass" and the breathing paragraph) to say that breathing happens only with the head in Oxygen.

4. **HUD text** (`src/readout.rs`). `breath_text` takes the rules too, because "holding" means a due breath was missed:

   ```rust
   fn breath_text(vitals: &Vitals, rules: &Physiology) -> String {
       let seconds = vitals.ticks_without_breath as f32 * 0.2;
       if vitals.pending_exhale_grams > 0 {
           format!("Exhale blocked ({} g held)", vitals.pending_exhale_grams)
       } else if vitals.ticks_without_breath >= rules.breath_interval_ticks {
           format!("Holding breath · {seconds:.1} s")
       } else {
           format!("{seconds:.1} s since last")
       }
   }
   ```

   The harm row already shows "Suffocating" once `hazards().suffocating` holds. Update the caller to pass the `Physiology` it already uses for `harm_text`.

## Tests

`crates/sim/tests/physiology.rs`, through `Simulation::advance_body` (via `live`). Run with `cargo test -p sim --test physiology`.

- **New `a_held_breath_waits_outside_oxygen_and_goes_out_once_the_head_is_in_oxygen_again`**.
  - Setup: the room of `a_breath_every_ten_ticks_…` (sealed, `(-1, 0, -1)` to `(1, 2, 1)`), filled with Nitrogen at 1,000 g and 310 K. Under step 42, Clearing *could* move that Nitrogen. `Vitals { pending_exhale_grams: 2, ..Vitals::new(&rules) }`, contacts `standing()`.
  - Live 10 Ticks. The breath stays held (`pending_exhale_grams == 2`), the room holds no Carbon Dioxide, Nitrogen is still 27,000 g, and `ticks_without_breath == 10`.
  - Refill every inside Cell with Oxygen at 1,000 g and 310 K (an Edit). Live one Tick: `pending_exhale_grams == 0`, the room holds 2 g of Carbon Dioxide, and that Tick's `breathed` is false.
  - Live up to 20 more Ticks until `breathed`: Oxygen has fallen by exactly 2 g since the refill (26,998 g; 27 × 1,000 − 2).
- **New `exhaling_never_happens_outside_oxygen`**. The same room filled with Carbon Dioxide at 1,000 g and 310 K, so a merge would be trivial, and a breath is held. After 60 Ticks the room still holds 27,000 g of Carbon Dioxide, the breath is still held, and health is 90 (Ticks 51–60 each cost 1).
- **Existing tests stay green unchanged**: `a_breath_every_ten_ticks_…`, `water_vacuum_and_other_gases_…`, `a_blocked_exhale_is_held_and_released_once_an_exit_opens` (its head stays in Oxygen) and `a_respawn_restores_vitals_…`.

`src/readout.rs` unit test `the_body_shows_what_costs_it_health_and_a_held_breath`, with default rules: 3 Ticks → "0.6 s since last"; 21 Ticks → "Holding breath · 4.2 s" (21 × 0.2); 51 Ticks → "Holding breath · 10.2 s"; a held 2 g breath → "Exhale blocked (2 g held)". Run with `cargo test -p blocks_not_included --lib readout`.

Manual check (`cargo run`, Survival World): stand in open air and watch the Breath row: it cycles under 2 s. Dive into water, or dig a pit and fill it with Carbon Dioxide: it reads "Holding breath", counting up, and after 10 s health falls 5 per second (1 per Tick) with "Suffocating". Step back into air: the next breath comes within about 2 s, and health stops falling.

## Done when

- [x] The body breathes in or out only while the head Cell holds at least 2 g of Oxygen. Elsewhere it holds its breath and suffocates after 10 s at 1 health per Tick.
- [x] A held breath is released exactly once, the next time the head is in Oxygen, and Cells plus held breath keep their Mass on every Tick.
- [x] The HUD shows "Holding breath · N.N s" while a due breath is missed.
- [x] `cargo test --workspace` and `cargo clippy --workspace --all-targets` are clean.

## Results

Both new tests failed before the change: the held breath went out into Nitrogen on the first Tick, and merged into the Carbon Dioxide room (27,002 g). One more test pins the 2 g threshold, `less_than_a_breath_of_oxygen_at_the_head_is_holding_breath_too`: with 1 g of Oxygen at the head the breath stays held, and with 2 g it goes out. It too failed before the change. The existing physiology tests passed unchanged. All 411 workspace tests pass, and workspace Clippy reports no warnings.

The manual check in the game was not run. The harm row reads "No Oxygen" (`harm_text`), not "Suffocating" as the manual check above says; this step left it unchanged.
