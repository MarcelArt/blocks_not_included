# Step 49 · Swirl where liquid spills and lands

Read [shared conventions](CONVENTIONS.md) and [Bevy 0.20 notes](BEVY-0.20-NOTES.md). Index: [Phase 5](README.md#phase-5--fluid-visuals-and-viscosity).

**Prerequisites**: step 47, for the renderer's Falling rule (`FluidLooks` and `sim::is_falling`), the rain layers and `FluidEffects`.

## Goal

Hand-drawn animated swirls, like the blue swirls in Oxygen Not Included, churn where liquid moves between resting and Falling:

- **Lip.** Where a resting liquid Cell pours sideways over an edge into a Falling Cell of the same liquid. The swirl sits on the shared side, at the resting Cell's surface.
- **Landing.** Where a resting liquid Cell has a Falling Cell of the same liquid directly above it, because the stream lands on ground or on other liquid there. The swirl sits at that Cell's surface.

How each swirl behaves:

- **Lifetime.** A swirl lasts as long as its site keeps appearing. It fades in when the site appears and out when it goes, over 0.3 s.
- **Size and opacity.** Both scale with how much is falling: the Falling Cell's Mass ÷ Capacity.
- **Animation.** Each swirl loops eight frames at 12 fps, starts on a frame picked by a hash of its site, and is mirrored by the same hash, so neighbours don't churn in step.
- **Facing.** Swirls always face the camera and take the liquid's colour. Magma swirls glow.
- **Limits.** At most 256 swirls are drawn, the nearest to the camera.
- **Console.** The console variable `swirls` (1 by default) hides them.

## Starting point

- [src/render/fluids.rs](../../src/render/fluids.rs) (after step 47): `FluidLooks` knows each liquid's colour and Capacity, holds the `ElementTable`, and decides Falling with `sim::is_falling`. An unknown Cell below counts as not Falling.
- [src/render/mod.rs](../../src/render/mod.rs):
  - `start_meshing` runs a task returning `(LayerMeshes, Vec<Vec3>)`, where the second part is Magma light offsets.
  - `finish_meshing` places each Chunk at `drawn_at(bounds, pos, focus)`.
  - `follow_focus_round_the_planet` moves Chunks across a seam.
- [src/overlay/mod.rs](../../src/overlay/mod.rs): `hide_normal_look` hides `Query<&mut Visibility, With<ChunkMesh>>` while an Overlay is shown, in `PostUpdate` before `VisibilityPropagate`.
- The player camera: spawned with `Camera3d` in [src/player/mod.rs](../../src/player/mod.rs) `spawn_player`.

Files to create:

- `src/render/swirls.rs`
- `assets/textures/swirl.png`
- `art/fluids/swirl.aseprite`

Files to modify:

- `src/render/mod.rs`
- `src/render/fluids.rs`
- `src/overlay/mod.rs`
- `src/debug_panel/console.rs`
- `src/debug_panel.rs`
- `src/render/test_support.rs`

## Design

1. **Finding sites** (`swirls.rs`). This is a pure function, run inside the meshing task, so sites update exactly when the Chunk's meshes do:

   ```rust
   #[derive(Clone, Copy, Debug, PartialEq)]
   pub enum SwirlKind { Lip, Landing }

   #[derive(Clone, Copy, Debug, PartialEq)]
   pub struct SwirlSite {
       pub kind: SwirlKind,
       /// The resting Cell, relative to the Chunk's origin.
       pub cell: [i32; 3],
       /// Where the swirl's centre sits, relative to the Chunk's origin.
       pub at: Vec3,
       /// The Falling Cell's Mass / Capacity, 0–1.
       pub strength: f32,
       pub color: [f32; 4],
       pub glows: bool,
   }

   /// Every lip and landing of this Chunk's resting liquid Cells.
   pub fn swirl_sites(neighbourhood: &ChunkNeighbourhood, looks: &FluidLooks) -> Vec<SwirlSite>
   ```

   - A **lip** is a resting liquid Cell with a sideways neighbour (`Facing::AROUND`) that holds the same liquid and is Falling. `at` is the centre of the shared side, at the resting Cell's surface, which is `y + surface`.
   - A **landing** is a resting liquid Cell whose Cell above holds the same liquid and is Falling. `at` is the centre of the Cell at its surface.
   - Only Cells in the Chunk itself make sites. A neighbour across a border is still looked at through `ChunkNeighbourhood::cell`, so a site at a border belongs to exactly one Chunk.
   - Return sites in a fixed order, Cell index then kind then facing, so tests can compare lists.

   The meshing task returns `(LayerMeshes, Vec<Vec3>, Vec<SwirlSite>)`.

2. **Keeping swirls alive** (`swirls.rs`, a resource):

   ```rust
   /// Each live swirl, by the Chunk and Cell it belongs to and its kind and facing.
   #[derive(Resource, Default)]
   pub struct Swirls { live: HashMap<SwirlKey, Swirl> }

   struct Swirl { site: SwirlSite, chunk: ChunkPos, alpha: f32, target: f32, phase: f32, mirrored: bool }
   ```

   - **New meshes.** When `finish_meshing` applies a Chunk's new meshes, it replaces that Chunk's set of sites. A new site starts at `alpha` 0 with `target` 1. A site still present takes the new `strength`. One that has gone gets `target` 0.
   - **Removed Chunks.** A Chunk leaving the view sets all its swirls' `target` to 0.
   - **Each frame.** `alpha` moves toward `target` at 1 ÷ 0.3 s, and swirls at `alpha` 0 with `target` 0 are dropped.
   - **Phase and mirroring.** Both come from a hash of `(chunk, cell, kind)`.

3. **Drawing** (`swirls.rs`). One entity, `SwirlMesh`, holds a mesh that is rebuilt every frame from at most 256 swirls: the nearest to the camera, measured at their drawn position. That position is the site's `at` plus `drawn_at(bounds, chunk, focus)`.
   - Each swirl is one quad facing the camera, built on the CPU from the camera's right and up vectors.
   - **Size.** `0.5 + 0.7 × strength` metres across.
   - **Colour.** The liquid's colour, with alpha `alpha × (0.35 + 0.65 × strength)`.
   - **Frame.** `frame = floor(time × 12 + phase × 8) mod 8`, with UVs across the 8-frame strip, flipped on u when mirrored.
   - **Materials.** Unlit `StandardMaterial` with `AlphaMode::Blend`, nearest-filtered `swirl.png`, and `NotShadowCaster`. Glowing swirls go in a second mesh with emissive set like Magma's, so it is two entities in all.

   ```rust
   fn draw_swirls(time: Res<Time>, effects: Res<FluidEffects>, swirls: Res<Swirls>,
                  camera: Single<&GlobalTransform, With<Camera3d>>, view: Res<WorldView>,
                  focus: Res<SimFocus>, meshes: ResMut<Assets<Mesh>>, …)
   ```

   Run it in `Update` after `finish_meshing`, while `Session::Open`.

4. **Overlays** (`overlay/mod.rs`). Add a `NormalLook` marker component for entities that draw the world's normal appearance outside Chunk meshes. Widen `hide_normal_look` to `Query<&mut Visibility, Or<(With<ChunkMesh>, With<NormalLook>)>>`. Both swirl entities carry `NormalLook`. Step 50's cloud volumes will use it too.

5. **Art** (`assets/textures/swirl.png`, 256 × 32). Invoke the `aseprite:studio` skill. Plan the motion with its animation workflow, which hands off to the `aseprite:animation-director` agent. The brief:
   - **Format.** Eight frames of 32 × 32 px in one horizontal strip, at 32 px per metre (a full-size swirl is 1 m).
   - **Shape.** A hand-drawn spiral curl of churning liquid, in the spirit of the reference: two or three nested curls turning one way.
   - **Loop.** It loops seamlessly from frame 8 back to frame 1.
   - **Colour.** White core lines over soft light-grey fills on a transparent background, with no hue of its own, so Water tints it blue and Magma orange.
   - **Outline.** No dark outline: it sits over water.
   - **Files.** Keep the source as `art/fluids/swirl.aseprite`. Run the skill's review (the `aseprite:pixel-critic` agent) before export.

6. **Console variable `swirls`** (0 or 1). With it off, `draw_swirls` draws nothing, but swirls keep their state, so turning it back on doesn't make them all pop in.

## Tests

Run `cargo test -p blocks_not_included --lib render::swirls`, then `cargo test --workspace`.

`src/render/swirls.rs`. `swirl_sites` is a pure function, built with `test_support::world_with_mass`. The tests on `Swirls` drive it with explicit `dt`.

1. **`water_pouring_over_an_edge_makes_a_lip_at_the_edge_cells_surface`**:
   - Setup: resting Water at (4, 5, 4), 600,000 g on Granite. At (5, 5, 4), 200,000 g of Water over Vacuum.
   - Expected: one `Lip` at `at = (5.0, 5.6, 4.5)` with strength 0.2.
2. **`a_stream_landing_on_ground_makes_a_landing_at_the_resting_cells_surface`**:
   - Setup: Water 300,000 g on Granite at (4, 1, 4), with Falling Water of 500,000 g at (4, 2, 4).
   - Expected: one `Landing` at `(4.5, 1.3, 4.5)` with strength 0.5.
3. **`a_stream_landing_on_a_full_pool_lands_on_its_resting_top_cell`**:
   - Setup: a full pool Cell at (4, 1, 4), 300,000 g of Water above it at (4, 2, 4), and 500,000 g of Water at (4, 3, 4).
   - (4, 2, 4) can't fall into the full Cell, so it is resting. (4, 3, 4) has room below it, so it is Falling.
   - Expected: one `Landing` at `(4.5, 2.3, 4.5)` with strength 0.5. The full Cell at (4, 1, 4) makes none.
4. **`a_level_pool_and_a_lone_falling_cell_make_no_swirls`**: a resting pool with nothing Falling makes no swirls, and neither does a Falling Cell with Vacuum all round.
5. **`magma_sites_glow_and_take_magma_colour`**.
6. **`a_new_site_fades_in_and_a_vanished_one_fades_out_over_0_3_s`**:
   - Setup: on `Swirls`, apply a Chunk's set with one site.
   - Expected: after 0.15 s its alpha is 0.5, and after 0.3 s it is 1.
   - Action: apply an empty set.
   - Expected: after 0.3 s the swirl is dropped.
7. **`a_site_seen_again_keeps_its_phase`**: re-applying the same site keeps `phase` and `alpha` and updates `strength`.
8. **`only_the_256_nearest_swirls_are_drawn`**: with 300 live swirls in a line, the selection helper returns the 256 nearest to a given camera position.

## Done when

- [ ] Tests 1–8 pass, and `cargo test --workspace` and `cargo clippy --workspace --all-targets` are clean.
- [ ] `assets/textures/swirl.png` and `art/fluids/swirl.aseprite` exist and passed the `aseprite:studio` review.
- [ ] **In game**:
  - Dig a channel so a Water pool spills off a ledge. Blue swirls churn at the lip and where the stream lands, matching the reference screenshots' look.
  - A trickle gives small, faint swirls, and a full pour big ones.
  - Seal the source. The swirls fade out instead of vanishing.
- [ ] **In game**:
  - Magma poured off a ledge shows glowing orange swirls.
  - Overlays hide all swirls, and `swirls 0` hides them in normal view.
- [ ] The README row for step 49 reads **done**.
