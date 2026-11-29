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

## Implementation and verification

- **Bounds** (`crates/sim/src/bounds.rs`). `Bounds` is either `Bounds::INFINITE`, the sandbox, or `Bounds::wrapped(chunks_x, chunks_z)`. `canonical_cell` and `canonical_chunk` wrap X and Z with Euclidean remainder and leave Y alone. `nearest(chunk, near)` gives the copy of a Chunk from half the Planet below `near` to just under half above it, so a tie goes below. `fits_active_region` rejects an Active Region wider than the Planet.
- **Storage and Focus** (`region.rs`, `simulation.rs`). `Simulation::with_bounds` takes the bounds; `with_source` keeps the endless world. The focus and the Active Region's box stay in local coordinates. `ActiveRegion` carries the bounds: `min`/`max` are local, `contains` accepts any address, and `chunks` yields canonical addresses. `get`, `set`, `apply`, `load` and `chunk_cells` canonicalize, so storage, `take_changed_chunks` and the source only ever see canonical Chunks. `set_settings` rejects an Active Region wider than the Planet. `restore` stays endless: a Planet has no save format yet.
- **Ticks.** Until step 27, `Grid::cell` reads a Cell across a seam as the sealed, insulated edge, so a Tick on a wrapped world neither crosses a seam nor panics. The prototype's clock never runs anyway: `SimStart::planet_prototype` locks it (`SimBridge::clock_locked`), the thread starts paused and ignores Resume and Step, and the debug panel shows it stopped with its buttons greyed out.
- **Fixture** (`crates/worldgen/src/prototype_planet.rs`). `PrototypePlanet` is 16 × 16 Chunks, Dirt over Granite with its top layer at y = −1 under Oxygen. Granite walkways four Cells wide run all the way round along X (z = 8–11) and Z (x = 8–11). `LANDMARKS`: an Igneous Rock corner pillar centred on the corner, a Granite gate over the X walkway straddling the X seam, a Water pond beside the Z walkway straddling the Z seam, and an Igneous Rock obelisk half a lap along. The player starts at `SPAWN`, (10, 0, 10), on the walkway crossing, facing the corner. The source wraps whatever address it is given.
- **Opening it.** `cargo run -- --planet-prototype` queues `lifecycle::OpenPlanetPrototype` at startup. It reads the rules from the assets folder and opens `WorldStart::planet_prototype` without a `CurrentWorld`, so nothing saves it and leaving closes it at once. A release build prints that the argument is ignored.
- **Streaming and drawing** (`sim_bridge.rs`, `world/view.rs`, `render`, `overlay`). Render distance is a box in local coordinates, narrowed to fit a smaller Planet. Chunks are queued nearest first by local distance and sent once by canonical address. `WorldView` is keyed canonically and finds Chunks and Cells by any address, so collision, raycasts, the readout, the tools and the meshers' neighbour lookups all wrap without changes of their own. Stale marking canonicalizes neighbours across a seam. Each Chunk and Overlay mesh is drawn at `drawn_at`, its copy nearest the focus, and is placed again whenever the focus moves. Only Chunks about half the Planet away change copy, and render distance never reaches them.
- **Readout.** On a wrapped Planet, both the Target and At head show a *Canonical X/Z* row beside the local Cell.

Tests:

- `crates/sim/tests/wrap.rs` (11): −1 → 511, 512 → 0, both at a corner, several laps, Y unchanged; Chunk addresses agree with their Cells'; endless addresses stay put; nearest copies, including the half-Planet tie; an Active Region across the corner holds 32 unique canonical Chunks and contains both addresses; moving the focus diagonally across the corner and back generates each of the 60 swept Chunks once; a full lap leaves the region one lap along and returns to the same stored Chunk; Place, ShiftTemperature and Dig through three addresses of one Cell and at the corner; `load` by three addresses loads once; an over-wide Active Region is rejected; and a Tick leaves the seam sealed with Mass conserved.
- `crates/worldgen/tests/prototype_planet.rs` (7): the bounds; both walkways all the way round with open air above; each landmark's shape, Element and listed Cell; the spawn; every address of a Chunk gives the same Cells; every Cell is full and past no Phase Transition; and missing Elements are named.
- `src/render/mod.rs` (3) and `src/readout.rs` (1): a Chunk beside the X seam is meshed against the Granite across it; `drawn_at` before and after a lap; stale Chunks are taken nearest-first across a seam; and the canonical X/Z text.
- `tests/sessions.rs` (+2): the prototype opens at the spawn facing the corner. The corner pillar's four Chunks are drawn at (0, 0), (−32, 0), (0, −32) and (−32, −32). Every mesh is canonical, appears once per layer, and lies within render distance of the player. The clock stays at Tick 0 through P, N, Resume and Step. Second test: a Granite wall Placed at canonical x = 509 reads back through local −3. Its Chunk's mesh appears at (−32, 0, 32). Walking −x across the seam keeps the body grounded at y = 0, and the wall stops it at x = −1.7. The focus stays local, (−2, 0, 41).
- `tests/lifecycle.rs` (+1): the prototype opens without a `CurrentWorld`. Save, an autosave interval of play, returning to the menu and the window's close button write nothing, and the catalog stays empty.
- Mutation checks, each reverted, turned tests red: the Grid reading across a seam as Vacuum (Mass leaked), drawing meshes at their canonical origin, marking stale neighbours by local address, and `WorldView` looking Chunks up by local address.
- `cargo test --workspace` and `cargo clippy --workspace --all-targets` pass with no warnings.

Checked in the real game with a temporary harness, since removed. It opened `--planet-prototype` in a window, moved the body, logged it every quarter second, and took screenshots.

- **X seam.** Walking −x along the X walkway from x = 8.5 through the gate, and back +x, the feet stayed at y = 0, grounded, and x ran on smoothly from 0.29 to −0.88. Canonical X went 0 → 511 and back. Looking back from x = −8, the gate and walkway are whole.
- **Z seam.** The same along the Z walkway, both ways. Canonical Z went 0 → 511 and back, and looking back shows the pond whole across the seam.
- **Corner.** Walking into the corner pillar from +x stopped the feet at x = 2.30, and from −x at −2.30: its faces at ±2, 0.3 m from the feet. From flight over the corner, from both diagonals, the pillar is one 4 × 4 column, the gate and pond are each whole, and both walkways cross unbroken. No gaps, no duplicate landmark.
- **Lap.** A Dirt wall was Placed across the X walkway at canonical x = 509, seen from local −9.5. The body then flew +x from local −40 for 528 m. Canonical X ran 511 → 0 and on round to 488, and after it the same wall stood in the gate ahead. It landed at local 488, walked on, and was stopped by the wall at x = 508.70.

## Done when

- [x] The development command opens the test Planet near the seams.
- [x] Walking, flight, collision, and Edits agree across X, Z, and their corner. (With the harness above.)
- [x] One full lap brings you back to the same placed landmark. (With the harness above.)

### Deferred

- **Saving a Planet.** `Simulation::restore` and `Checkpoint` stay endless; the phase plan defers the durable Planet format to an ADR after step 28.
- **Ticks across a seam** are step 27. Until then a seam is sealed, and the prototype's clock is locked.
- **Float precision over many laps.** The body and camera keep continuous coordinates, which lose precision far from the origin. That doesn't matter at a few laps of 512 m.
