# Step 46 · Glide liquid surfaces between Ticks

Read [shared conventions](CONVENTIONS.md) and [Bevy 0.20 notes](BEVY-0.20-NOTES.md). Index: [Phase 5](README.md#phase-5--fluid-visuals-and-viscosity).

**Prerequisites**: none. This step adds what steps 47, 48 and 51 build on:

- the previous snapshot of each Chunk in `WorldView`,
- the game's first custom shader, and
- the `FluidEffects` console variables.

It follows [ADR 0007](../adr/0007-fluid-visuals-from-cell-snapshots.md).

## Goal

Liquid surfaces glide from the height they had one Tick ago to their new height over one Tick's real time (0.2 s at the default rate), instead of jumping. Every edge of every liquid face moves the same way, so step faces and sides follow their surfaces. Where a liquid Cell is new, its surface rises from the floor of its Cell. A Cell that has emptied vanishes at once, as today.

Magma, which is opaque, glides too, and its depth and shadow passes move with it. The console variable `glide` (1 by default) turns gliding off for A/B checks. Physics are unchanged: swimming reads `liquid_fill` on the latest snapshot.

## Starting point

- [src/world/view.rs](../../src/world/view.rs):
  - `WorldView` holds one `Arc<[Cell]>` per Chunk.
  - `insert` replaces a Chunk and records it in `changed`. `remove` drops it.
  - It keeps no history.
- [src/sim_bridge.rs](../../src/sim_bridge.rs):
  - `SimThread::tick` sends every changed Chunk (`send_changed_chunks`), then one `SimUpdate::Report` for the Tick.
  - Edits between Ticks call `send_changed_chunks(Some(pos))` without a Report.
  - `receive_updates` applies them in order. `SimReport::target_rate` is the Ticks per second the simulation is aiming for. The console's `rate` changes it.
- [src/render/mod.rs](../../src/render/mod.rs):
  - `set_up_chunk_meshes` builds four shared `StandardMaterial`s (`solid`, `liquid`, `gas`, `magma`) into `ChunkMeshes::materials`.
  - `start_meshing` gathers a `ChunkNeighbourhood` and calls `mesh_fluids(&neighbourhood, &looks)` on the async compute pool.
  - `finish_meshing` spawns or updates one entity per `ChunkLayer` with the shared material handle.
- [src/render/fluids.rs](../../src/render/fluids.rs):
  - `Around::mesh_liquid` computes `height` from `surface(pos)`, which reads `liquid_fill` through the neighbourhood.
  - `push_face(geometry, facing, low, high, color)` writes positions, normals, colours, and atlas UVs from `LiquidTile::uv`.
- [src/render/mesher.rs](../../src/render/mesher.rs):
  - `ChunkNeighbourhood::{gather, cells, cell}`.
  - `ChunkGeometry { positions, normals, colors, indices, uvs }` and `into_mesh`.
- Console:
  - [src/debug_panel/console.rs](../../src/debug_panel/console.rs) has `COMMANDS`, `VARIABLES: [&str; 5]`, `Command` and `parse`. `gravity` is the model of a game-side variable.
  - [src/debug_panel.rs](../../src/debug_panel.rs) `run` handles `Command::Gravity` directly.
- Bevy references:
  - In `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/bevy-0.20.1/examples/`: `shader/extended_material.rs`, `shader/animate_shader.rs` (`globals.time`) and `shader_advanced/custom_vertex_attribute.rs`.
  - Their `.wesl` sources are not in the crate. Read them from the Bevy repository at tag `v0.20.1`, under `assets/shaders/`.
  - `globals.time` is `Time::elapsed_secs_wrapped()` (`bevy_render-0.20.1/src/globals.rs`).

Files to create: `src/render/liquid_material.rs`, `assets/shaders/liquid.wesl`.

Files to modify: `src/world/view.rs`, `src/sim_bridge.rs`, `src/render/mod.rs`, `src/render/fluids.rs`, `src/render/mesher.rs`, `src/render/test_support.rs`, `src/debug_panel/console.rs`, `src/debug_panel.rs`, `docs/plans/BEVY-0.20-NOTES.md`.

## Design

1. **Previous snapshots** (`view.rs`). `insert` keeps the Cells it replaces. The renderer may use them only while they are one Tick old:

   ```rust
   /// The Cells of the Chunk at `pos` one Tick before [`chunk`](Self::chunk): the snapshot it
   /// replaced, if that happened since the Tick before last; otherwise the same as now.
   pub fn previous_chunk(&self, pos: ChunkPos) -> Option<&Arc<[Cell]>> { … }

   /// Records that the simulation finished a Tick: snapshots replaced before the previous
   /// Tick no longer count as previous.
   pub(crate) fn finish_tick(&mut self) { … }
   ```

   Store `previous: HashMap<ChunkPos, (Arc<[Cell]>, u64)>`, stamped with a count of `finish_tick` calls (`ticks`). `previous_chunk` returns the stored snapshot only if `stamp + 1 >= ticks`, and the current one otherwise.
   - A Chunk updated during Tick N is stamped N − 1 and stays valid until the report of Tick N + 1.
   - A Chunk that only a neighbour's change sends back to meshing therefore glides nowhere.
   - `remove` drops its entry.

   In `receive_updates`, call `view.finish_tick()` on `SimUpdate::Report`.

2. **Previous heights** (`fluids.rs`). `mesh_fluids(now, before, looks)` takes a second neighbourhood, gathered with `view.previous_chunk`, or the current Chunk where there is none. Every liquid vertex also gets the height it had one Tick ago, worked out by the same rules from `before`:
   - A surface counts as 0 (the Cell's floor) where `before` held no liquid of this Element at that position.
   - The Cell's floor and roof (0 and 1) never move.

   Change `push_face` to take both edges, now and before:

   ```rust
   /// The face `facing` of the box filling this Cell from `low` to `high` up its height now,
   /// and from `low_before` to `high_before` a Tick ago.
   fn push_face(&self, geometry: &mut ChunkGeometry, facing: Facing,
                [low, high]: [f32; 2], [low_before, high_before]: [f32; 2], color: [f32; 4])
   ```

   A step face toward the same liquid is emitted if it shows either now or a Tick ago. In the snapshot where it doesn't show, because the Cell's surface stood at or below its neighbour's, both of its edges sit at this Cell's own surface, so the face opens from a line or closes into one. Without that, two neighbouring surfaces that cross during a glide leave a gap.

   `ChunkGeometry` gains `pub previous_y: Vec<f32>`, which solid meshes leave empty. `into_mesh` inserts it as the new attribute when it isn't empty.

3. **The material** (`src/render/liquid_material.rs`, new). Extend `StandardMaterial`, so the PBR lighting and the atlas sampling stay as they are:

   ```rust
   pub const ATTRIBUTE_PREVIOUS_Y: MeshVertexAttribute =
       MeshVertexAttribute::new("Liquid_PreviousY", 988_540_917, VertexFormat::Float32);

   pub type LiquidMaterial = ExtendedMaterial<StandardMaterial, LiquidSurface>;

   #[derive(Asset, AsBindGroup, TypePath, Clone, Debug, Default)]
   pub struct LiquidSurface {
       /// x: `Time::elapsed_secs_wrapped` when this Chunk's mesh was put in place; y: seconds to
       /// glide over, 0 for none.
       #[uniform(100)]
       pub glide: Vec4,
   }

   impl MaterialExtension for LiquidSurface {
       fn vertex_shader() -> ShaderRef { "shaders/liquid.wesl".into() }
       // Magma is opaque: its depth prepass and shadow pass must glide with it.
       fn prepass_vertex_shader() -> ShaderRef { "shaders/liquid.wesl".into() }
       fn specialize(…) -> Result<(), SpecializedMeshPipelineError> {
           // Add ATTRIBUTE_PREVIOUS_Y to the vertex buffer layout at a free shader location,
           // as shader_advanced/custom_vertex_attribute.rs does.
       }
   }
   ```

   `assets/shaders/liquid.wesl` copies `bevy_pbr`'s standard mesh vertex entry point for the forward pass and the prepass. Before transforming to world space, it changes only y:

   ```wgsl
   let progress = select(1.0, clamp((globals.time - glide.x) / glide.y, 0.0, 1.0), glide.y > 0.0);
   local_position.y = mix(vertex.previous_y, vertex.position.y, progress);
   ```

   If `globals.time` wraps past `glide.x` mid-glide, `progress` clamps to 0 for one frame at most once an hour. Accept that.

4. **One material per drawn Chunk** (`render/mod.rs`). The Liquid and Magma layers use `MeshMaterial3d<LiquidMaterial>`. `ChunkMeshes` keeps the two base materials as templates. `finish_meshing` gives each Chunk's Liquid and Magma entity its own `LiquidMaterial` handle, cloned from the template. On every new mesh it sets that handle's `glide` to `(time.elapsed_secs_wrapped(), glide_seconds, 0, 0)`.
   - `glide_seconds` is `1 / report.target_rate`, clamped to 0.05–1.0, or 0 while `FluidEffects::glide` is off.
   - Register `MaterialPlugin::<LiquidMaterial>`.
   - Solid and Gas keep their shared `StandardMaterial`s.

5. **Console variable** (`console.rs`, `debug_panel.rs`, `render/mod.rs`). Add a game-side resource, which later steps extend with one field each:

   ```rust
   /// Which fluid effects are drawn, for A/B checks from the console. All on by default.
   #[derive(Resource, Clone, Copy, Debug, PartialEq)]
   pub struct FluidEffects { pub glide: bool }
   ```

   - `glide` joins `VARIABLES` and `COMMANDS` (`glide [0|1]`, "Whether liquid surfaces glide between Ticks").
   - `parse` returns a new `Command::Fluid(FluidControl::Glide(Option<bool>))`. It accepts `0`, `1`, `off` and `on`, and replies with the current value.
   - `run` sets the resource the way it handles `Command::Gravity`.

6. **Notes.** Add a "Found in step 46" section to `BEVY-0.20-NOTES.md` covering whatever the extended-material vertex override, the custom attribute and the WESL imports turned out to need.

## Tests

Run `cargo test -p blocks_not_included --lib`, then `cargo test --workspace`.

`src/world/view.rs` (unit tests on `WorldView`):

1. **`a_replaced_chunk_shows_its_previous_cells_until_a_tick_passes_without_change`**:
   - Insert A, then B (both before a Report): `previous_chunk` is A.
   - `finish_tick()`: still A.
   - `finish_tick()` again: B, the current one.
2. **`a_chunk_inserted_once_has_itself_as_previous`**: after one insert, `previous_chunk` is the same `Arc` (`Arc::ptr_eq`).
3. **`a_removed_chunk_has_no_previous`**.

`src/render/fluids.rs`, through `mesh_fluids(now, before, looks)`. Add a `previous_ys(geometry)` helper to `test_support.rs` that pairs each quad's corners with their `previous_y`.

4. **`a_rising_surface_records_its_height_a_tick_ago`**:
   - Setup: Water at the origin Cell with 250,000 g before and 500,000 g now (Capacity 1,000,000).
   - Expected: the top face's corners sit at y = 0.5 with `previous_y` = 0.25. The side faces' top corners match, and their bottom corners stay at 0 both times.
5. **`a_new_liquid_cell_rises_from_its_floor`**:
   - Setup: Vacuum before and 500,000 g of Water now.
   - Expected: top corners at 0.5 now and 0.0 before.
6. **`step_faces_glide_with_both_surfaces_even_when_they_cross`**:
   - Setup: two Water Cells side by side. A goes from 0.2 to 0.6 of Capacity and B from 0.8 to 0.4.
   - Expected: A's face toward B shows from 0.4 to 0.6 now, and before it is collapsed at A's old surface (both edges at 0.2).
   - Expected: B's face toward A, which doesn't show now, is still emitted. Now it is collapsed at 0.4, and before it ran from 0.2 to 0.8.
7. **`with_no_previous_snapshot_nothing_moves`**:
   - Setup: `before` gathered from the same Chunks as `now`.
   - Expected: every `previous_y` equals its position's y.
8. **Existing tests** pass after passing the same neighbourhood as `before`.

`src/debug_panel/console.rs`:

9. **`glide_reads_and_sets_0_or_1`**:
   - Expected: `glide` → `Fluid(Glide(None))`, `glide 0` → `Some(false)` and `set glide on` → `Some(true)`.
   - Expected: `glide 2` is an error naming "glide takes 0 or 1".

## Done when

- [ ] Tests 1–9 pass, and `cargo test --workspace` and `cargo clippy --workspace --all-targets` are clean.
- [ ] **In game** (Sandbox, `cargo run`):
  - Place 1,000 kg of Water on flat ground and watch it spread. The surface heights slide smoothly, with no visible 5 Hz stepping.
  - Type `glide 0` in the console. The stepping returns. `glide 1` brings gliding back.
- [ ] **In game**:
  - Place Magma beside a wall in sunlight and watch it settle. Its top and its shadow move together, with no flicker or gap between Magma and its shadow.
  - Pool edges and step faces look as before once at rest.
- [ ] **In game**: at `rate 1`, a surface glides over about 1 s.
- [ ] The README row for step 46 reads **done**.
