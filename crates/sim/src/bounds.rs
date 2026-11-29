//! How far the world reaches along x and z (`docs/plans/26-wrapped-planet.md`).
//!
//! The sandbox's terrain goes on without end along x and z (ADR 0001). A Planet's wraps instead:
//! walking off its +x edge brings you back in at its −x edge, and the same along z. Where the two
//! edges meet is a seam. Every Cell of a Planet then has many addresses, one in each copy of the
//! Planet repeated along x and z, but only one canonical address: the one whose x and z lie from 0
//! up to the Planet's size. The same goes for Chunks. The simulation stores, finds, loads and
//! edits Cells and Chunks by their canonical addresses, whichever address it is given.
//!
//! The focus, and everything the game draws and moves, stay in continuous local coordinates, so
//! nothing jumps at a seam: the copy of a Chunk to draw is the one [`Bounds::nearest`] the player.
//!
//! The vertical limits are the same for every world (`region.rs`).

use crate::cell::CellPos;
use crate::chunk::{CHUNK_SIZE, ChunkPos};

/// The most Chunks a Planet may span along x or z, which keeps every Cell address of a few laps
/// around it well within `i32`.
pub const MAX_WRAP_CHUNKS: u32 = 1 << 20;

/// How far the world reaches along x and z: without end, or around a Planet whose x and z wrap.
/// See the module documentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Bounds {
    /// How many Chunks the Planet spans along x and z, or `None` without end.
    wrap: Option<[i32; 2]>,
}

impl Bounds {
    /// Without end along x and z: every address is canonical.
    pub const INFINITE: Bounds = Bounds { wrap: None };

    /// A Planet `chunks_x` Chunks around along x and `chunks_z` along z: its canonical Cells run
    /// from 0 to `chunks_x × CHUNK_SIZE − 1` along x, and the same along z.
    ///
    /// # Panics
    ///
    /// If either is 0 or more than [`MAX_WRAP_CHUNKS`].
    pub const fn wrapped(chunks_x: u32, chunks_z: u32) -> Bounds {
        assert!(
            chunks_x >= 1 && chunks_x <= MAX_WRAP_CHUNKS,
            "a Planet spans from 1 to MAX_WRAP_CHUNKS Chunks along x"
        );
        assert!(
            chunks_z >= 1 && chunks_z <= MAX_WRAP_CHUNKS,
            "a Planet spans from 1 to MAX_WRAP_CHUNKS Chunks along z"
        );
        Bounds {
            wrap: Some([chunks_x as i32, chunks_z as i32]),
        }
    }

    /// How many Chunks the Planet spans along x and z, or `None` without end.
    pub const fn wrap_chunks(self) -> Option<[u32; 2]> {
        match self.wrap {
            Some([x, z]) => Some([x as u32, z as u32]),
            None => None,
        }
    }

    /// Whether x and z wrap.
    pub const fn is_wrapped(self) -> bool {
        self.wrap.is_some()
    }

    /// Whether an Active Region of `chunks` Chunks along x, y and z
    /// ([`SimSettings::active_region_chunks`](crate::SimSettings::active_region_chunks)) is no
    /// wider than the Planet along x and z, so it holds no Chunk twice. Without end, any is.
    pub fn fits_active_region(self, [x, _, z]: [u32; 3]) -> bool {
        self.wrap_chunks()
            .is_none_or(|[planet_x, planet_z]| x <= planet_x && z <= planet_z)
    }

    /// The canonical address of the Cell at `pos`. Its y stays as it is.
    #[inline]
    pub fn canonical_cell(self, pos: CellPos) -> CellPos {
        let Some([x, z]) = self.wrap else {
            return pos;
        };
        let size = CHUNK_SIZE as i32;
        CellPos::new(lift(pos.x, 0, x * size), pos.y, lift(pos.z, 0, z * size))
    }

    /// The canonical address of the Chunk at `chunk`. Its y stays as it is.
    #[inline]
    pub fn canonical_chunk(self, chunk: ChunkPos) -> ChunkPos {
        self.copy_from(chunk, ChunkPos::new(0, 0, 0))
    }

    /// The address of the Chunk at `chunk` that lies nearest the Chunk at `near`: along each axis
    /// that wraps, from half the Planet's size below `near` to just under half above it, so a
    /// Chunk exactly half the Planet away lies below. Its y stays as it is.
    ///
    /// The game draws each Chunk at the address nearest the player, so the copies it draws join
    /// up around them.
    pub fn nearest(self, chunk: ChunkPos, near: ChunkPos) -> ChunkPos {
        let Some([x, z]) = self.wrap else {
            return chunk;
        };
        let from = ChunkPos::new(near.x - x / 2, near.y, near.z - z / 2);
        self.copy_from(chunk, from)
    }

    /// The address of the Chunk at `chunk` that lies, along each axis that wraps, at or above
    /// `from`'s and less than the Planet's size above it. Its y stays as it is.
    pub(crate) fn copy_from(self, chunk: ChunkPos, from: ChunkPos) -> ChunkPos {
        let Some([x, z]) = self.wrap else {
            return chunk;
        };
        ChunkPos::new(lift(chunk.x, from.x, x), chunk.y, lift(chunk.z, from.z, z))
    }
}

/// The sandbox's: without end.
impl Default for Bounds {
    fn default() -> Self {
        Self::INFINITE
    }
}

/// Of the coordinates `at` plus or minus whole multiples of `size`, the one from `from` to
/// `from + size − 1`.
#[inline]
fn lift(at: i32, from: i32, size: i32) -> i32 {
    from + (at - from).rem_euclid(size)
}
