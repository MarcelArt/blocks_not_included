# Step 51 · Show gas moving between Cells

Read [shared conventions](CONVENTIONS.md) and [Bevy 0.20 notes](BEVY-0.20-NOTES.md). Index: [Phase 5](README.md#phase-5--fluid-visuals-and-viscosity).

**Prerequisites**:

- Step 46: `WorldView::previous_chunk`, and the glide timing that liquids use.
- Step 50: cloud volumes, `cloud_texels` and `CloudMaterial`.

It follows [ADR 0007](../adr/0007-fluid-visuals-from-cell-snapshots.md): motion is inferred from snapshots, and the simulation exports no flows.

## Goal

When gas Mass moves from one Cell to another, the player sees it move:

1. **Blend.** Each cloud volume holds two snapshots, the Tick before and now. Its density and colour blend from one to the other over one Tick's real time, using the same glide start and duration as step 46's liquids. A puff drains out of one Cell and fills its neighbour instead of popping.
2. **Drift.** The billow noise drifts from fuller Cells toward emptier ones, because gas in this simulation flows down the Mass gradient (`crates/sim/src/gas.rs`, evening out).
   - **Speed.** It grows with how steep the difference is, up to 1.5 m/s.
   - **Still gas.** Level gas doesn't drift. It only churns as in step 50.
   - **Walls.** Gas next to a wall never drifts into it.

The console variable `glide` (step 46) also turns the blend off. Drift has no switch of its own: `clouds 0` removes it along with the clouds.

## Starting point

- [src/world/view.rs](../../src/world/view.rs) (step 46): `previous_chunk(pos)` returns the snapshot one Tick old, or the current one if the Chunk didn't change in the last Tick.
- [src/render/clouds.rs](../../src/render/clouds.rs) (step 50):
  - `cloud_texels(neighbourhood, looks, hidden)` builds one 34³ RGBA8 texture.
  - The `CloudVolumes` build tasks and `CloudMaterial { density, params }`.
  - `billows(p, t)` in `assets/shaders/clouds.wesl`.
- [src/render/mod.rs](../../src/render/mod.rs) (step 46): how `finish_meshing` sets each liquid material's glide to `(time.elapsed_secs_wrapped(), glide_seconds)`. `glide_seconds` comes from `SimReport::target_rate` and `FluidEffects::glide`.
- Gas flow rule: [crates/sim/src/gas.rs](../../crates/sim/src/gas.rs) moves a fraction of the Mass difference across each open face. A Vacuum neighbour counts as 0 g. Solids and liquids take no gas.

Files to modify: `src/render/clouds.rs`, `assets/shaders/clouds.wesl`, `src/render/mod.rs` (only to share the glide-duration helper).

## Design

1. **Two snapshots per volume** (`clouds.rs`). The build task gathers the neighbourhood twice: once through `view.chunk` and once through `view.previous_chunk`. It calls `cloud_texels` on each, with the same `hidden`.
   - If either snapshot has visible gas, the volume exists. A missing side is all transparent texels.
   - If both snapshots are the same `Arc`s, the build reuses one texel buffer for both, so a still Chunk costs nothing extra.

2. **Drift field** (`clouds.rs`, pure):

   ```rust
   /// Which way, and how fast in m/s, visible gas drifts in each texel: down the gradient of
   /// pressure, the Cell's Mass in atmospheres (Mass / (Density × 1 m³)), with Vacuum at 0 and
   /// no flow into or out of solids and liquids. RGBA8 like the density texels, each axis mapped
   /// from −1.5..1.5 m/s to 0..255, A unused.
   pub fn drift_texels(neighbourhood: &ChunkNeighbourhood, looks: &CloudLooks,
                       hidden: Option<ElementId>) -> Vec<u8>
   ```

   **Decided while implementing (2026-12-12): pressure is grams.** CONTEXT.md makes a gas's Mass its pressure, and the simulation pushes one gas into another by grams, so a settled boundary between two gases holds equal grams either side. Each neighbour's Mass is therefore read in atmospheres of the drifting Cell's own gas: its grams ÷ (that gas's Density × 1 m³). For one gas and Vacuum this is the reading above. Reading each Cell in its own gas's atmospheres would make Steam at 1430 g (2.4 atm) beside Oxygen at 1430 g (1 atm) stream into it forever. The test `gas_drifts_into_another_gas_by_the_grams_either_side` pins this.

   For each gas Cell, along each axis:
   - **Central difference.** The drift is `(p(−1) − p(+1)) / 2`, with `p` the pressure.
   - **Walls.** A solid or liquid neighbour takes the Cell's own pressure, so no drift points into it.
   - **Unloaded neighbours.** An unknown neighbour also takes the Cell's own pressure.
   - **Speed.** Scale by 3 m/s per atmosphere of difference, and clamp the vector's length to 1.5 m/s.
   - **Empty Cells.** Non-gas and hidden Cells get zero drift.

   Build it from the current snapshot only.

3. **Material** (`clouds.rs`). `CloudMaterial` gains two 3D textures and a glide uniform:

   ```rust
   #[texture(3, dimension = "3d")]
   #[sampler(4)]
   pub previous: Handle<Image>,
   #[texture(5, dimension = "3d")]
   #[sampler(6)]
   pub drift: Handle<Image>,
   /// x: glide start (`Time::elapsed_secs_wrapped`), y: glide seconds, 0 for none.
   #[uniform(7)]
   pub glide: Vec4,
   ```

   When a volume's new textures go in place, `glide = (now, glide_seconds, 0, 0)`. Factor `glide_seconds` out of `render/mod.rs` so liquids and clouds share it. The drift texture uses a linear sampler, like the density one.

4. **Shader** (`clouds.wesl`). In the march:
   - **Blend.** Sample both density textures and `mix` them by the glide progress, computed as in `liquid.wesl`. Blend the cube-rooted alpha, then cube it, so opacity eases rather than jumps.
   - **Flow-map drift.** Use two phases half a period apart (period T = 2 s). This keeps the noise from stretching endlessly where drift varies.

     ```wgsl
     let v = (textureSample(drift, drift_sampler, uvw).xyz * 2.0 - 1.0) * 1.5; // m/s
     let phase_a = fract(globals.time / T);
     let phase_b = fract(globals.time / T + 0.5);
     let weight = abs(phase_a * 2.0 - 1.0);  // 1 when phase_a's offset resets, so hide it
     let n = mix(billows(p - v * phase_a * T, globals.time),
                 billows(p - v * phase_b * T, globals.time), weight);
     ```

     Where `v` is zero, both phases sample the same point, so level gas only churns.

## Tests

Run `cargo test -p blocks_not_included --lib render::clouds`, then `cargo test --workspace`. Decode drift with the inverse of the byte mapping and a tolerance of 0.02 m/s, which is one byte step: 3 m/s ÷ 255 ≈ 0.012 m/s.

1. **`gas_drifts_from_a_fuller_cell_toward_an_emptier_one`**:
   - Setup: a row of Steam along x at 2, 1 and 0 atmospheres (Vacuum at the end), each with Steam above and below so y is level.
   - Expected: the middle Cell drifts +x at (2 − 0) ÷ 2 × 3 m/s = 3 m/s, clamped to 1.5 m/s.
   - Expected: its y and z drift are 0.
2. **`level_gas_does_not_drift`**: a 3 × 3 × 3 block of Oxygen at one atmosphere gives zero drift at its centre.
3. **`gas_beside_a_wall_never_drifts_into_it`**:
   - Setup: Steam at 1 atm with Granite at −x and Vacuum at +x.
   - Expected: the wall takes the Cell's own pressure, 1 atm, so the drift is (1 − 0) ÷ 2 × 3 = 1.5 m/s toward +x, away from the wall.
   - Expected: with Granite at −x and Steam at 1 atm at +x, the drift is 0, never toward the wall.
4. **`hidden_and_non_gas_cells_have_no_drift`**.
5. **`a_still_chunk_builds_one_texture_for_both_snapshots`**: when `previous_chunk` returns the current `Arc` for the Chunk and all its neighbours, the build's two texel buffers are equal, and the task reports that it reused one.
6. **`a_new_puff_blends_in_from_transparent`**:
   - Setup: Steam in a Cell that held Vacuum a Tick ago.
   - Expected: its previous texel is transparent and its current one isn't.

## Done when

- [ ] Tests 1–6 pass, and `cargo test --workspace` and `cargo clippy --workspace --all-targets` are clean.
- [ ] **In game**:
  - Open a Steam-filled cave onto a Vacuum pocket, by digging through in Sandbox.
  - The cloud visibly streams through the opening toward the empty side, and its billows run in the direction of flow.
  - Density changes slide smoothly between Ticks, with no 5 Hz popping.
- [ ] **In game**:
  - A still CO₂ pocket only churns in place, with no drift.
  - `glide 0` brings back stepped density changes, and `glide 1` restores the blend.
- [ ] **Report**: mean frame time with the streaming cloud in view, compared with step 50's figure.
- [ ] The README row for step 51 reads **done**.
