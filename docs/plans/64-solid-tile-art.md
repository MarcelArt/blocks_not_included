# Step 64 · Draw the new solid tiles

Read [shared conventions](CONVENTIONS.md). Index: [Phase 6](README.md#phase-6--a-livelier-planet).

**Prerequisites**: [63](63-per-face-solid-tiles.md), which defines the band order, full-colour tiles, upright side tiles and `art/solids/pack.py`.

## Goal

Replace the 13 placeholder tiles with finished 16 × 16 pixel art, drawn with the `aseprite:studio` skill. Every tile is seamless, front-on and evenly lit, so the game's lighting and corner shading do the shading. Each is in full colour. Each material is identifiable in play by pattern as well as colour. The four existing tiles (Dirt, Granite, Ice, Igneous Rock) stay as they are.

| Export | What it should read as |
|---|---|
| `grass_top` | dense blades in two or three greens, with a few lighter tips |
| `grass_side` | the tinted Dirt look below, under a green fringe 3–5 px deep, ragged along its lower edge, along the top edge. It must join `grass_top` at the Cell's upper edge |
| `sand` | fine, even grains in warm pale yellows, a few darker specks |
| `sandstone` | sand colours pressed into soft horizontal strata, 3–4 bands per tile |
| `coal_ore` | a stone base like tinted Granite, with chunky near-black glossy lumps and a one-pixel highlight |
| `copper_ore` | the same stone base, with orange-copper and a little green (malachite) flecks |
| `iron_ore` | the same stone base, with rusty red-brown flecks |
| `gold_ore` | the same stone base, with bright yellow glints and a few white sparkle pixels |
| `copper` | a refined metal plate in copper orange: a bevelled square with a soft sheen |
| `iron` | the same plate in steel grey |
| `gold` | the same plate in gold |
| `perlite` | pale lilac-grey, glassy, with small pearly round spherules |
| `bedrock` | dark violet-black, cracked and dense, darker than anything above it |

The ores share one stone base, so they read as a family. The three metals share one plate design, so they read as refined versions of the ores. Keep each tile's average brightness within the range of the existing tiles after tinting, so no block glows or vanishes under the same light.

This step changes art only: sources in `art/solids/`, exports in `art/solids/exports/`, and the packed `assets/textures/solids.png`.

## Starting point

- The packing contract and `art/solids/pack.py` come from step 63. Exports are `art/solids/exports/<name>.png`, 16 × 16. Bands 4–16 hold placeholders.
- The existing tiles are greyscale and tinted in game by their Element colour from `assets/elements.ron`. To match the "tinted Granite" stone base and the "tinted Dirt" in `grass_side`, multiply `art/solids/exports/granite.png` and `dirt.png` by those colours, converting linear to sRGB, and use the result as reference.
- Earlier art followed the same route: `art/fluids/*.aseprite` sources (step 47 onward) with exports in `assets/textures/`. The Aseprite bridge needs Aseprite running. Call `preflight` first, and stop and tell the human if it isn't ready.

Files: new `art/solids/<name>.aseprite` ×13, replaced `art/solids/exports/<name>.png` ×13, regenerated `assets/textures/solids.png`.

## Design

1. Run `aseprite:studio` with one brief for the whole set. It covers:
   - 16 × 16, RGB, seamless tiles.
   - Neutral, even lighting.
   - No outlines, because tiles abut.
   - A shared palette across the ores and metals.
   - The table above as the per-tile spec.
   - The reference composites from Starting point.

   Use the `aseprite:palette-smith` agent for the shared palette, and draw tiles in the order: stone base → four ores, plate → three metals, then the rest.
2. For each tile:
   - Check a 3 × 3 repeat for seams with `look`.
   - Check `grass_side` stacked under `grass_top`, and beside itself, for the fringe join.
   - Run `validate`.
   - Then export `art/solids/exports/<name>.png` at 1×.
3. Have the `aseprite:pixel-critic` agent review the set before finishing, and fix anything it ranks material.
4. Run `python3 art/solids/pack.py` to rebuild the atlas.

## Tests

- `cargo test --workspace`. Step 63's `the_shipped_atlas_has_seventeen_bands_and_a_white_tile` still passes, so the atlas size and layout are unchanged.
- Manual checks below. Art isn't unit-tested.

## Done when

- [ ] All 13 `.aseprite` sources exist in `art/solids/` and pass `validate`, and their exports are packed into `solids.png` by `pack.py`.
- [ ] `aseprite:pixel-critic` has reviewed the set, with no unresolved material issues.
- [ ] `cargo test --workspace` passes.
- [ ] **In game** (Sandbox):
  - Build a wall with a 3 × 3 patch of every solid, new and old, side by side in daylight. Capture it, plus a greyscale copy.
  - In the greyscale copy, each of the 13 new materials is distinguishable from its neighbours by pattern. The ores can be told apart in colour.
  - Seen from a few metres, there are no visible seams across any 3 × 3 patch, and none every 8 m on a tall wall.
  - A generated Temperate hill shows a continuous green top with fringed sides.
- [ ] The README row for step 64 reads **done**.
