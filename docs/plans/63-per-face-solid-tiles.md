# Step 63 · Give solids per-face, full-colour tiles

Read [shared conventions](CONVENTIONS.md) and [Bevy 0.20 notes](BEVY-0.20-NOTES.md). Index: [Phase 6](README.md#phase-6--a-livelier-planet).

**Prerequisites**: [57](57-new-elements.md), for the new Element names. Real artwork arrives in [64](64-solid-tile-art.md). This step ships placeholder tiles, so it can be checked on its own.

## Goal

The solid atlas holds 17 bands: the four existing greyscale tiles plus 13 new ones. Each solid Element may use different tiles on its top, sides and bottom, and a tile is either:
- **tinted**: greyscale, multiplied by an Element's colour, as all four tiles are today; or
- **full colour**: drawn in its own colours, with the face's corner shading only.

Grass uses its own top tile, its own side tile and the tinted Dirt tile on its bottom (Minecraft style). Side tiles stand upright on all four sides, so Grass's green fringe is always at the top of the Cell. The Element Overlay still colours Cells by `Element::color`, unchanged.

The atlas grows from 137 to 171 tiles (16 × 2,736 px). That keeps it under wgpu's default 8,192 px `max_texture_dimension_2d`, with room for 51 bands. Today's layout, a Chunk's worth of 34 repeats per band, would need 17 × 34 + 1 = 579 tiles = 9,264 px, which is too tall.

This step is game-only: `src/render/mesher.rs`, a packing script and the atlas.

## Starting point

- [src/render/mesher.rs](../../src/render/mesher.rs):
  - `SolidColors(Vec<Option<FaceLook>>)` (line 80). `FaceLook { color: [f32; 4], band: Option<usize> }` (lines 83–86).
  - `SolidColors::new` (line 95) picks a band by name from `["Dirt", "Granite", "Ice", "Igneous Rock"]` (line 102), with the Element's colour.
  - `BAND_HEIGHT = CHUNK_SIZE + 2` (line 91), `ATLAS_HEIGHT = 4 * BAND_HEIGHT + 1` (line 92), and the white fallback tile last.
  - `ChunkGeometry::from_quads` (line 324) loops faces (`Face::from`, `Side::of`, line 341), calls `look(voxel)`, then `push_occluded` (line 371). It sets UVs from vertex positions: `[u, v] = side.along()`, `row = band * BAND_HEIGHT + 1 + p[v]`, UV `[p[u], row / ATLAS_HEIGHT]`.
  - `p[v]` is the vertex's position along the Chunk (0–32). That's why a band needs a Chunk's worth of repeats.
  - `Side { axis, positive }` (lines 550–553). `Side::along` (line 573) is `[(axis + 1) % 3, (axis + 2) % 3]`, so x faces map world y to u: their texture lies on its side.
  - `push_rect` (line 476) writes vertex colours as colour × `OCCLUSION_SHADES[level]`.
  - Greedy quads (`greedy_quads`, line 270) merge only faces of the same Element in the same direction. `push_occluded` splits them where shading changes.
  - Tests:
    - `solid_faces_repeat_once_per_metre_across_chunk_borders` (line 792, Granite offset 35 at line 829).
    - `a_remesh_uses_element_identity_and_preserves_untextured_colours` (line 835, band table at lines 839–845, Quartz fallback row 136.5 at lines 860–861).
    - `each_quad_has_its_elements_colour` (line 1035).
- [src/render/mod.rs](../../src/render/mod.rs): the solid `StandardMaterial` (lines 275–282) uses `textures/solids.png` with a nearest sampler that repeats along u only (lines 263–274). `use_element_colors` (line 355) rebuilds `SolidColors` when the table changes.
- [assets/textures/solids.png](../../assets/textures/solids.png): 16 × 2,192 px, RGB. Four greyscale bands (Dirt, Granite, Ice, Igneous Rock), 34 copies each, then a white tile. Step 24 packed it from tiles that no longer exist as files.

Files to modify: `src/render/mesher.rs`, `assets/textures/solids.png`.

New files: `art/solids/pack.py`, `art/solids/exports/*.png` (one 16 × 16 tile per band).

## Design

1. **Band order.** This is the packing contract, shared by the mesher and `pack.py`:

   | Band | Tile | Kind |
   |---|---|---|
   | 0–3 | dirt, granite, ice, igneous_rock | tinted, existing |
   | 4–5 | grass_top, grass_side | full colour |
   | 6–7 | sand, sandstone | full colour |
   | 8–11 | coal_ore, copper_ore, iron_ore, gold_ore | full colour |
   | 12–14 | copper, iron, gold | full colour |
   | 15–16 | perlite, bedrock | full colour |

2. **Shorter bands.** UVs start from each quad's own edge instead of the Chunk's, and quads are cut to at most 8 rows along v, so a band needs only 8 repeats plus a wrap tile at each end:

   ```rust
   /// Quads are cut to at most this many Cells along their texture's v axis. Rows count from each
   /// quad's own edge, so every band holds this many repeats plus a wrap tile at each end. A tile
   /// repeats once per metre, so starting a quad's rows afresh never shows a seam.
   const MAX_QUAD_ROWS: usize = 8;
   const BAND_HEIGHT: usize = MAX_QUAD_ROWS + 2;
   const BANDS: usize = 17;
   /// 171 tiles, 2,736 px: within wgpu's default 8,192 px texture limit.
   const ATLAS_HEIGHT: usize = BANDS * BAND_HEIGHT + 1;
   ```

3. **Upright sides.** Replace `Side::along` for texturing with axes that put world y on v for every side face, top of the tile at the top of the Cell:

   ```rust
   impl Side {
       /// The axes a face's texture runs along, `[u, v]`, and whether v counts down from the
       /// top: on side faces v is world y, so a tile stands upright on all four sides.
       fn texture_axes(self) -> ([usize; 2], bool) {
           match self.axis {
               1 => ([2, 0], false),       // top and bottom: as before
               0 => ([2, 1], true),        // ±x faces: u along z, v down world y
               _ => ([0, 1], true),        // ±z faces: u along x, v down world y
           }
       }
   }
   ```

   For each quad, cut the rect along v into pieces of at most `MAX_QUAD_ROWS` before `push_occluded`. For each piece's vertices, set the row to `band * BAND_HEIGHT + 1 + (top_v − p[v])` when v counts down, else `+ (p[v] − bottom_v)`, where `top_v`/`bottom_v` is the piece's edge. The untextured fallback stays at `ATLAS_HEIGHT − 0.5`.

4. **Per-face looks.** `SolidColors` stores a look per face direction:

   ```rust
   #[derive(Clone, Copy, Debug)]
   struct TileLook {
       /// Vertex colour before shading: the Element's, an Element's tint for a tinted tile, or
       /// white for a full-colour one.
       color: [f32; 4],
       band: Option<usize>,
   }

   #[derive(Clone, Copy, Debug)]
   struct FaceLook {
       top: TileLook,
       side: TileLook,
       bottom: TileLook,
   }

   /// A band, drawn tinted by the colour of the Element named, or in its own colours.
   enum Tile {
       Tinted(usize, &'static str),
       Full(usize),
   }

   /// Each textured solid's tiles: top, side, bottom.
   const SOLID_TILES: &[(&str, [Tile; 3])] = &[
       ("Dirt", [Tile::Tinted(0, "Dirt"), Tile::Tinted(0, "Dirt"), Tile::Tinted(0, "Dirt")]),
       // … Granite 1, Ice 2, Igneous Rock 3, each tinted by itself …
       ("Grass", [Tile::Full(4), Tile::Full(5), Tile::Tinted(0, "Dirt")]),
       ("Sand", [Tile::Full(6), Tile::Full(6), Tile::Full(6)]),
       // … Sandstone 7, Coal Ore 8, Copper Ore 9, Iron Ore 10, Gold Ore 11,
       //   Copper 12, Iron 13, Gold 14, Perlite 15, Bedrock 16 …
   ];
   ```

   `SolidColors::new` resolves each name in `elements`. A `Tinted` tile whose colour Element is missing falls back to the face Element's own colour. A solid not listed keeps today's untextured look, in its colour on the white tile. In `from_quads`, pick `top` for `Side { axis: 1, positive: true }`, `bottom` for `axis: 1, positive: false`, and `side` otherwise.

5. **Atlas packing** (`art/solids/pack.py`, Pillow). Do this once:
   - Cut the four existing tiles out of the current `solids.png`: the second tile of each band, rows `34 * band + 1`.
   - Save them as `art/solids/exports/{dirt,granite,ice,igneous_rock}.png`.
   - Write placeholder exports for the 13 new bands. Each is a flat fill of its Element's colour from `assets/elements.ron`, converted to sRGB, with a 1 px border 25% darker, so faces read in game until step 64.

   Then pack:

   ```python
   BANDS = ["dirt", "granite", "ice", "igneous_rock", "grass_top", "grass_side", "sand",
            "sandstone", "coal_ore", "copper_ore", "iron_ore", "gold_ore", "copper", "iron",
            "gold", "perlite", "bedrock"]
   BAND_HEIGHT = 10  # 8 repeats + a wrap tile at each end
   atlas = Image.new("RGB", (16, (len(BANDS) * BAND_HEIGHT + 1) * 16), "white")
   for band, name in enumerate(BANDS):
       tile = Image.open(f"art/solids/exports/{name}.png").convert("RGB")
       assert tile.size == (16, 16), name
       for row in range(BAND_HEIGHT):
           atlas.paste(tile, (0, (BAND_HEIGHT * band + row) * 16))
   atlas.save("assets/textures/solids.png")
   ```

   Running `python3 art/solids/pack.py` from the repository root rewrites `assets/textures/solids.png`.

## Tests

Run `cargo test --workspace` (the mesher tests live in `src/render/mesher.rs`).

1. **Update `a_remesh_uses_element_identity_and_preserves_untextured_colours`**:
   - Each name's first row is `band * 10 + 1`: Dirt 1, Granite 11, Ice 21, Igneous Rock 31, Sand 61, Perlite 151, Bedrock 161.
   - Quartz falls back to row 170.5.
   - Tinted Elements keep their own unshaded colour.
2. **Update `solid_faces_repeat_once_per_metre_across_chunk_borders`**: the texture still repeats once per metre and lines up across a Chunk border. Neighbouring Cells' UVs differ by exactly one tile along u, and by one row within a cut piece along v.
3. **`long_faces_are_cut_into_quads_of_at_most_eight_rows`**:
   - Setup: a 1 × 20 × 1 Granite pillar in open space.
   - Expected: each side face is drawn as quads of 8, 8 and 4 rows, and every row lies within Granite's band, rows 10–20.
   - A 20 × 1 × 20 slab's top is cut along x into pieces of at most 8.
4. **`side_tiles_stand_upright_on_every_side`**: for a single Granite Cell, on each of ±x and ±z, the two vertices at the higher y have row `band * 10 + 1`, the tile's top, and the two lower ones `band * 10 + 2`.
5. **`grass_draws_its_own_top_and_side_and_dirt_below`**:
   - Setup: a single Grass Cell in open space, with a table holding Dirt and Grass.
   - Expected:
     - The +y quad uses band 4 with white colour.
     - Each side quad uses band 5 with white colour.
     - The −y quad uses band 0 with Dirt's colour.
     - All values are before shading.
6. **`full_colour_tiles_keep_their_own_colours`**: a Copper Cell's quads all have vertex colour `[1, 1, 1, 1] × shade`.
7. **`the_shipped_atlas_has_seventeen_bands_and_a_white_tile`**:
   - Read `assets/textures/solids.png`'s width and height from its PNG header bytes (offsets 16–23, big-endian) and assert `(16, 2736)`.
   - Decode it with `bevy::image::Image::from_buffer`, which the game's PNG loading already enables. Assert band 6 rows 0–9 are identical, and the last tile is white.
8. **Keep** `each_quad_has_its_elements_colour` for untextured solids.

## Done when

- [ ] `solids.png` is 16 × 2,736 px, packed by `art/solids/pack.py` from 17 exports. The four existing tiles are unchanged pixel for pixel, compared against their band in the old atlas.
- [ ] Tests 1–8 pass, `cargo test --workspace` passes, and `cargo clippy --workspace --all-targets` is clean.
- [ ] **In game** (Sandbox):
  - Place each new solid. Each shows its placeholder colour with a darker border, and the old four look as before.
  - Grass shows its top tile on top, its side tile on all four sides (border at the top edge), and Dirt beneath.
  - A tall Granite wall shows no seams every 8 m.
  - The Element Overlay colours are unchanged.
- [ ] The README row for step 63 reads **done**.
