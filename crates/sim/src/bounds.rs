//! How far the world reaches (`docs/plans/26-wrapped-planet.md`,
//! `docs/plans/27-wrapped-simulation.md`).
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
//! # Vertical limits
//!
//! Every world also has a bottom and a top (`region.rs`): the sandbox's are
//! [`WORLD_BOTTOM_Y`] and [`WORLD_TOP_Y`], and a Planet may have its own
//! ([`Bounds::with_vertical_limits`]). No Chunk beyond them is ever loaded. The ceiling is sealed:
//! gas that rises to the top layer gathers there and stays. A Planet's bottom layer may be a floor
//! ([`Bounds::with_floor`]), which no Edit changes. Its Cells are whatever the world's source
//! generates there: the prototype Planet's is a solid that conducts no heat and never transitions.

use crate::cell::CellPos;
use crate::chunk::{CHUNK_SIZE, ChunkPos};
use crate::region::{WORLD_BOTTOM_Y, WORLD_TOP_Y};

/// The most Chunks a Planet may span along x or z, which keeps every Cell address of a few laps
/// around it well within `i32`.
pub const MAX_WRAP_CHUNKS: u32 = 1 << 20;

const SIZE: i32 = CHUNK_SIZE as i32;

/// How far the world reaches: along x and z without end, or around a Planet whose x and z wrap;
/// and from its bottom layer up to its top one. See the module documentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Bounds {
    /// How many Chunks the Planet spans along x and z, or `None` without end.
    wrap: Option<[i32; 2]>,
    /// The y of the bottom layer of Cells, and the y just above the top one. Both are Chunk
    /// borders.
    bottom_y: i32,
    top_y: i32,
    /// Whether the bottom layer is a floor that no Edit changes.
    floor: bool,
}

impl Bounds {
    /// Without end along x and z, so every address is canonical, from [`WORLD_BOTTOM_Y`] up to
    /// [`WORLD_TOP_Y`]: the sandbox's.
    pub const INFINITE: Bounds = Bounds {
        wrap: None,
        bottom_y: WORLD_BOTTOM_Y,
        top_y: WORLD_TOP_Y,
        floor: false,
    };

    /// A Planet `chunks_x` Chunks around along x and `chunks_z` along z: its canonical Cells run
    /// from 0 to `chunks_x × CHUNK_SIZE − 1` along x, and the same along z. Its vertical limits
    /// are the sandbox's until [`with_vertical_limits`](Self::with_vertical_limits) says
    /// otherwise.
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
            ..Self::INFINITE
        }
    }

    /// These bounds with their bottom layer of Cells at `bottom_y`, and their top layer just
    /// below `top_y`.
    ///
    /// # Panics
    ///
    /// Unless both are multiples of `CHUNK_SIZE`, with `bottom_y` below `top_y`.
    pub const fn with_vertical_limits(self, bottom_y: i32, top_y: i32) -> Bounds {
        assert!(
            bottom_y % SIZE == 0 && top_y % SIZE == 0,
            "vertical limits lie on Chunk borders"
        );
        assert!(bottom_y < top_y, "the bottom lies below the top");
        Bounds {
            bottom_y,
            top_y,
            ..self
        }
    }

    /// These bounds with a floor on their bottom layer: no Edit digs, overwrites or warms a Cell
    /// there ([`Simulation::apply`](crate::Simulation::apply)).
    pub const fn with_floor(self) -> Bounds {
        Bounds {
            floor: true,
            ..self
        }
    }

    /// The y of the bottom layer of Cells.
    pub const fn bottom_y(self) -> i32 {
        self.bottom_y
    }

    /// The y just above the top layer of Cells. The ceiling above it is sealed: gas in the top
    /// layer stays there.
    pub const fn top_y(self) -> i32 {
        self.top_y
    }

    /// The y of the floor, the bottom layer, if there is one.
    pub const fn floor_y(self) -> Option<i32> {
        if self.floor {
            Some(self.bottom_y)
        } else {
            None
        }
    }

    /// Whether the Chunk layer at `chunk_y` lies within the vertical limits, so its Chunks can be
    /// loaded.
    pub const fn holds_chunk_layer(self, chunk_y: i32) -> bool {
        chunk_y >= self.bottom_y / SIZE && chunk_y < self.top_y / SIZE
    }

    /// The Chunk layers within the vertical limits, from the bottom one to the top one.
    pub const fn chunk_layers(self) -> std::ops::RangeInclusive<i32> {
        self.bottom_y / SIZE..=self.top_y / SIZE - 1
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
        CellPos::new(lift(pos.x, 0, x * SIZE), pos.y, lift(pos.z, 0, z * SIZE))
    }

    /// Whether `pos` is its Cell's canonical address: the same as
    /// [`canonical_cell`](Self::canonical_cell) gives, without its division, so checks on every
    /// step of a pass stay cheap in development builds.
    #[inline]
    pub fn is_canonical_cell(self, pos: CellPos) -> bool {
        self.wrap
            .is_none_or(|[x, z]| (0..x * SIZE).contains(&pos.x) && (0..z * SIZE).contains(&pos.z))
    }

    /// The canonical address of the Cell one step from the Cell at `pos`, a canonical address, in
    /// direction `face`, a step of at most one Cell along each axis: across a seam, on its far
    /// side. Its y never wraps.
    ///
    /// This is [`canonical_cell`](Self::canonical_cell) for a neighbour, without its division:
    /// every pass finds neighbours this way, many times a Tick.
    #[inline]
    pub(crate) fn step(self, pos: CellPos, face: (i32, i32, i32)) -> CellPos {
        debug_assert!(
            self.is_canonical_cell(pos),
            "a step starts from a canonical address, not {pos:?}"
        );
        let next = pos.offset(face);
        let Some([x, z]) = self.wrap else {
            return next;
        };
        // One step past either edge comes back in at the other.
        let wrap = |at: i32, around: i32| {
            if at < 0 {
                at + around
            } else if at >= around {
                at - around
            } else {
                at
            }
        };
        CellPos::new(wrap(next.x, x * SIZE), next.y, wrap(next.z, z * SIZE))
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

/// The sandbox's: without end, between the sandbox's vertical limits.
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
