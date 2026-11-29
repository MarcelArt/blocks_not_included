# Step 30 · Generate seamless wrapped terrain

Read [CONVENTIONS.md](CONVENTIONS.md), the [Phase 3 scope](../phase-3-plans.md), and [ADR 0006](../adr/0006-playable-planets-wrap.md).

**Prerequisites** — Step 29.

## Goal

Generate a finite Planet from a World Seed. Its terrain reads as one continuous landscape when crossing either seam on foot.

## Implementation

1. **Pass Planet bounds into generation.** In `crates/worldgen/src/lib.rs`, add a bounded entry point to the existing `Generator` and reuse the current Element and Phase Transition rules. Canonicalize the Chunk address before sampling it. The normal New Game path switches in step 31.
2. **Make the terrain fields periodic.** In `crates/worldgen/src/layout.rs`, wrap the sampling of surface height, Dirt depth, caves, pocket shapes, and pocket kinds along X and Z. Start by blending each existing noise field with samples offset by one period along each axis, using smooth weights that flatten at the boundaries. Keep Y sampling unchanged. The blend joins the first and last columns as the player crosses a seam.
3. **Keep the current terrain profile.** In the first generated Planet, use 16 × 16 Chunks horizontally, with bottom Y at −1024 and top Y exclusive at 256. Generate the existing Bedrock Element on the protected bottom layer. Keep the remainder of the deep Magma band and the current hills, caves, resource pockets, and Oxygen Atmosphere. Derive floor placement from the provided bounds so later Planets can have different dimensions.
4. **Measure generation before the cutover.** Compare a fixed seed using `crates/worldgen/examples/generation_timings.rs` and record the cost of generating the Chunks needed around spawn. Pin a representative fingerprint for the wrapped generator. Bump the shipped generation revision when step 31 makes the wrapped generator the saved baseline.

## Seams and tests

- In `crates/worldgen/tests/generation.rs`, confirm that the same seed, bounds, and canonical Chunk give identical Cells when requested in different orders and through equivalent addresses. Test a seed change and unequal X/Z periods too.
- Test continuity at each seam and at the corner for both surface and underground fields. Compare samples approaching the seam from both sides in the periodic sampler. Whole-lap Chunk aliases exercise address identity, and nearby samples across the seam exercise continuity.
- Check that the floor is solid Bedrock with zero thermal conductivity and no Phase Transition, the layer above still has the deep Magma band, and the Atmosphere and generated Cells satisfy the existing worldgen invariants.

## Done when

- [ ] One seed and set of bounds generate a repeatable Planet with hills, caves, and pockets across both seams.
- [ ] The generated floor and the existing terrain rules pass their headless checks.
- [ ] Generation cost and representative spawn timings are recorded for step 31.
