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

## Implementation and verification

- **Removed.** `src/orbit/` (projection, globe, markers, warm-up copies, orbital flight, handoffs, haze and sky darkening, the globe's sun and render layer) and `OrbitPlugin` are gone. Every step-28 change outside it in the game crate is reverted, so `src/{lib,main,readout,sim_bridge}.rs`, `src/player/mod.rs`, `src/render/{mod,scene}.rs` and `src/tools/mod.rs` match step 27 again.
- **Player.** `OnTheGround` is gone; looking, moving and the focus filter on `Without<AwaitingSpawn>` only, as before step 28. The spawn and pause gates, the flight toggle, walking collision and reach-limited tools are untouched. `turned`, `Controls`, `MAX_FRAME_STEP` and the sun's constants, widened for the orbit, are private again.
- **Readout and tools.** The readout's orbit rows are gone. `aim` raycasts from the eyes at every height, so tools work wherever a Cell is within reach.
- **Streaming.** `Destination` is gone, and `follow_focus` moves render distance around the focus's Chunk alone. `SimStart::planet`, split out so the retired gated-terrain test could pass its own source, is folded back into `SimStart::planet_prototype`. Wrapped neighbour selection, canonical snapshots, vertical limits and the worker's loading and pause behaviour are unchanged.
- **Sky and lighting.** With the haze gone, the camera clears to the scene's `ClearColor` sky at every height. The sun, sky light and lamp are step 27's.
- **Kept.** The far-side pyramid in `crates/worldgen`'s prototype fixture stays. This step is game-only, and step 31 retires the fixture.

Tests:

- `tests/orbit_projection.rs` (6), `tests/planetary_flight.rs` (2) and the unit tests in `src/orbit/globe.rs` (1) and `src/orbit/mod.rs` (1) are retired with the orbit.
- `tests/sessions.rs` (+1): on the prototype Planet, two taps of Space fly; Space climbs from the ground to past 90 m; W flies across both seams at the corner, from (10.5, 10.5) to past (−10, −10) in local coordinates; Shift descends to 2 m; two taps walk again, and the body lands at y = 0. Every frame of flight moves the body exactly 0.6 m (12 m/s × 50 ms) the expected way, through 88 m both ways, with the camera at the eyes and the focus at the feet. Over the corner, the Chunk at canonical (9, 0, 9) loads, (6, 0, 6) leaves, and every Chunk drawn lies once within render distance of (−1, 2, −1). A Granite block Placed at (14, 0, 40) before the climb is still in the world view after the landing, its Chunk drawn at (0, 0, 32).
- Red first: with `OrbitPlugin` added to the test's app, the test failed at the old takeoff height, with the camera moved to the globe 10 km below. Mutation checks, each reverted, also turned it red: the focus held still above 88 m, and render distance never moved after the first time.
- `tests/sessions.rs`, changed: the prototype test's check that P stops the clock waited a fixed 300 ms for a Tick in progress to end, then expected the count to hold still. With the new test running beside it, a Tick sometimes took longer, and it failed in 2 of 5 runs. It now waits for a capture sent after P, which the thread takes only once it has handled the Pause. 8 of 8 runs passed after the change, and a thread that ignored Pause still failed it.
- `cargo test --workspace` (337) and `cargo clippy --workspace --all-targets` pass with no warnings.

### Observations for step 31

- **The ground leaves render distance above 96 m.** Render distance reaches 3 Chunk layers below the focus's. The prototype's ground, at y = −1, is in layer −1, so it is streamed only while the feet are below y = 96. Higher up, flight shows the sky alone until the player comes back down. Above the Planet's ceiling, render distance holds nothing at all. Step 28 set its takeoff height just under this limit. New Game's Planet reaches to y = 256, so step 31's check, which flies above the old takeoff height, will meet this limit about 96 m above the local surface.

## Done when

- [x] The game has one terrain view throughout ascent and descent, with ordinary flight controls. (Headless, in `tests/sessions.rs`; the in-game check through New Game is step 31's.)
- [x] The wrapped Planet, terrain lighting, simulation, and Edits work through the same session.
- [x] Orbit projection, landing prefetch, and their runtime callers have been removed.
