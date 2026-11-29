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

## Done when

- [ ] Both wrap seams work for Water, gas, and heat within the Active Region.
- [ ] Repeated seam crossings preserve Chunk state and keep lookup work bounded by the Active Region.
- [ ] The floor stays intact and transfers zero heat. Gas escape uses the configured upper boundary.
