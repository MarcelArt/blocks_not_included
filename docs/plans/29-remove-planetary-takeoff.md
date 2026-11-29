# Step 29 · Remove planetary takeoff

Read [CONVENTIONS.md](CONVENTIONS.md), [BEVY-0.20-NOTES.md](BEVY-0.20-NOTES.md), and the [Phase 3 scope](../phase-3-plans.md).

**Prerequisites** — Steps 26–28.

## Goal

Flying high keeps the player in the same terrain view. The player can fly around a wrapped Planet, descend, and walk back to a Cell they edited.

## Implementation

1. **Remove the orbital scene and handoff.** Remove `src/orbit/`, its export in `src/lib.rs`, and `OrbitPlugin` in `src/main.rs`. This removes the globe, orbital markers, extra lighting, camera layer changes, altitude handoff, and transition haze. Review the orbit-only changes in `src/render/scene.rs` and keep the terrain sky and lighting.
2. **Give the player systems ownership at every altitude.** Remove `Orbiting` filters and comments from `src/player/mod.rs`, `src/readout.rs`, and `src/tools/mod.rs`. Keep the existing spawn and pause gates, flight toggle, walking collision, crosshair readout, canonical coordinates, and reach-limited tools.
3. **Stream around the player again.** Remove the landing `Destination` resource from `src/sim_bridge.rs` and let the current Focus determine render distance. Keep wrapped neighbour selection, canonical snapshots, finite vertical bounds, and the worker's loading and pause behavior.
4. **Update tests at the surviving seams.** Retire `tests/orbit_projection.rs` and the orbital handoff tests in `tests/planetary_flight.rs`. Keep wrap and surface movement regressions in their existing suites. Use the existing wrapped test session to cover high-altitude flight until step 31 switches New Game over.

## Seams and tests

- In `tests/sessions.rs`, use normal flight input to ascend past the old takeoff threshold, move horizontally across a seam, descend, and toggle back to walking. Check that Y changes continuously through the old threshold, Focus and streaming follow the player, and the Edit made before climbing remains visible.
- Run the existing wrap, overlay, movement, flight toggle, and session teardown tests. The in-game check through New Game is in step 31.

## Done when

- [ ] The game has one terrain view throughout ascent and descent, with ordinary flight controls.
- [ ] The wrapped Planet, terrain lighting, simulation, and Edits work through the same session.
- [ ] Orbit projection, landing prefetch, and their runtime callers have been removed.
