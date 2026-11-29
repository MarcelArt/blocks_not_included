# Step 26 · Walkable X/Z wrap

Read [CONVENTIONS.md](CONVENTIONS.md), [BEVY-0.20-NOTES.md](BEVY-0.20-NOTES.md), and the [Phase 3 scope](../phase-3-plans.md).

**Prerequisites** — Step 25 implementation.

## Goal

Walk across both horizontal seams in the running game. Place a landmark near a seam, see and collide with it from both sides, then return to it after a full lap.

## Implementation

1. **Define the horizontal bounds in `crates/sim`.** Use one canonical Cell and Chunk address for each location. Wrap negative and positive X and Z with Euclidean remainder. Keep Y within the existing finite bounds for this step. Start with a prototype 16 Chunks wide and 16 Chunks deep, or 512 m on each axis. A render window with the current radius of six Chunks spans 13 Chunks across, so it can show each canonical Chunk at most once.
2. **Teach the storage and Focus about the bounds.** In `crates/sim/src/{region,simulation}.rs`, keep the Active Region centred in local coordinates, with unique canonical Chunk keys for storage, lookup, load, and Edits. An Edit addressed from either side of a seam must affect the same stored Cell. Keep the prototype's simulation clock stopped, including debug stepping, until step 27. Allow loading and Edits during play.
3. **Make a repeatable fixture.** In `crates/worldgen`, add a small surface fixture for the prototype with a continuous walkway across each seam and distinct landmarks. Start near the corner where both seams meet. Open it with `cargo run -- --planet-prototype` through `src/main.rs` and the existing session startup. Scope the argument to the development build and use a temporary session outside the World save catalog.
4. **Stream and draw the neighbours you can walk to.** In `src/sim_bridge.rs` and `src/world/view.rs`, select the view around the local Focus and keep snapshots keyed by canonical Chunk. In `src/render` and `src/overlay`, place each mesh in the nearby copy of the grid and wrap its neighbour lookups and invalidation. Keep the camera and body in continuous local coordinates across crossings, and use the same Cell lookup for collision, raycasts, readouts, and tools. Show canonical X/Z in the prototype debug readout so crossings are easy to check.

## Seams and tests

- In `crates/sim/tests`, check that `-1` wraps to `511`, `512` wraps to `0`, and both wrap together at a corner. Check the equivalent Chunk addresses and confirm that Y stays unchanged. Move Focus across the corner and check that each relevant Chunk is loaded once. Edit the same Cell through two addresses and read the result through both.
- In `tests/sim_bridge.rs` or `tests/sessions.rs`, open the fixture, move Focus across a seam, and check that nearby Chunks arrive at the expected local offsets. Drive a Place or Dig across the seam and verify that the rendered neighbourhood and collision lookup see the canonical edit. Verify that the prototype produces no save entry.
- In the running game, walk each seam in both directions and look back from flight. Check for a gap, duplicate landmark, collision discontinuity, or snap in the camera. Place a landmark next to a seam, fly one complete lap, and land beside it.

## Done when

- [ ] The development command opens the test Planet near the seams.
- [ ] Walking, flight, collision, and Edits agree across X, Z, and their corner.
- [ ] One full lap brings you back to the same placed landmark.
