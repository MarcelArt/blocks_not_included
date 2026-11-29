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

## Implementation and verification

- **Entry point** (`crates/worldgen/src/lib.rs`). `Generator::with_bounds(seed, elements, bounds)` builds the generator for any `sim::Bounds`. `Generator::new` is now `with_bounds(…, Bounds::INFINITE)`, and the sandbox's output is unchanged: its pinned fingerprint `0x2db2_82ec_ade3_9fe9` still holds. `generate` canonicalizes the Chunk address before sampling, and is the only place that does. The layout debug-asserts that every column it samples is canonical. `FIRST_PLANET_BOUNDS` is `Bounds::wrapped(16, 16).with_vertical_limits(-1024, 256).with_floor()`, for step 31 to wire into New Game.
- **Floor** (`lib.rs`, `layout.rs`). The floor layer, `bounds.floor_y()`, is Bedrock wherever the surface lies, at the temperature of the ground there (about 1517 K on the first Planet), which it never conducts. The Magma band is `MAGMA_BAND_CELLS` (one Chunk layer) up from `bounds.bottom_y()`, replacing the fixed `FLOOR_TOP_Y`. Every Cell, Bedrock included, still goes through the Phase Transition rules: a band 255 Cells down comes out as Igneous Rock, and a band 2047 down as Magma. Bedrock is a required Element only when the bounds have a floor.
- **Periodic fields** (`layout.rs`). A column's `Samples` hold where it samples each field along x and z, and with what weights. The sandbox samples at the column itself (`Samples::At`), bit for bit as before. A Planet blends four samples (`Samples::Blended`): at the column, a lap back along x, a lap back along z, and a lap back along both. The weights are products of `lap_weights(share)` = [√(1 − s), √s], with s the smootherstep of how far along the lap the column lies. They are 1 and 0 at the start of a lap, level off at both ends (so the slope doesn't change at a seam), and use only `+`, `×` and `√`, which are correctly rounded on every platform. Surface height, Dirt depth, caves, pocket shapes and pocket kinds all use the same samples. Y is sampled where the Cell is, as before. The blended value is clamped to −1..=1, so the documented limits hold: the surface stays within 40 Cells of y = 0, and the deep Magma stays too hot to freeze.
- **Why the squares sum to one.** Two weights that sum to 1 halve each field's spread halfway round along both axes. Measured with seed 2026 at the centre of the first Planet, caves filled 0.007 of the ground instead of 0.10, and pockets 0.0003 instead of 0.047. With weights whose squares sum to 1, unrelated samples blend into a field as wide as each one. Caves fill 0.116 of the ground beside the corner and 0.102 halfway round, and pockets 0.050 and 0.047.
- **Beside the corner, the Planet is the sandbox.** At canonical (0, 0) the weights are exactly (1, 0, 0, 0), so the column there is the sandbox's, bit for bit, for the same seed. Just past each seam, the lap-back sample, at the sandbox's x − 512, is at nearly full weight, and the column's own counts about 0.0003 at x = 511. The other sample's weight grows as about 3.2 × (d / 512)^1.5 with distance d from the seam: under 1% within 10 Cells, and 5% a Chunk away. Measured statistics in the Cells around the first Planet's corner were identical to the sandbox's around its origin.
- **Timings** (`crates/worldgen/examples/generation_timings.rs`, now timing both worlds, plus the Chunks a new World loads around the player at the origin). Release build, seed 2026, the last of three runs. Single-Chunk numbers varied by up to 1.8× between runs; the ratios held.

  | Seed 2026, release | Sandbox | First Planet |
  |---|---|---|
  | Sky Chunk | 0.23 ms | 0.56 ms |
  | Surface Chunk | 0.66 ms | 2.48 ms |
  | Underground Chunk | 4.8 ms | 18.9 ms |
  | Floor Chunk | 0.32 ms | 0.60 ms |
  | Active Region, surface / underground | 86 / 165 ms | 308 / 603 ms |
  | Spawn search at the origin | 2.4 ms | 6.4 ms |
  | Active Region around the spawn | 86 ms | 306 ms |
  | Render distance around the spawn (1,183 Chunks, one at a time) | 2.8 s | 9.8 s |

  Before this step, the sandbox's Active Region took 119 / 224 ms in the same example, so the sandbox's path didn't get slower.

Tests (`crates/worldgen/tests/generation.rs`, 11 → 22):

- The bounds: `FIRST_PLANET_BOUNDS` is 16 × 16 Chunks from a floor at −1024 up to 256, the sandbox's vertical limits.
- Address identity: on the first Planet and on a 4 × 6 one, six Chunks, beside the corner and each seam, halfway round, and deep, give identical Cells in forward and reverse order on fresh generators, and by five aliases each, up to 7 laps away. On the 4 × 6 Planet, 4 along x and 6 along z are aliases, but 4 along z and 6 along x are other Chunks. Seeds 1 and 2 differ in every Chunk on both Planets.
- Floor: Bedrock at y = −1024 under the corner, both seams, halfway round and two aliases, 3,000,000 g a Cell; Magma from −1023 to −993; Bedrock solid, conductivity 0, no transitions. On Planets with a floor at −2048 and at −256, the floor and band follow the bottom: Magma above the deep floor, Igneous Rock above the shallow one, and no Bedrock at −1024 on the deep one. Without a floor, the band reaches the bottom layer. Only bounds with a floor need Bedrock in the table.
- Seam continuity, compared with neighbours approaching the seam from both sides in the same rows: across the X seam, the Z seam (every row, on both Planets) and the corner (diagonal pairs in the 6 × 6 columns around it).
  - Surface steps are at most 2 Cells, and on average no more than 1.5 times those beside. In an exploratory run on the first Planet's X seam, they averaged 0.34 Cells across and 0.33 beside. Without the wrap, they averaged 15.
  - Dirt thickens by at most 1 Cell, and changes as often across as beside.
  - Underground, caves, pockets and pocket kinds are each alike across the seam at least 0.7 times as often as beside it. With seed 2026 they are alike 0.75–0.88, 0.36–0.63 and 0.92–0.97 of the time, against chance levels of about 0.11, 0.05 and 0.35.
- Across the Planet: caves and pockets are within 0.75–1.33 times as common halfway round as beside the corner. The surface spans 44 to 65 Cells along each seam and each line halfway round.
- Existing checks extended to the first Planet: every Cell keeps the invariants and lies within its Element's Phase Transition range, in every layer of the corner column and an X-seam column; sky Chunks astride the corner and seams are all Atmosphere; the first Tick of an Active Region astride the corner, and of one on the floor astride the X seam, makes no Phase Transition and conserves each Element's Mass.
- Pinned: the first Planet's fingerprint with seed 2026, `0xef76_df5f_5ee5_6db4`, beside `RULES_REVISION` 1.
- Mutation checks, each reverted, turned tests red:
  - Planets sampled without the blend: surface and underground continuity, and the pin.
  - Each field left unblended in turn: surface and Dirt continuity for the surface and Dirt; underground continuity for caves, pockets and pocket kinds. Unblended pocket kinds were alike 0.32 across against 0.96 beside, as chance predicts.
  - The x and z weights swapped in the corner's two mixed samples: both continuity tests.
  - Weights summing to 1: the halfway test, with caves at 0.007.
  - No canonicalization in `generate`: address identity and periods, through the layout's debug assertion. Before that assertion, the layout canonicalized as well, and this mutation passed.
  - A Magma band fixed at the sandbox's bottom: the floor-placement test.
- **Not caught: removing the clamp.** No Planet tried reaches it: 40 seeds each on 1 × 1, 2 × 2 and 1 × 3 Chunk Planets kept the unclamped surface within 40 Cells of y = 0. It stays as a guard for the documented limits.
- `cargo test --workspace` (348) and `cargo clippy --workspace --all-targets` pass with no warnings.

### Observations for step 31

- **Loading a new Planet takes about 3.5 times longer.** Each field is sampled four times. The sim thread loads render distance one Chunk between Ticks, nearest first, so an underground Chunk delays a Tick by about 20 ms at most, but the full 13 × 13 × 7 view takes about 10 s to fill in, against 3 s in the sandbox. Generating Chunks off the sim thread, or narrowing the view underground, would recover it. The Active Region at New Game takes about 0.3 s.
- **The spawn column matches the sandbox's.** The origin is the Planet's corner, where the blend weights are exactly (1, 0, 0, 0), so `just_above_surface` finds the same height as it does in the sandbox with the same seed.
- **Bedrock goes through the Phase Transition rules.** A rules file giving Bedrock a transition would put another Element on the floor. Step 31's check that Bedrock stays solid, insulating and without transitions covers this.
- **Bedrock is at the temperature of the deep ground**, about 1517 K, unlike the prototype's 288 K floor. It conducts nothing, so it never changes, but the Temperature Overlay shows the floor hot.
- **Revision.** `RULES_REVISION` is still 1. When step 31 bumps it, both fingerprint tests fail until they are re-pinned with it.
- **Other Planets.** `with_bounds` doesn't check that the surface, within 40 Cells of y = 0, lies inside the bounds' vertical limits, nor that the Active Region fits. Step 31 checks the Active Region. Planets with other heights will need the first.

## Done when

- [x] One seed and set of bounds generate a repeatable Planet with hills, caves, and pockets across both seams.
- [x] The generated floor and the existing terrain rules pass their headless checks.
- [x] Generation cost and representative spawn timings are recorded for step 31.
