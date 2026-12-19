"""Packs the solid tiles in `art/solids/exports/` into `assets/textures/solids.png`.

Run from the repository root: `python3 art/solids/pack.py`. Needs Pillow.

The band order is the contract with `src/render/mesher.rs` (`SOLID_TILES`): each band holds a
16 x 16 tile repeated `BAND_HEIGHT` times, 8 repeats plus a wrap tile at each end, and a final
white tile serves solids without a texture.
"""

from pathlib import Path

from PIL import Image

BANDS = ["dirt", "granite", "ice", "igneous_rock", "grass_top", "grass_side", "sand",
         "sandstone", "coal_ore", "copper_ore", "iron_ore", "gold_ore", "copper", "iron",
         "gold", "perlite", "bedrock"]
BAND_HEIGHT = 10  # 8 repeats + a wrap tile at each end
TILE = 16

EXPORTS = Path("art/solids/exports")
ATLAS = Path("assets/textures/solids.png")


def main():
    atlas = Image.new("RGB", (TILE, (len(BANDS) * BAND_HEIGHT + 1) * TILE), "white")
    for band, name in enumerate(BANDS):
        tile = Image.open(EXPORTS / f"{name}.png").convert("RGB")
        assert tile.size == (TILE, TILE), f"{name} is {tile.size}, not {TILE} x {TILE}"
        for row in range(BAND_HEIGHT):
            atlas.paste(tile, (0, (BAND_HEIGHT * band + row) * TILE))
    atlas.save(ATLAS)
    print(f"{ATLAS}: {atlas.width} x {atlas.height} px, {len(BANDS)} bands")


if __name__ == "__main__":
    main()
