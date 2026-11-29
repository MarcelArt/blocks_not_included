# Step 28 · Seamless takeoff and landing

Read [CONVENTIONS.md](CONVENTIONS.md), [BEVY-0.20-NOTES.md](BEVY-0.20-NOTES.md), and the [Phase 3 scope](../phase-3-plans.md).

**Prerequisites** — Steps 26 and 27.

## Goal

Use the existing flight controls to climb from the test Planet into space, steer around its globe, and descend to a chosen landmark. The player keeps control and can return to the original landing spot.

## Implementation

1. **Define the mapping in both directions.** In the game crate, derive longitude and latitude from the vector from the Planet's centre to the player's flight position. Map longitude to X and latitude to Z for the prototype. Use the inverse for takeoff. Use one reference radius for the globe's surface and the corresponding Y level in the fixture. Convert heading and motion between the orbital frame and the local ground frame. Specify a deterministic rule for polar approaches, where longitude is ambiguous. Keep this projection separate from canonical Cell addresses.
2. **Draw the same two landmarks at both scales.** Reuse the surface fixture's landmark coordinates to place corresponding markers on a low-detail spherical Planet viewed from space. Put one landmark well inside the map and the other near a Z seam. Use the existing flight inputs with altitude-appropriate speeds and a single view that can move between frames.
3. **Stream the intended landing area.** In `src/sim_bridge.rs`, request Chunks around the projected entry point while the player steers toward the Planet. Refresh the request when they change course. Use an altitude overlap to hand off once terrain and collision data around the current destination are ready. If streaming is late, keep steering available and limit descent within the overlap until it catches up. Use distance or haze to soften the visual change. Apply separate enter and exit heights so small altitude changes cannot bounce between the two views.
4. **Complete the return path.** Climb from the existing local scene and hand off to the orbital view using the inverse mapping. Check that the surface scene resumes at the intended coordinates on descent and that Edits made before takeoff remain visible after returning.

## Seams and tests

- Unit-test the two landmark coordinates in both directions and a longitude near its wrap. Compare using wrapped horizontal distance and require the round trip to land within one Cell of each coordinate. Check the chosen polar fallback and verify that opposite approaches produce distinct coordinates.
- In a headless game test, delay terrain readiness while requesting a descent. Check that controls remain available, the handoff waits for the current target after a change of course, and crossing back into space preserves heading and motion in the converted frame. Test small reversals within the overlap.
- In the running game, take off above the first landmark, fly to the other side, and descend near the second. Fly back to the first. Repeat by approaching the Z seam from both sides. Record where the globe and ground match and where the wrap becomes visible as a geographic discrepancy.

## Done when

- [ ] Takeoff and descent are playable in one session with continuous steering and no loading screen.
- [ ] The two orbital approaches lead to their intended landmarks. The return trip reaches the same edited terrain.
- [ ] The Z-seam flight observations are ready for the [geometry review](../phase-3-plans.md#geometry-review-after-step-28).
