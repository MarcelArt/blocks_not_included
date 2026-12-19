# Step 65 · Make molten metals glow like Magma

Read [shared conventions](CONVENTIONS.md) and [Bevy 0.20 notes](BEVY-0.20-NOTES.md). Index: [Phase 6](README.md#phase-6--a-livelier-planet).

**Prerequisites**: [57](57-new-elements.md) (Molten Copper, Molten Iron and Molten Gold).

## Goal

Molten Copper, Molten Iron and Molten Gold are drawn the way Magma is:
- with Magma's liquid texture, tinted by each metal's colour;
- opaque;
- glowing at the surface, as rain and in spill and landing swirls;
- lighting their surroundings.

No new liquid art is drawn. Which liquids glow follows one physical rule instead of a list of names: a liquid glows when its freezing point is at least 1000 K, so it's molten rock or metal. Water and any other ordinary liquid look exactly as before. This step is game-only.

## Starting point

- [src/render/fluids.rs](../../src/render/fluids.rs):
  - `enum LiquidTile { Water, Magma, Flat }` (line 37).
  - `FluidLooks::new` (line 98) picks the tile by name: `"Water"` → Water, `"Magma"` → Magma, else Flat (lines 106–110). It makes only Magma opaque (alpha 1.0 instead of `LIQUID_ALPHA`, line 115).
  - `FluidLooks::liquid` sets `LiquidLook.glows = tile == LiquidTile::Magma` (line 172).
  - `mesh_fluids` (line 206) sends Magma-tile Cells to `geometry.magma` / `magma_rain` (lines 236–249).
  - Test: `liquid_tiles_follow_element_names` (line 1002).
- [src/render/mod.rs](../../src/render/mod.rs):
  - The `magma` material uses `emissive: MAGMA_EMISSIVE` (lines 296–303, constant at line 143). The Magma rain material is at lines 322–327.
  - `magma_lights` (line 453) places lights on that geometry's faces. So any liquid routed there glows and casts light with no further change.
- [src/render/swirls.rs](../../src/render/swirls.rs): `SwirlSite.glows = liquid.glows` (line 85). Test: `magma_sites_glow_and_take_magma_colour` (line 534).
- [assets/textures/liquids.png](../../assets/textures/liquids.png) and `assets/shaders/liquid.wesl` (`ATLAS_ROWS = 5.0`, `FLAT_ROW = 4.0`): the Magma tile rows. Check whether the Magma tile is greyscale (tinted by the Element colour) or coloured. Measure its mean saturation the way step 63 did for solids. Record the answer in this file's notes. Either way the metals take their Element colour as the vertex tint.

Files to modify: `src/render/fluids.rs`, `src/render/swirls.rs` (tests only).

## Design

1. **One rule** (`fluids.rs`):

   ```rust
   /// Whether a liquid of `element` glows: molten rock or metal, which freezes only at 1000 K or
   /// above. It is drawn with Magma's tile, opaque, glowing and lighting its surroundings.
   fn glows(element: &Element) -> bool {
       element.phase == Phase::Liquid
           && element.low.as_ref().is_some_and(|low| low.temperature_k >= GLOW_FREEZING_K)
   }

   /// Magma freezes at 1400 K, and the molten metals at 1336–1810 K. Water, at 272 K, never
   /// comes close.
   const GLOW_FREEZING_K: f32 = 1000.0;
   ```

   In `FluidLooks::new`:
   - `tile` is `LiquidTile::Magma` when `glows(element)`, `LiquidTile::Water` for `"Water"`, else `Flat`.
   - Alpha is 1.0 when `glows(element)`, else `LIQUID_ALPHA`.

   Everything downstream keys on the tile, so it follows: `liquid().glows`, the `magma`/`magma_rain` geometry split, `magma_lights` and swirls. The glow's emissive colour stays Magma's orange `MAGMA_EMISSIVE`, because a `StandardMaterial`'s emissive isn't per vertex. A glow per metal is deferred.
2. Rename the Magma-specific doc comments that now cover every glowing liquid, for example "How brightly molten liquids glow".

## Tests

Run `cargo test --workspace`.

In `src/render/fluids.rs`:

1. **`liquid_tiles_follow_glow`** (replaces `liquid_tiles_follow_element_names`): with the shipped table:
   - Water uses the Water tile, translucent, not glowing.
   - Magma uses the Magma tile, alpha 1.0, glowing.
   - Molten Copper, Molten Iron and Molten Gold use the Magma tile, alpha 1.0, glowing, each with its own Element colour.
   - A test liquid freezing at 500 K uses Flat, translucent, not glowing.
2. **`molten_metal_cells_are_meshed_with_magma`**: a pool of Molten Gold meshes into `geometry.magma`, not the ordinary liquid geometry. Falling Molten Gold goes into `magma_rain`.

In `src/render/swirls.rs`:

3. **Extend `magma_sites_glow_and_take_magma_colour`**: a spill site of Molten Copper glows and takes Molten Copper's colour.

## Notes

- **The Magma tile is greyscale.** Measured on `assets/textures/liquids.png` (16 × 80 px, RGB) as HSV saturation per pixel, averaged per 16-px row band: rows 2–3 (Magma and its wrap copy) have mean saturation 0.000 and max 0.000, mean grey 156/255, range 102–255. The Water rows (0–1) are greyscale too (mean 205), and the flat row (4) is white. So the vertex tint alone gives each liquid its colour: Magma, Molten Copper, Molten Iron and Molten Gold each read in their own Element colour over the same texture.

## Done when

- [x] No glow or tile decision in `src/render/` checks the name `"Magma"`. `"Water"` keeps its own tile by name.
- [x] Tests 1–3 pass, `cargo test --workspace` passes, and `cargo clippy --workspace --all-targets` is clean.
- [ ] **In game** (Sandbox, at night for contrast):
  - Place a pool of each molten metal beside a pool of Magma.
  - Each glows and lights the ground around it, in its own tint over the Magma texture.
  - Pouring one off a ledge shows glowing rain and glowing swirls.
  - Cooling a pool with the heat brush turns it into its refined metal, which stops glowing.
- [x] The README row for step 65 reads **done** (in-game check pending).
