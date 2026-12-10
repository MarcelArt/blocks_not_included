# Step 48 · Slope liquid surfaces

Read [shared conventions](CONVENTIONS.md) and [Bevy 0.20 notes](BEVY-0.20-NOTES.md). Index: [Phase 5](README.md#phase-5--fluid-visuals-and-viscosity).

**Prerequisites**:

- Step 46: previous heights, `LiquidMaterial` and `FluidEffects`.
- Step 47: Falling Cells are rain, so slopes ignore them.

## Goal

Liquid surfaces stop looking like stair-steps.

- **Top face.** Each liquid Cell's top is a fan of four triangles. Its centre stands at the Cell's own surface. Each corner stands at the mean surface of the Cells meeting at that corner in the same layer, as follows:
  - A resting Cell of the same liquid counts its surface.
  - A solid Cell doesn't count.
  - Anything else counts as 0: Vacuum, gas, another liquid, or rain.
- **Shapes this gives.** Neighbouring Cells blend into ramps. A level pool stays flat. A pool's surface meets a wall level. A thin sheet tapers to the ground at its rim. A lone half-full Cell becomes a low mound.
- **Sides.** Each side follows its two top corners.
- **Gliding.** Everything glides as in step 46, with corner heights a Tick ago worked out the same way from the previous snapshot.
- **Texture drift.** On a slope, the top texture drifts downhill, faster on steeper slopes and up to 0.6 m/s. On a level pool it stays still.
- **Physics.** Swimming is unchanged: it still reads `liquid_fill` per Cell.
- **Console.** The console variable `slopes` (1 by default) switches back to flat tops.

## Starting point

- [src/render/fluids.rs](../../src/render/fluids.rs), after steps 46–47:
  - `Around::mesh_liquid` emits the top face as one quad at `surface(pos)`.
  - It emits a side for each of `Facing::AROUND`, from `low` (0, or a same-liquid neighbour's surface) up to the Cell's height. A face is emitted if it shows now or a Tick ago.
  - `push_face` writes 4 vertices and 6 indices per quad, with `previous_y` per vertex and atlas UVs from `LiquidTile::uv`.
- Atlas: [assets/textures/liquids.png](../../assets/textures/liquids.png) is 16 × 80.
  - `LiquidTile::uv(u, v)` maps Water to rows 0–1 and Magma to rows 2–3. Each artwork row is followed by its wrap copy. Flat colour is at row 4.5.
  - Top faces use `u = x` (repeating along u) and `v = z − cell_z` (0–1 within the Cell).
- [src/render/test_support.rs](../../src/render/test_support.rs): `quads_of` assumes quads (4 vertices, 6 indices).
- [src/render/liquid_material.rs](../../src/render/liquid_material.rs) and [assets/shaders/liquid.wesl](../../assets/shaders/liquid.wesl): a vertex override only, so far.

Files to modify: `src/render/fluids.rs`, `src/render/liquid_material.rs`, `assets/shaders/liquid.wesl`, `src/render/test_support.rs`, `src/debug_panel/console.rs`, `src/debug_panel.rs`, `src/render/mod.rs`.

## Design

1. **Corner heights** (`fluids.rs`). One function serves both snapshots:

   ```rust
   /// How high the liquid surface stands at the top corner of `pos` toward `(dx, dz)` (each ±1),
   /// within its layer, from 0 to 1: the mean over the four Cells meeting at that corner. A
   /// resting Cell of the same liquid counts its surface. A solid Cell doesn't count. Anything
   /// else counts 0. With only solids around it, the corner stands at the Cell's own surface.
   fn corner_height(&self, cells: &ChunkNeighbourhood, pos: [i32; 3], dx: i32, dz: i32) -> f32
   ```

   The four Cells are `pos`, `pos + (dx, 0, 0)`, `pos + (0, 0, dz)` and `pos + (dx, 0, dz)`. "Its surface" is the renderer's surface from step 47, so a resting Cell under the same resting liquid counts as 1. All four are at most one Cell outside the Chunk, so `ChunkNeighbourhood::cell` reaches them.

   Two Cells that share an edge compute identical heights at its two corners, so their surfaces meet with no gap.

2. **Top face** (`mesh_liquid`). Emit five vertices: the centre at `(x + 0.5, y + surface, z + 0.5)` and the four corners, each with `previous_y` from the same function on `before`. Emit four triangles (12 indices), wound counter-clockwise from above. Each triangle's normal is its own face normal (flat-shaded, like the blocky solids). The top face is still left out where step 13 left it out:
   - under the same resting liquid, and
   - a full Cell under a solid, whose four corners all stand at 1.

3. **Side faces** follow their top edge:
   - **Top corners.** The side's two upper corners are the top's corners on that side, or 1 when the Cell has no top face because the same resting liquid lies above.
   - **Bottom corners.** The lower corners are at 0. Against a resting Cell of the same liquid, they are that neighbour's top edge on the shared side (the same corner heights).
   - **When to emit.** A side is emitted if either upper corner stands above its lower corner, now or a Tick ago, as in step 46. Two resting neighbours with top faces now share their edge, so no side shows between them.
   - **Shape.** A side is a planar quad whose top edge may slope.

4. **Downhill drift** (`fluids.rs`, `liquid_material.rs`, `liquid.wesl`). From a top face's four corners `c[dx][dz]`, the surface's slope in metres per metre is:

   ```rust
   let grad_x = ((c[1][0] + c[1][1]) - (c[0][0] + c[0][1])) / 2.0;
   let grad_z = ((c[0][1] + c[1][1]) - (c[0][0] + c[1][0])) / 2.0;
   // Downhill, faster on steeper slopes: 2 m/s per unit of slope, at most 0.6 m/s.
   let drift = (-Vec2::new(grad_x, grad_z) * 2.0).clamp_length_max(0.6);
   ```

   Write `drift` into `Mesh::ATTRIBUTE_UV_1` on the top face's vertices, and zero on sides. That turns on the `VERTEX_UVS_B` shader def. Add a fragment override to `LiquidSurface` that shifts the UV before the standard PBR input is built:

   ```wgsl
   var shifted = in;
   // u repeats in the sampler; v wraps within this tile's artwork row (rows 0–1 Water, 2–3 Magma).
   let row = in.uv.y * 5.0;
   let base = floor(row / 2.0) * 2.0;
   let v = fract(row - base + in.uv_b.y * globals.time);
   shifted.uv = vec2(in.uv.x + in.uv_b.x * globals.time, (base + v) / 5.0);
   var pbr_input = pbr_input_from_standard_material(shifted, is_front);
   ```

   The flat-colour tile (row 4.5) is a single colour, so drift doesn't change it. Drift doesn't glide: it uses the latest slope.

5. **Console variable `slopes`** (0 or 1). With it off, `corner_height` returns the Cell's own surface, so every top is flat and has no drift. Changing it marks every Chunk stale.

## Tests

Run `cargo test -p blocks_not_included --lib render::fluids`, then `cargo test --workspace`.

Add a `triangles_of(geometry)` helper to `test_support.rs` that returns each triangle's three positions, its normal and its winding, and checks counter-clockwise winding seen from outside. Do this like `quads_of`.

`src/render/fluids.rs`, through `mesh_fluids`:

1. **`a_lone_half_full_cell_is_a_mound`**:
   - Setup: 500,000 g of Water on Granite, with Vacuum all round.
   - Expected: the centre is at y + 0.5 and each corner at y + 0.125, which is (0.5 + 0 + 0 + 0) ÷ 4.
2. **`a_level_pool_is_flat_against_walls_and_inside`**:
   - Setup: a 3 × 3 pool at 0.6 inside Granite walls.
   - Expected: every corner and centre is at 0.6. The walls don't count, so the edge corners are the mean of the pool Cells around them.
3. **`neighbouring_surfaces_meet_at_shared_corners`**:
   - Setup: two Cells side by side on Granite, at 0.8 and 0.4, with Vacuum around them.
   - Expected: both have their shared-edge corners at (0.8 + 0.4 + 0 + 0) ÷ 4 = 0.3, and no side face shows between them.
4. **`a_corner_beside_rain_counts_it_as_empty`**: a resting Cell's corner toward a Falling Cell of the same liquid counts that Cell as 0.
5. **`a_side_follows_its_sloped_top_edge`**: the lone mound's +x side runs from 0 to 0.125 at both upper corners.
6. **`corners_glide_from_heights_worked_out_a_tick_ago`**:
   - Setup: the lone Cell went from 250,000 g to 500,000 g.
   - Expected: its corners' `previous_y` are 0.0625 (0.25 ÷ 4) and the centre's is 0.25.
7. **`drift_points_downhill_and_is_zero_on_a_level_pool`**:
   - Setup: a channel one Cell wide between Granite walls along z, holding Water at 0.9, 0.6 and 0.3 of Capacity at x = 0, 1 and 2, closed by walls at x = −1 and x = 3.
   - Expected: the middle Cell's −x corners are at (0.9 + 0.6) ÷ 2 = 0.75, since the walls don't count, and its +x corners at (0.6 + 0.3) ÷ 2 = 0.45.
   - Expected: grad_x = (0.9 − 1.5) ÷ 2 = −0.3, so its drift is (+0.6, 0), which is 2 × 0.3 at the 0.6 m/s cap.
   - Expected: test 2's pool has drift (0, 0).
8. **`with_slopes_off_tops_are_flat_quads`**: every step 46–47 test passes unchanged with `slopes` off.
9. **Winding**: every triangle passes `triangles_of`'s winding check.

## Done when

- [ ] Tests 1–9 pass, and `cargo test --workspace` and `cargo clippy --workspace --all-targets` are clean.
- [ ] **In game** (Sandbox):
  - Place 1,000 kg of Water on uneven ground. While it spreads, its surface looks like a smooth, gently sloping sheet that thins toward its rim, with no stair-steps between Cells.
  - Once level, the pool is flat and its texture still.
  - While the Water runs downhill, its texture visibly drifts in that direction.
- [ ] **In game**: a single placed half Cell of Water reads as a small mound. Walking into the pool and swimming behave exactly as before, including the step 21 pool exit.
- [ ] **In game**: `slopes 0` brings back flat tops and `slopes 1` restores the slopes.
- [ ] The README row for step 48 reads **done**.
