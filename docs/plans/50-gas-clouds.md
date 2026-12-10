# Step 50 · Draw gases as clouds

Read [shared conventions](CONVENTIONS.md) and [Bevy 0.20 notes](BEVY-0.20-NOTES.md). Index: [Phase 5](README.md#phase-5--fluid-visuals-and-viscosity).

**Prerequisites**: none strictly. It uses:

- `FluidEffects` and the console plumbing from step 46. If step 46 hasn't landed, add them as that step describes.
- The `NormalLook` marker from step 49. If step 49 hasn't landed, add it as that step describes.

It follows [ADR 0007](../adr/0007-fluid-visuals-from-cell-snapshots.md).

## Goal

Every gas is drawn as a soft, procedural cloud instead of the tinted faces from step 13.

- **Opacity.**
  - `tint` now means how opaque one metre of the gas is at two atmospheres (2 × Density × 1 m³) or more.
  - Below that, opacity falls off as the square root of Mass, so thin gas is faint but a 5% wisp still shows, and dense gas is clearer.
  - Starting tints: Oxygen 0.005, Hydrogen 0.04, Carbon Dioxide 0.12 and Steam 0.25.
- **Look.**
  - Clouds have no Cell boxes.
  - Density is sampled smoothly between Cells and broken up by slowly churning 3D noise, so edges are soft and billowy.
  - They are seen correctly from inside, stop at walls and terrain, and dim with the camera's daylight.
- **Hidden gas.** The gas in the eye Cell (the camera's Cell) is never drawn. Step 52 turns it into view fog.
- **Reach.**
  - Clouds are drawn out to 64 m from the camera and fade over the last 16 m.
  - The console variables `clouds` (1 by default) and `cloud_distance` (16–192 m, 64 by default) control this.

The motion between Ticks comes in step 51.

## Starting point

- [src/render/fluids.rs](../../src/render/fluids.rs):
  - `Look::TintedGas`, `Around::mesh_gas` and `FluidGeometry::gas` draw tinted faces.
  - Tests `gas_without_a_tint_produces_no_geometry`, `a_tinted_gas_shows_faces_where_it_borders_a_different_element_that_is_not_solid` and the gas half of `liquid_tiles_follow_element_names_and_gas_keeps_its_tint` cover them.
- [src/render/mod.rs](../../src/render/mod.rs):
  - `ChunkLayer::Gas` and its unlit `gas` material.
  - `take_nearest` (stale Chunks nearest the focus), `drawn_at` and `follow_focus_round_the_planet`.
  - `ChunkMeshes` shows the meshing pattern to follow: a stale set, async tasks and an entity map.
- [src/render/mesher.rs](../../src/render/mesher.rs): `ChunkNeighbourhood::{gather, cell}` reaches one Cell past each side of the Chunk.
- [src/render/scene.rs](../../src/render/scene.rs): `follow_daylight` eases each camera's `EnvironmentMapLight::intensity` between `ENCLOSED_SKY_LIGHT_INTENSITY` and an open-sky value that follows the time of day, using `SKY_LIGHT_INTENSITY`.
- [src/player/mod.rs](../../src/player/mod.rs): `spawn_player` spawns the camera with `Camera3d::default()`.
- [crates/sim/src/element.rs](../../crates/sim/src/element.rs): `Element::tint`, whose doc says renderers draw a gas "at this opacity". `Element::full_cell_grams()` is Density × 1 m³ in grams.
- [assets/elements.ron](../../assets/elements.ron): only Steam has a tint, 0.15.
- [crates/sim/tests/elements.rs](../../crates/sim/tests/elements.rs): `steam_is_the_only_tinted_element_in_the_shipped_file`.
- [src/render/test_support.rs](../../src/render/test_support.rs): `elements()` gives Steam a tint of 0.15 and Oxygen none.
- Bevy references:
  - `examples/shader/shader_prepass.rs` (`DepthPrepass`, reading depth in a material), `examples/shader/shader_material.rs` and `examples/shader_advanced/deferred_raymarch.rs`.
  - In `bevy_pbr-0.20.1/src/render/`: `prepass_utils` and `view_transformations` (`position_ndc_to_world`).
  - Shader sources are in the Bevy repository at tag `v0.20.1`.

Files to create:

- `src/world/gas.rs`
- `src/render/eye.rs`
- `src/render/clouds.rs`
- `assets/shaders/clouds.wesl`

Files to modify:

- `src/world/mod.rs`
- `src/render/mod.rs`
- `src/render/fluids.rs`
- `src/render/scene.rs`
- `src/render/test_support.rs`
- `src/player/mod.rs`
- `src/overlay/mod.rs`
- `src/debug_panel/console.rs`
- `src/debug_panel.rs`
- `crates/sim/src/element.rs` (doc comment only)
- `assets/elements.ron`
- `crates/sim/tests/elements.rs`
- `docs/plans/BEVY-0.20-NOTES.md`

## Design

1. **Opacity rule** (`src/world/gas.rs`, new; re-exported from `world`). One rule, shared with step 52's fog:

   ```rust
   /// Two atmospheres: the Mass at which a gas Cell is drawn at its full tint.
   pub const FULL_OPACITY_ATMOSPHERES: f32 = 2.0;

   /// How opaque one metre of the gas `element` is at `mass_grams` in a Cell: its tint at two
   /// atmospheres or more, and the square root of the fraction of that below, so a thin wisp still
   /// shows. One atmosphere is Density × 1 m³.
   pub fn gas_opacity(mass_grams: u32, element: &Element) -> f32 {
       let full = FULL_OPACITY_ATMOSPHERES * element.full_cell_grams() as f32;
       element.tint * (mass_grams as f32 / full).min(1.0).sqrt()
   }
   ```

   Update `Element::tint`'s doc to say this, and that it is 0 for a gas that is never drawn. Set the four tints in `assets/elements.ron` and update its header comment.

2. **The eye's fluid** (`src/render/eye.rs`, new).

   ```rust
   /// The fluid the camera is in: the gas of its eye Cell, or a liquid when the eye is below that
   /// Cell's surface (the swimming surface, `liquid_fill`). `None` in Vacuum, in a solid, or above
   /// a liquid's surface. Updated every frame, before anything draws.
   #[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
   pub struct EyeFluid(pub Option<(ElementId, u32)>);

   pub fn eye_fluid(cell: Option<Cell>, above: Option<Cell>, height_in_cell: f32,
                    elements: &ElementTable) -> Option<(ElementId, u32)>
   ```

   A `track_eye_fluid` system reads the camera's `GlobalTransform` and looks up its Cell and the Cell above in `WorldView`. Because the view finds Cells by any address, this works across a seam. It writes `EyeFluid` only when the value changes.

3. **Texels** (`src/render/clouds.rs`, new; pure).

   ```rust
   /// The edge of a cloud texture: one Chunk and one Cell around it, so neighbouring volumes blend
   /// across their borders.
   pub const CLOUD_TEXELS: usize = CHUNK_SIZE + 2; // 34

   /// The Chunk's visible gas as RGBA8 texels, x fastest, then y, then z: texel (i, j, k) is the
   /// Cell at (i − 1, j − 1, k − 1) from the Chunk's origin. RGB is the gas's linear colour, and A
   /// is the cube root of `gas_opacity`, so faint gases keep precision. `None` if the Chunk holds
   /// no visible gas.
   pub fn cloud_texels(neighbourhood: &ChunkNeighbourhood, looks: &CloudLooks,
                       hidden: Option<ElementId>) -> Option<Vec<u8>>
   ```

   - **Transparent texels.** Vacuum, solids, liquids, a gas with tint 0, the `hidden` gas, and Cells in an unloaded neighbour are transparent (A = 0).
   - **Colour dilation.** A transparent texel takes the RGB of a visible face neighbour, if it has one, so linear filtering doesn't darken cloud edges.
   - **`CloudLooks`** is built from the `ElementTable` like `FluidLooks`: each gas's colour, tint and `full_cell_grams`.
   - **"Visible"** in `None` counts only texels inside the Chunk, not the padding.

4. **Volumes** (`clouds.rs`). A `CloudPlugin` keeps a `CloudVolumes` resource on the same plan as `ChunkMeshes`:
   - `stale` and `tasks`, built on the async compute pool, at most 8 starts a frame, nearest first, using `take_nearest`.
   - **Entities.** One entity per Chunk that has visible gas and lies within reach. Within reach means its box's nearest point is within `cloud_distance` of the camera.
   - **Marking stale.**
     - A Chunk goes stale when it or any of its 26 neighbours changes (`WorldView::changed`, because of the padding).
     - It goes stale when it comes into reach as the camera moves.
     - Every Chunk in reach goes stale when `EyeFluid`'s gas changes, since `hidden` changes.
   - **Leaving reach.** Chunks that leave reach or the view are despawned.
   - **What each volume entity holds:**
     - a 32 m `Cuboid` mesh, with `Transform` at `drawn_at(bounds, pos, focus) + 16`;
     - a `CloudMaterial` of its own, because its texture is its own;
     - `NotShadowCaster`, `NormalLook`, a `CloudVolume { pos }` marker and `DespawnOnExit(Session::Open)`.
   - A `follow_focus` system moves volumes across a seam as `follow_focus_round_the_planet` does for Chunk meshes.
   - The image is `Image::new(Extent3d { 34, 34, 34 }, TextureDimension::D3, texels, TextureFormat::Rgba8Unorm, RenderAssetUsages::RENDER_WORLD)` with a linear, `ClampToEdge` sampler.

5. **The material** (`clouds.rs`, `assets/shaders/clouds.wesl`):

   ```rust
   #[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
   pub struct CloudMaterial {
       #[texture(0, dimension = "3d")]
       #[sampler(1)]
       pub density: Handle<Image>,
       /// x: light, 0–1; y: draw distance, m; z: fade, m (16); w: unused.
       #[uniform(2)]
       pub params: Vec4,
   }

   impl Material for CloudMaterial {
       fn fragment_shader() -> ShaderRef { "shaders/clouds.wesl".into() }
       fn alpha_mode(&self) -> AlphaMode { AlphaMode::Premultiplied }
       fn specialize(…) -> Result<(), SpecializedMeshPipelineError> {
           // Draw the box's back faces, so it works from inside, and never depth-test them: the
           // shader stops each ray at the scene depth itself.
           descriptor.primitive.cull_mode = Some(Face::Front);
           if let Some(depth) = descriptor.depth_stencil.as_mut() {
               depth.depth_compare = CompareFunction::Always;
               depth.depth_write_enabled = false;
           }
           Ok(())
       }
   }
   ```

   The fragment shader raymarches the segment of the camera ray inside the box. The ray stops at the scene, read from the depth prepass, and the box's origin comes from its model matrix, so a seam move needs no material change.

   ```wgsl
   // t0, t1: where the ray from view.world_position enters and leaves [origin, origin + 32].
   // Stop at the scene: the depth prepass at this pixel, back to world space.
   t1 = min(t1, distance(view.world_position, position_ndc_to_world(vec3(ndc.xy, scene_depth))));
   var transmittance = 1.0;
   var color = vec3(0.0);
   for (var t = max(t0, 0.0) + jitter * STEP; t < t1 && transmittance > 0.01; t += STEP) { // STEP = 0.5 m
       let p = view.world_position + ray * t;
       let texel = textureSample(density, density_sampler, (p - origin + 1.0) / 34.0);
       var opacity = texel.a * texel.a * texel.a;               // per metre
       opacity *= billows(p, globals.time);                     // see below
       opacity *= 1.0 - smoothstep(params.y - params.z, params.y, t);  // draw distance fade
       let step_alpha = 1.0 - pow(1.0 - min(opacity, 0.99), STEP);
       color += transmittance * step_alpha * texel.rgb * params.x;
       transmittance *= 1.0 - step_alpha;
   }
   return vec4(color, 1.0 - transmittance); // premultiplied
   ```

   - **`billows(p, t)`.** Three octaves of 3D value noise at 0.35 per metre, drifting slowly with time. They scale opacity between about 0.35 and 1.65, and erode harder where opacity is low, so edges break into wisps. Keep the mean scale near 1, so a uniform region still reads its Mass. `jitter` is interleaved gradient noise of the pixel, to hide banding.
   - **Daylight.** `params.x` is the camera's daylight. Add a `SkyLight(pub f32)` resource to `scene.rs`: `follow_daylight` sets it to the camera's eased `sky.intensity / SKY_LIGHT_INTENSITY`, at least 0.05. Update each volume's `params` only when the light moves by more than 0.02 or the distance changes, so materials aren't re-uploaded every frame.

6. **Depth prepass** (`player/mod.rs`). Add `DepthPrepass` to the player camera. It costs a second pass over opaque geometry. Step 53 measures it, so record the frame time with and without it in your report.

7. **Remove the face haze.** Delete `Look::TintedGas`, `mesh_gas`, `FluidGeometry::gas`, `ChunkLayer::Gas` and its material, and the tests listed under Starting point. Keep `liquid_tiles_follow_element_names…` for liquids alone.

8. **Overlays and console.**
   - Volumes carry `NormalLook`, so Overlays hide them.
   - `clouds 0` despawns all volumes and stops building, and `clouds 1` marks everything in reach stale.
   - `cloud_distance N`, for N from 16 to 192, sets the reach and the fade end.
   - Both are added the way step 46 added `glide`.

9. **Notes.** Add a "Found in step 50" section to `BEVY-0.20-NOTES.md`. Cover 3D textures in `AsBindGroup`, reading prepass depth in a `Material`, `CompareFunction::Always` with reversed Z, and anything else that surprised you.

## Tests

Run `cargo test -p blocks_not_included --lib` and `cargo test -p sim --test elements`, then `cargo test --workspace`.

`src/world/gas.rs`:

1. **`a_gas_reaches_its_tint_at_two_atmospheres`**:
   - Steam (Density 0.6, so one atmosphere is 600 g; tint 0.25): 1,200 g gives 0.25, and 2,400 g still 0.25.
   - 600 g gives 0.25 × √0.5 ≈ 0.1768.
   - 60 g gives 0.25 × √0.05 ≈ 0.0559, so a 5% wisp still shows.
   - Tolerance 1e-4, because of f32 square roots.
2. **`an_untinted_gas_is_never_opaque`**: tint 0 gives 0 at any Mass.

`src/render/eye.rs`, through `eye_fluid`:

3. **`the_eye_is_in_the_gas_of_its_cell`**: Oxygen at 1,430 g gives `Some((oxygen, 1430))`. Vacuum or Granite gives `None`.
4. **`the_eye_is_in_a_liquid_only_below_its_surface`**:
   - Setup: Water at 500,000 g.
   - Expected: at height 0.4 it is in the Water, and at 0.6 it isn't.
   - Expected: with Water above, it is in the Water at 0.99.

`src/render/clouds.rs`, through `cloud_texels`:

5. **`a_chunk_without_visible_gas_has_no_cloud`**: only Granite, Water and Vacuum gives `None`. So does a Chunk whose only gas is `hidden`.
6. **`a_steam_texel_holds_its_colour_and_the_cube_root_of_its_opacity`**:
   - Setup: Steam at 600 g at (3, 4, 5).
   - Expected: texel (4, 5, 6) is RGB (242, 242, 242), since 0.95 × 255.
   - Expected: A is round(∛0.1768 × 255) = round(0.5613 × 255) = 143, within ±1.
7. **`hidden_and_solid_cells_are_transparent_and_take_a_neighbours_colour`**:
   - Setup: hidden Oxygen at (4, 4, 5) beside that Steam.
   - Expected: its texel has A = 0 and RGB 242, by dilation.
   - Expected: a Granite Cell with no visible neighbour is (0, 0, 0, 0).
8. **`the_padding_holds_the_neighbour_chunks_cells`**:
   - Setup: Steam at (32, 4, 5), in the +x neighbour.
   - Expected: it fills texel (33, 5, 6).
   - Expected: an unloaded neighbour leaves its padding transparent.
9. **`only_chunks_within_reach_get_a_volume`**: with the camera at (16, 16, 16) and a reach of 64 m, Chunk (2, 0, 0) is in reach (its nearest point is 48 m away) and Chunk (3, 0, 0) is out (80 m). Test this through the pure `in_reach(camera, pos, distance)` helper.

`crates/sim/tests/elements.rs`:

10. **Replace `steam_is_the_only_tinted_element_in_the_shipped_file`** with `every_gas_is_tinted_in_the_shipped_file`. Expected: Oxygen 0.005, Hydrogen 0.04, Carbon Dioxide 0.12 and Steam 0.25, and 0 for every non-gas.

`src/debug_panel/console.rs`:

11. **`clouds_and_cloud_distance_parse_and_check_their_ranges`**: `cloud_distance 8` and `cloud_distance 200` are errors.

## Done when

- [ ] Tests 1–11 pass, the removed gas-face tests are gone, and `cargo test --workspace` and `cargo clippy --workspace --all-targets` are clean.
- [ ] **In game**:
  - Boil a 3 × 3 patch of Water (Sandbox heat tool). The Steam rises as soft, billowing white cloud with no Cell boxes. It is faint where thin and thick where dense, and stops cleanly at the cave roof.
  - Walk into the Steam: its surroundings stay visible, and it is drawn correctly from inside.
- [ ] **In game**:
  - From Oxygen, look at a Carbon Dioxide pocket from worldgen. It shows as a dark haze.
  - Step into it. The CO₂ cloud disappears, and the surrounding Oxygen becomes a faint blue haze, out to 64 m and fading at the end.
  - Step back out. Oxygen is hidden again.
- [ ] **In game**:
  - At night, the clouds are dim.
  - An Overlay hides every cloud.
  - `clouds 0` removes them, and `cloud_distance 32` shortens their reach.
- [ ] **Report**: mean frame time in steady play with the Steam cloud in view, with clouds on and off. Do the same with and without `DepthPrepass`.
- [ ] The README row for step 50 reads **done**.
