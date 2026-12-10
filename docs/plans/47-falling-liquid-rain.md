# Step 47 · Draw Falling liquid as rain

Read [shared conventions](CONVENTIONS.md) and [Bevy 0.20 notes](BEVY-0.20-NOTES.md). Index: [Phase 5](README.md#phase-5--fluid-visuals-and-viscosity).

**Prerequisites**: step 46, for the custom-shader setup, `FluidEffects`, and the two-snapshot meshing. The term **Falling** is defined in [CONTEXT.md](../../CONTEXT.md). The rule comes from `crates/sim`, as [ADR 0007](../adr/0007-fluid-visuals-from-cell-snapshots.md) requires.

## Goal

A liquid Cell that is Falling is no longer drawn as a box. It shows as rain: two vertical streak quads that face the camera, with a white streak texture that scrolls down at 8 m/s, tinted by the liquid's colour.

- **Density with Mass.** How dense and opaque the streaks look follows Mass ÷ Capacity, across four density bands, so a trickle shows a few drops and a full Cell a dense sheet.
- **Magma.** Magma rain glows, using the same emissive treatment as Magma's surface.
- **Resting neighbours.** A resting liquid Cell beside or below a Falling one now shows the face it used to hide against it.
- **Console.** The console variable `rain` (1 by default) switches back to boxes for A/B checks.

The step ends with rain. Swirls come in step 49.

## Starting point

- [crates/sim/src/liquid.rs](../../crates/sim/src/liquid.rs):
  - `can_fall(cells, elements, pos)` is `room_for(cell, below) > 0 || sinks_through(cell, below)`.
  - `room_for` gives a full Cell's worth for Vacuum, the rest of Capacity for a part-full Cell of the same liquid, and nothing otherwise.
  - `sinks_through` holds above any gas and above a different, less dense liquid.
  - These are private. [crates/sim/src/lib.rs](../../crates/sim/src/lib.rs) re-exports the public API.
- [src/render/fluids.rs](../../src/render/fluids.rs):
  - `FluidLooks::new(elements)` builds a `Look` per Element.
  - `mesh_fluids(now, before, looks)` (after step 46) emits boxes into `FluidGeometry { liquid, gas, magma }`.
  - `Around::is_same` decides which faces are hidden. `surface` treats "the same liquid above" as full height.
- [src/render/mod.rs](../../src/render/mod.rs): `ChunkLayer` (`Solid`, `Liquid`, `Gas`, `Magma`), `LayerMeshes = [Option<Mesh>; 4]`, and `set_up_chunk_meshes`, whose Magma material uses `emissive: LinearRgba::rgb(4.0, 0.65, 0.025)`.
- [src/render/liquid_material.rs](../../src/render/liquid_material.rs) (from step 46): `LiquidMaterial` and the vertex override pattern.
- Physics: [src/world/liquid.rs](../../src/world/liquid.rs) `liquid_fill(mass, capacity, same_liquid_above)` stays as it is for swimming. Only the renderer's notion of "the same liquid above" changes.

Files to create: `src/render/rain.rs`, `assets/shaders/rain.wesl`, `assets/textures/rain.png`, `art/fluids/rain.aseprite`.

Files to modify: `crates/sim/src/liquid.rs`, `crates/sim/src/lib.rs`, `crates/sim/tests/liquid.rs`, `src/render/fluids.rs`, `src/render/mod.rs`, `src/render/test_support.rs`, `src/debug_panel/console.rs`, `src/debug_panel.rs`.

## Design

1. **Export the rule** (`liquid.rs`, `lib.rs`). Make it public and let the simulation use it, so the two can't drift apart:

   ```rust
   /// Whether a liquid Cell `cell` is Falling: its Mass can move into, or sink through, `below`,
   /// the Cell directly beneath it. Not for a Cell that isn't liquid.
   #[inline]
   pub fn is_falling(cell: Cell, below: Cell, elements: &ElementTable) -> bool {
       is_liquid(cell, elements) && (room_for(cell, below, elements) > 0 || sinks_through(cell, below, elements))
   }

   fn can_fall(cells: &impl Cells, elements: &ElementTable, pos: CellPos) -> bool {
       is_falling(cells.cell(pos), cells.cell(pos.offset(DOWN)), elements)
   }
   ```

   `lib.rs`: `pub use liquid::is_falling;`.

2. **Who is Falling in a Chunk** (`fluids.rs`). `FluidLooks` keeps a clone of the `ElementTable` and a `rain: bool` copied from `FluidEffects`.
   - A liquid Cell is drawn as rain when `rain` is on and `sim::is_falling(cell, below, elements)` holds.
   - An unknown Cell below, in a missing Chunk, counts as not Falling, so a pool's bottom at the edge of the loaded world keeps its surface.
   - For hiding faces, a Falling Cell counts as `Look::Clear`. A resting Cell beside it shows its side, and one above it shows its bottom.
   - The renderer's `surface` treats only a *resting* Cell of the same liquid above as "the same liquid above". A part-full Cell under a stream shows its real surface.
   - The same rules apply to `before` for previous heights. A Cell that was Falling a Tick ago had no surface, so its surface starts from 0.

3. **Rain geometry** (`src/render/rain.rs`, new; called from `mesh_fluids`). Each Falling Cell adds two quads. Each quad is a vertical line segment through the Cell that the vertex shader widens to face the camera:

   ```rust
   pub const ATTRIBUTE_RAIN: MeshVertexAttribute =
       MeshVertexAttribute::new("Rain_Streak", 988_540_918, VertexFormat::Float32x4);

   /// Rain for the Falling Cell at `pos`, relative to the Chunk: two streaks on axes offset by a
   /// hash of `pos` (so they don't jitter between remeshes). `fraction` is Mass / Capacity.
   pub fn push_rain(geometry: &mut ChunkGeometry, pos: [i32; 3], fraction: f32, color: [f32; 4])
   ```

   - **Positions.** Each vertex's position is a point on the streak's axis, at y or y + 1.
   - **`ATTRIBUTE_RAIN`.** Holds `(side ∈ {−1, +1}, width_m, scroll_phase_m, band)`:
     - `width_m` is 0.9 for the near streak and 0.6 for the far one.
     - `scroll_phase_m` is a hash in 0–2 m, so neighbouring columns don't scroll in step.
     - `band` is `min(3, floor(fraction × 4))`.
   - **Colour.** The liquid's colour, with alpha `LIQUID_ALPHA × (0.4 + 0.6 × fraction)` for Water-like liquids and `0.6 + 0.4 × fraction` for Magma.
   - **Layers.** Streaks go to a new `rain` geometry, or `magma_rain` for Magma.

4. **The material** (`rain.rs`, `assets/shaders/rain.wesl`). `RainMaterial = ExtendedMaterial<StandardMaterial, RainStreaks>`, with `AlphaMode::Blend`, `cull_mode: None`, `double_sided: true`, and `NotShadowCaster` on its entities. Water rain is lit, so it dims at night with everything else. Magma rain takes the Magma emissive settings. The vertex shader:

   ```wgsl
   // Turn the streak about the vertical axis to face the camera.
   let to_camera = view.world_position.xz - world_axis.xz;
   let right = normalize(vec2(-to_camera.y, to_camera.x));
   world_position = vec4(world_axis + vec3(right.x, 0.0, right.y) * rain.x * 0.5 * rain.y, 1.0);
   // 64 px tall at 32 px/m: one repeat per 2 m. Streaks scroll down at 8 m/s.
   uv = vec2((rain.w + (rain.x * 0.5 + 0.5)) / 4.0,
             (world_axis.y + globals.time * 8.0 + rain.z) / 2.0);
   normal = normalize(vec3(to_camera.x, 0.0, to_camera.y));
   ```

   `v` is linear in y, so it interpolates correctly. The texture sampler uses nearest filtering, `ClampToEdge` on u (the four bands sit side by side) and `Repeat` on v.

5. **Layers** (`render/mod.rs`). Add `ChunkLayer::Rain` and `ChunkLayer::MagmaRain`. `LayerMeshes` grows to six. Register `MaterialPlugin::<RainMaterial>`, which shares one material per layer across all Chunks (rain has no per-Chunk state).
   - Use `world_axis.y` in world space, not Chunk space, so stacked Falling Cells scroll as one continuous stream across Chunk borders.
   - On a wrapped Planet, `drawn_at` already places each Chunk. The scroll depends only on y, so the seam doesn't matter.

6. **Art** (`assets/textures/rain.png`, 128 × 64). Invoke the `aseprite:studio` skill with this brief:
   - Four columns of 32 × 64 px, each tiling seamlessly top to bottom, at 32 px per metre.
   - Streak density rises from column 0 (a few short drops) to column 3 (a dense sheet of long streaks).
   - White and light greys on a transparent background, with soft 1-px trailing ends, so any liquid colour can tint it.
   - Keep the source as `art/fluids/rain.aseprite`. Run the skill's review before export.

7. **Console variable `rain`** (0 or 1), as step 46 set up `glide`. Changing it rebuilds `FluidLooks` and marks every Chunk stale, as `use_element_colors` does.

## Tests

Run `cargo test -p sim --test liquid` and `cargo test -p blocks_not_included --lib render`, then `cargo test --workspace`.

`crates/sim/tests/liquid.rs` (public seam):

1. **`a_liquid_is_falling_into_vacuum_gas_lighter_liquid_or_a_part_full_cell_of_its_own`**, using a Water/Oil/Granite/Oxygen table:
   - Falling: Water over Vacuum, over Oxygen, over a lighter Oil, and over 500,000 g of Water.
   - Not Falling: Water over 1,000,000 g of Water, over a denser liquid, or over Granite.
   - Not Falling: a gas Cell over Vacuum, because `is_falling` is about liquid only.
2. **`a_falling_cell_moves_mass_down_in_the_next_tick`**:
   - Setup: a sealed column with Water at y = 3.
   - Expected: `is_falling` holds there, and after one Tick y = 2 gained Mass.
   - Expected: the same holds when y = 2 holds a part-full Cell of Water, and fails when it holds a full one.

`src/render/fluids.rs` and `src/render/rain.rs`:

3. **`a_falling_cell_draws_two_streaks_and_no_box`**:
   - Setup: Water at (4, 5, 4) over Vacuum.
   - Expected: no liquid quads. Two rain quads span y 5–6, and their `ATTRIBUTE_RAIN` sides are −1 and +1.
4. **`rain_density_band_and_opacity_follow_mass`**:
   - Fractions 0.1, 0.3, 0.6 and 1.0 give bands 0, 1, 2 and 3.
   - Expected alpha for Water at 0.1: 0.6 × (0.4 + 0.06) = 0.276.
5. **`a_resting_cell_beside_rain_shows_its_side`**:
   - Setup: a resting half-full Water Cell beside a Falling Water Cell.
   - Expected: its side toward the rain shows from 0 to 0.5, where before step 47 it hid against the same liquid.
6. **`a_part_full_cell_under_rain_shows_its_own_surface`**:
   - Setup: 300,000 g of Water on Granite, under a Falling Water Cell.
   - Expected: its top face sits at 0.3, not 1.0, while `liquid_fill(…, true)` for swimming still gives 1.0.
7. **`an_unknown_cell_below_is_not_falling`**:
   - Setup: Water in the Chunk's bottom layer with no Chunk loaded below.
   - Expected: it is drawn as a box.
8. **`magma_rain_goes_to_its_own_layer`**.
9. **`with_rain_off_falling_cells_are_boxes_again`**: every existing box test still passes with the same geometry when `rain` is off.

## Done when

- [ ] Tests 1–9 pass, and `cargo test --workspace` and `cargo clippy --workspace --all-targets` are clean.
- [ ] `assets/textures/rain.png` and `art/fluids/rain.aseprite` exist and passed the `aseprite:studio` review.
- [ ] **In game**:
  - Dig a hole under the edge of a Water pool. The water pouring down shows as blue streaking rain, not stacked boxes.
  - A thin trickle shows sparse drops, and a full pour shows a dense sheet.
  - The streaks look the same from every side.
- [ ] **In game**:
  - Pour Magma off a ledge at night. The rain glows orange.
  - The pool it lands in shows its own surface under the stream.
- [ ] **In game**: `rain 0` brings back boxes and `rain 1` restores the rain. Overlays still hide all liquid drawing.
- [ ] The README row for step 47 reads **done**.
