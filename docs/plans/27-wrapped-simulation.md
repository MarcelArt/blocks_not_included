# Step 27 · Simulation across the wrap

Read [CONVENTIONS.md](CONVENTIONS.md), [BEVY-0.20-NOTES.md](BEVY-0.20-NOTES.md), and the [Phase 3 scope](../phase-3-plans.md).

**Prerequisites** — Step 26.

## Goal

When Chunks on opposite sides of a seam are both active, Cells exchange Mass and heat as ordinary neighbours. The test Planet has a finite vertical range and an unbreakable, perfectly insulating floor.

## Implementation

1. **Follow wrapped neighbours during each Tick.** Reuse step 26's bounds in `crates/sim/src/grid.rs` and the heat, gas, and liquid passes. In `transfer.rs` and `displacement.rs`, use canonical destinations when grouping proposed moves and keep deterministic ordering. Keep the flat lookup sized to the local Active Region when it straddles a seam. A box around the minimum and maximum canonical X/Z would span most of the Planet at a seam.
2. **Wake the Chunks that gained or lost a neighbour.** Check `crates/sim/src/{simulation,settled}.rs` for direct neighbour arithmetic. When Focus moves, make entering, leaving, and settling work across the wrap. Keep the boundary with Dormant Chunks sealed and insulated. Each canonical Chunk appears once in the Active Region.
3. **Give the fixture its own finite Y bounds.** Use its configured lower and upper bounds for simulation loading, spawn searches, and streaming. In `crates/worldgen`, generate the bottom layer as a solid floor with zero thermal conductivity and no Phase Transition. In `crates/sim`, reject Edits that would dig, overwrite, or change the temperature of that layer, including through horizontally wrapped addresses. Gas can escape through the existing mechanism at the Planet's upper boundary. Keep the test fixture isolated from the existing Magma-floor sandbox.
4. **Run the prototype clock.** Extend the fixture with small Water, gas, and heat demonstrations spanning the seams. Enable Ticks and use the existing Mass and temperature Overlays to make the transfers visible.

## Seams and tests

- In `crates/sim/tests`, compare a sealed two-sided fixture straddling each seam with the same fixture spanning an interior Chunk border. Give each test a single flow or conduction path. Check that Water and gas cross the seam, heat crosses it, total Mass is conserved below the upper boundary, and the translated results agree after each Tick. Keep inputs free of ties that depend on absolute Cell position.
- Shift Focus so a Chunk across a seam becomes Dormant. Verify that exchange stops and resumes when it becomes active again, with the previously stored Cells intact. Run the seam fixture with one and several simulation threads and compare the results.
- At a wrapped address on the floor, try Dig, Place, and a temperature shift. Check the floor Cell stays identical and that an isolated warm Cell directly above it loses no heat to it. Check that gas loss occurs at the configured top layer and is accounted for.
- In the running game, release Water across a seam and watch it collect on the far side. Use the temperature Overlay to check the hot-to-cold path and try to dig through the floor.

## Implementation and verification

- **Canonical neighbours** (`crates/sim/src/grid.rs`, `bounds.rs`). Every pass plans with canonical addresses. The Cells it visits are canonical already. Every face neighbour it reads or moves Mass to comes from `Cells::neighbour`, which is `Bounds::step`: one step with a compare instead of a division, wrapping across a seam. Transfers, Displacement candidates, roles, exits, Vacuum claims and tie-break seeds therefore name each Cell once, whichever side planned the move. Arrivals still mix their heat in the order of their sources' canonical addresses. `apply_batches` and `write_cells` debug-assert that every position is canonical. Vertical steps use plain offsets, since y never wraps.
- **Lookup sized to the Active Region.** `Layout` covers the Active Region's own box, by local address, instead of the bounding box of the stored canonical keys. `place` lifts any address to its copy in that box (`Bounds::copy_from`), so `Grid::cell`, `Grid::chunk`, heat's border pairs and `visits` all find Chunks across a seam. A Cell in a Chunk of the Active Region that isn't stored reads as Vacuum, and one outside it as the sealed edge, as before. Keys stay sorted canonically, so results are gathered in the same order.
- **Waking.** `move_region` already woke every Chunk sharing a face with one that entered or left, through `ActiveRegion::contains`, which accepts any address. So it wakes across a seam with no change. `settled.rs` does no neighbour arithmetic.
- **Vertical limits** (`bounds.rs`, `region.rs`). `Bounds` now carries a bottom and a top, the sandbox's `WORLD_BOTTOM_Y`/`WORLD_TOP_Y` by default, set with `with_vertical_limits(bottom_y, top_y)`, and an optional floor, `with_floor()`. Loading, `set`, the Active Region's cut-off, checkpoint validation and gas escaping to space use the bounds' own limits through `holds_chunk_layer` and `chunk_layers`.
- **The floor.** `Simulation::apply` now returns whether it applied the Edit. It refuses any Edit at `floor_y()`. Y never wraps, so every horizontal address of a floor Cell is refused. `set` still writes there, for tests and world generation. The game's tools don't send a Dig, Place or heat-brush Edit to the floor, and the bridge logs a refused Edit at debug level.
- **Fixture** (`crates/worldgen/src/prototype_planet.rs`). `PrototypePlanet::BOUNDS` is `Bounds::wrapped(16, 16).with_vertical_limits(-32, 128).with_floor()`. Its bottom layer, y = −32, is Bedrock, a new Element appended to `assets/elements.ron`: solid, conductivity 0, no Phase Transition. `DEMONSTRATIONS` lists three seam demonstrations near the corner:
  - *X seam basin*: a 12 × 4 × 4 pit across the X seam, Water before it and Oxygen past it.
  - *Z seam gas chamber*: a sealed Granite box across the Z seam, Carbon Dioxide before it and Vacuum past it.
  - *X seam heat slab*: Granite at 1200 K before the X seam and 275 K past it, where the Temperature Overlay's colours lie closest together.

  The sandbox's `Generator` is untouched.
- **Clock and streaming** (`src/sim_bridge.rs`, `src/debug_panel.rs`, `src/player/mod.rs`). Step 26's clock lock is gone: `SimStart`, `SimBridge` and `SimThread` lost `clock_locked`, and the debug panel is back to its step-25 form. Render distance (`ChunkBox::around`) is cut off at the world's vertical limits. So are the spawn searches: `ground_column` and `ground_below` take the bounds, `release_saved_player` uses the view's bounds, and `just_above_surface` searches only within them.

Tests:

- `crates/sim/tests/wrapped_simulation.rs` (5): gas, Water and heat each cross both seams. Each fixture is a sealed one-Cell corridor, built both across the seam and across the interior border at 32, in one simulation. The two copies agree Cell for Cell after every Tick: same Element and Mass, temperature within 0.001 K. Invariants are checked every Tick, and the heat in the bar is conserved. A Dormant round trip, three times over: exchange runs, stops while the Chunk before the X seam is Dormant, with its Cells unchanged and nothing crossing, and resumes as it was left, until the corridor evens out. A Tick on 1 and 4 threads gives identical Cells for gas, Water, heat and two gases layering across the corner.
- `crates/sim/tests/planet_limits.rs` (5): the bounds' accessors. A Planet loads only within its own limits, by any address, and its Active Region is cut off there or empty beyond. Gas escapes at a ceiling of 64 but not under the sandbox's, and every Tick total plus lost equals the start. Dig, Place and both temperature shifts are refused at three addresses of a floor Cell and at a bare one. The layer above takes Edits, and a Planet without a floor lets its bottom layer be dug. A Tick across the corner of a `MAX_WRAP_CHUNKS` Planet completes.
- `crates/sim/tests/wrap.rs` (−1): step 26's test that a seam stays sealed is removed; it pinned the behaviour this step replaces.
- `crates/worldgen/tests/prototype_planet.rs` (+4): the bounds with limits and floor; Bedrock under open ground, walkways, seams, pond and demonstrations, solid, conductivity 0, no transitions; each demonstration's layout and temperatures; 40 Ticks from the spawn carry Water, Carbon Dioxide and heat across their seams with Mass conserved. And a warm Granite Cell on the floor, Vacuum on its other five sides, keeps its temperature to the bit for 20 Ticks, while the floor stays identical and refuses every Edit by local and canonical address.
- `src/player/mod.rs` (+1), `src/sim_bridge.rs` (+1): the ground column and render distance stay within the prototype's Chunk layers −1 to 3.
- `tests/sessions.rs` (changed): the prototype opens with its clock running. The game's view sees the basin's Water arrive past the X seam by both addresses, and P stops the clock.
- Mutation checks, each reverted, turned tests red:
  - `neighbour` returning the uncanonical offset.
  - `place` ignoring the wrap.
  - `apply` without the floor check, in both crates.
  - Gas escaping at the sandbox's ceiling.
  - Bedrock conducting heat.
  - A wrap-aware lookup spanning the stored keys' canonical box. This one left the 16-Chunk flow tests green, but the largest-Planet test failed to allocate 4 TB.
- `cargo test --workspace` and `cargo clippy --workspace --all-targets` pass with no warnings.
- **Sandbox cost.** `cargo bench -p worldgen` against the previous commit: busy 72.1 → 74.4 ms (+3%, p = 0.02), settled 45.9 → 46.4 ms and at rest 66 → 68 µs, neither a detectable change.

Checked in the real game with a temporary harness, since removed. It opened `--planet-prototype` in a window, paused the clock at Tick 0, flew the camera to each demonstration, took screenshots before and after 20 s of Ticks, and logged the Cells past each seam.

- **Basin.** Before, Water fills the −x half and the far half is open. After, Water has spilled across the X seam and fills the bottom of the far half: canonical (0, −4, 21) went from Oxygen at 1,430 g to Water at 1,000,000 g. Its surface is still a slope then. A headless run shows the 12 columns go from 2.95 down to 1.05 Cells of Water at Tick 100 and level out at 2.00 each by Tick 1200, with no step at the seam. Sideways spreading evens out like diffusion along a channel.
- **Gas chamber.** In the Mass Overlay, only the empty half past the Z seam stands out at first. After, the whole chamber shades across the seam, and (30, 1, 0) went from Vacuum to 907 g of Carbon Dioxide.
- **Heat slab.** In the Temperature Overlay, the slab is pale left of the X seam and blue right of it. After, the Cells beside the seam on the cold side have turned green, and (0, 0, 492) went from 275 K to 311 K.
- **Released Water.** Twelve full Cells of Water Placed on the X walkway just before the X seam ran under the gate and across: 141 kg at x = 0 and 62 kg at x = 2.
- **Floor.** Dig and a 500 K shift sent to the floor at (−1, −32, 10), at its canonical address past both seams, and at (5, −32, 5) left all three Bedrock at 3,000 kg and 288 K.

## Deferred

- **Saving a Planet.** `Simulation::restore` and `Checkpoint` still assume an endless world, so a Planet's bounds and floor aren't saved; the phase plan leaves the durable Planet format to an ADR after step 28.
- **A glossary entry for the floor.** "Floor" is used in its plain sense here, and Bedrock is an ordinary Element in the data file. If the floor becomes a lasting part of every Planet, it may deserve a `CONTEXT.md` entry.

## Done when

- [x] Both wrap seams work for Water, gas, and heat within the Active Region.
- [x] Repeated seam crossings preserve Chunk state and keep lookup work bounded by the Active Region.
- [x] The floor stays intact and transfers zero heat. Gas escape uses the configured upper boundary.
