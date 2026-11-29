//! The Active Region (`CONTEXT.md`, ADR 0001) and the world's vertical limits.
//!
//! # Where the Active Region sits
//!
//! The Active Region is a box of Chunks, as many along each axis as
//! [`SimSettings::active_region_chunks`](crate::SimSettings::active_region_chunks) says. Along each
//! axis it sits where its centre is nearest the focus, so the focus lies within half a Chunk of
//! the centre. With an even number of Chunks the centre is a Chunk border: at the default size of
//! 4 × 2 × 4 and the default focus at the origin, the box holds Chunks −2 to 1 along x and z, and
//! −1 to 0 along y.
//!
//! # Hysteresis
//!
//! Along each axis, the box moves only once the focus is more than [`HYSTERESIS_CELLS`] past the
//! point where the next box over would be better centred, and then it moves to the box best
//! centred on the focus. Without that margin, a player walking back and forth across that point
//! would shift the box every time. With an even number of Chunks the point runs through the middle
//! of a Chunk, so crossing a Chunk border never shifts the box at all; with an odd number it is a
//! Chunk border.
//!
//! # Around a Planet
//!
//! On a Planet whose x and z wrap (`bounds.rs`), the box sits in the focus's continuous local
//! coordinates, as it would without a wrap, and may straddle a seam. It holds each Chunk by its
//! canonical address, and holds no Chunk twice, since it is never wider than the Planet.
//!
//! # World limits
//!
//! Chunks below [`WORLD_BOTTOM_Y`], or at or above [`WORLD_TOP_Y`], are never loaded. Near a
//! limit the box is cut off there, so the Active Region holds fewer Chunks, and phenomena see the
//! world's floor and ceiling as the Active Region's sealed edge. Only the ceiling lets anything
//! through: gas in the top layer escapes to space (`gas.rs`).

use crate::bounds::Bounds;
use crate::cell::CellPos;
use crate::chunk::{CHUNK_SIZE, ChunkPos};

/// The y of the world's bottom layer of Cells. The floor beneath it is sealed.
pub const WORLD_BOTTOM_Y: i32 = -1024;

/// The y just above the world's top layer of Cells. Gas in the top layer escapes to space.
pub const WORLD_TOP_Y: i32 = 256;

const SIZE: i32 = CHUNK_SIZE as i32;

/// The world's Chunk layers, from the bottom one to just above the top one.
const BOTTOM_CHUNK_Y: i32 = WORLD_BOTTOM_Y / SIZE;
const TOP_CHUNK_Y: i32 = WORLD_TOP_Y / SIZE;

const _: () = assert!(WORLD_BOTTOM_Y % SIZE == 0 && WORLD_TOP_Y % SIZE == 0);

/// How many Cells past the point where the next box over would be better centred the focus must
/// go before the Active Region moves.
pub(crate) const HYSTERESIS_CELLS: i32 = 4;

/// Whether the Chunk at `chunk` lies within the world's vertical limits, so it can be loaded.
pub(crate) fn is_in_world(chunk: ChunkPos) -> bool {
    (BOTTOM_CHUNK_Y..TOP_CHUNK_Y).contains(&chunk.y)
}

/// The Chunk layer that holds the world's top layer of Cells.
pub(crate) const fn top_chunk_y() -> i32 {
    TOP_CHUNK_Y - 1
}

/// The Active Region (`CONTEXT.md`): the box of Chunks that is simulated, from [`min`](Self::min)
/// to [`max`](Self::max) inclusive.
///
/// It never reaches past the world's vertical limits. If the focus is so far above or below the
/// world that the box misses it entirely, the Active Region is empty.
///
/// On a Planet, `min` and `max` are local addresses, and the box may straddle a seam; it holds
/// each Chunk once, whichever of its addresses is asked about (`bounds.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveRegion {
    min: ChunkPos,
    max: ChunkPos,
    bounds: Bounds,
}

impl ActiveRegion {
    /// A region holding no Chunks.
    pub(crate) const EMPTY: ActiveRegion = ActiveRegion {
        min: ChunkPos::new(0, 0, 0),
        max: ChunkPos::new(-1, -1, -1),
        bounds: Bounds::INFINITE,
    };

    /// The Chunk with the smallest x, y and z, by its local address.
    pub fn min(self) -> ChunkPos {
        self.min
    }

    /// The Chunk with the largest x, y and z, by its local address.
    pub fn max(self) -> ChunkPos {
        self.max
    }

    /// How far the world reaches along x and z.
    pub fn bounds(self) -> Bounds {
        self.bounds
    }

    pub fn is_empty(self) -> bool {
        self.min.x > self.max.x || self.min.y > self.max.y || self.min.z > self.max.z
    }

    /// Whether the Chunk at `chunk`, by any of its addresses, lies in the region.
    pub fn contains(self, chunk: ChunkPos) -> bool {
        // The address at or just past `min`, which lies in the box if any address does: the box
        // is never wider than the Planet.
        let chunk = self.bounds.copy_from(chunk, self.min);
        (self.min.x..=self.max.x).contains(&chunk.x)
            && (self.min.y..=self.max.y).contains(&chunk.y)
            && (self.min.z..=self.max.z).contains(&chunk.z)
    }

    /// Every Chunk in the region, by its canonical address, in the order of their local
    /// addresses: by x, then y, then z.
    pub fn chunks(self) -> impl Iterator<Item = ChunkPos> {
        let (min, max, bounds) = (self.min, self.max, self.bounds);
        (min.x..=max.x).flat_map(move |x| {
            (min.y..=max.y).flat_map(move |y| {
                (min.z..=max.z).map(move |z| bounds.canonical_chunk(ChunkPos::new(x, y, z)))
            })
        })
    }
}

/// Where the Active Region's box sits before the world's limits cut it off. It remembers the
/// box, so the box can follow the focus with hysteresis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Placement {
    min: ChunkPos,
    /// Chunks along x, y and z.
    size: [i32; 3],
}

impl Placement {
    /// The box of `size` Chunks best centred on `focus`.
    pub fn around(focus: CellPos, size: [u32; 3]) -> Self {
        let placement = Self::at(ChunkPos::new(0, 0, 0), size);
        let [x, y, z] = placement.size;
        Self {
            min: ChunkPos::new(
                best_centred(focus.x, x),
                best_centred(focus.y, y),
                best_centred(focus.z, z),
            ),
            ..placement
        }
    }

    /// The box of `size` Chunks starting at the Chunk `min`.
    pub fn at(min: ChunkPos, size: [u32; 3]) -> Self {
        Self {
            min,
            size: size.map(|chunks| {
                i32::try_from(chunks).expect("SimSettings::validate keeps the size in range")
            }),
        }
    }

    /// The box's Chunk with the smallest x, y and z.
    pub fn min(self) -> ChunkPos {
        self.min
    }

    /// How many Chunks the box spans along x, y and z.
    pub fn size(self) -> [u32; 3] {
        self.size.map(|chunks| chunks.unsigned_abs())
    }

    /// The box that follows the focus to `focus`: this one, along each axis where the focus is no
    /// more than [`HYSTERESIS_CELLS`] past the point where the next box over would be better
    /// centred, and the box best centred on `focus` along the others.
    pub fn follow(self, focus: CellPos) -> Self {
        let follow = |min: i32, focus: i32, chunks: i32| {
            let (lowest, highest) = best_centred_focus(min, chunks);
            let kept = (lowest - HYSTERESIS_CELLS)..=(highest + HYSTERESIS_CELLS);
            if kept.contains(&focus) {
                min
            } else {
                best_centred(focus, chunks)
            }
        };
        let [x, y, z] = self.size;
        Self {
            min: ChunkPos::new(
                follow(self.min.x, focus.x, x),
                follow(self.min.y, focus.y, y),
                follow(self.min.z, focus.z, z),
            ),
            size: self.size,
        }
    }

    /// The Active Region in a world reaching as far as `bounds` say: this box, cut off at the
    /// world's vertical limits. The box must be no wider than the Planet, if `bounds` wrap.
    pub fn region(self, bounds: Bounds) -> ActiveRegion {
        let [x, y, z] = self.size;
        debug_assert!(
            bounds.fits_active_region(self.size()),
            "{self:?} is wider than {bounds:?}"
        );
        let min = self.min;
        let max = min.offset((x - 1, y - 1, z - 1));
        ActiveRegion {
            min: ChunkPos::new(min.x, min.y.max(BOTTOM_CHUNK_Y), min.z),
            max: ChunkPos::new(max.x, max.y.min(TOP_CHUNK_Y - 1), max.z),
            bounds,
        }
    }
}

/// Along one axis, the first of `chunks` Chunks in the box whose centre is nearest `focus`.
fn best_centred(focus: i32, chunks: i32) -> i32 {
    // The inverse of `best_centred_focus`: the box starting at Chunk `min` is best centred for
    // focus positions from `min × SIZE + (chunks − 1) × SIZE / 2` onward, for one Chunk's width.
    (focus - (chunks - 1) * SIZE / 2).div_euclid(SIZE)
}

/// Along one axis, the lowest and highest focus positions for which the box of `chunks` Chunks
/// starting at Chunk `min` is the best centred: those within half a Chunk of its centre.
fn best_centred_focus(min: i32, chunks: i32) -> (i32, i32) {
    let lowest = min * SIZE + (chunks - 1) * SIZE / 2;
    (lowest, lowest + SIZE - 1)
}
