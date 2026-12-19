use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy::prelude::*;
use sim::{ActiveRegion, Bounds, CHUNK_SIZE, Cell, CellPos, ChunkPos};

/// The game's copy of every Chunk within render distance of the focus, as of the latest Tick the
/// simulation has sent (ADR 0003: up to one Tick old). The sim bridge fills it early in each
/// frame, so every system after that sees the same state.
///
/// A loaded Chunk that has held nothing but Vacuum since it was generated isn't listed, and
/// neither is a Chunk that hasn't finished loading. Both read as `None`.
///
/// It also records which Chunks changed during the current frame, for renderers to read: see
/// [`changed`](Self::changed) and [`removed`](Self::removed), and what each changed one held as
/// the frame began: see [`frame_start`](Self::frame_start). And it keeps each Chunk's snapshot
/// from one Tick before the latest, so renderers can blend from one to the other (ADR 0007): see
/// [`previous_chunk`](Self::previous_chunk).
///
/// On a Planet whose x and z wrap ([`bounds`](Self::bounds)), it lists each Chunk by its
/// canonical address, and finds Chunks and Cells by any of their addresses, so the player, the
/// tools and the meshers can all look around in continuous local coordinates.
#[derive(Resource, Default)]
pub struct WorldView {
    bounds: Bounds,
    chunks: HashMap<ChunkPos, Arc<[Cell]>>,
    changed: HashSet<ChunkPos>,
    removed: HashSet<ChunkPos>,
    /// The Cells each Chunk that changed this frame had as the frame began: `None` for one that
    /// wasn't in the view then.
    frame_start: HashMap<ChunkPos, Option<Arc<[Cell]>>>,
    /// The Cells each Chunk had before it was last replaced, stamped with how many Ticks had
    /// finished then.
    previous: HashMap<ChunkPos, (Arc<[Cell]>, u64)>,
    /// How many Ticks have finished since the view began: one per [`finish_tick`](Self::finish_tick).
    ticks: u64,
    active_region: Option<ActiveRegion>,
}

impl WorldView {
    /// An empty view of a world reaching as far along x and z as `bounds` say.
    pub fn new(bounds: Bounds) -> Self {
        Self {
            bounds,
            ..default()
        }
    }

    /// How far the world reaches along x and z.
    pub fn bounds(&self) -> Bounds {
        self.bounds
    }

    /// The Cells of the Chunk at `pos`, by any of its addresses, in the order
    /// `sim::Simulation::chunk_cells` lists them.
    pub fn chunk(&self, pos: ChunkPos) -> Option<&Arc<[Cell]>> {
        self.chunks.get(&self.bounds.canonical_chunk(pos))
    }

    /// The Cells of the Chunk at `pos` one Tick before [`chunk`](Self::chunk), by any of its
    /// addresses: the snapshot it replaced, if that happened since the Tick before last;
    /// otherwise the same as now. `None` if the Chunk isn't in the view.
    ///
    /// A Chunk updated during Tick N (between the Reports of Ticks N − 1 and N) keeps its
    /// previous snapshot until the Report of Tick N + 1. A Chunk that only entered the view has
    /// none.
    pub fn previous_chunk(&self, pos: ChunkPos) -> Option<&Arc<[Cell]>> {
        let pos = self.bounds.canonical_chunk(pos);
        match self.previous.get(&pos) {
            Some((cells, stamp)) if stamp + 1 >= self.ticks => Some(cells),
            _ => self.chunks.get(&pos),
        }
    }

    /// The Cell at `pos`, by any of its addresses, or `None` if its Chunk isn't in the view.
    pub fn cell(&self, pos: CellPos) -> Option<Cell> {
        let (chunk, index) = locate(pos);
        self.chunk(chunk).map(|cells| cells[index])
    }

    /// Every Chunk in the view, by its canonical address, in no particular order.
    pub fn chunks(&self) -> impl Iterator<Item = (ChunkPos, &Arc<[Cell]>)> {
        self.chunks.iter().map(|(&pos, cells)| (pos, cells))
    }

    /// The Active Region, as the simulation last reported it. `None` until it first does, early
    /// in the first frames.
    pub fn active_region(&self) -> Option<ActiveRegion> {
        self.active_region
    }

    /// How many Chunks are in the view.
    pub fn len(&self) -> usize {
        self.chunks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    /// Chunks that entered the view, or whose Cells changed, this frame, by their canonical
    /// addresses. Each is in the view.
    pub fn changed(&self) -> &HashSet<ChunkPos> {
        &self.changed
    }

    /// Chunks that left the view this frame, by their canonical addresses. None of them is in the
    /// view.
    pub fn removed(&self) -> &HashSet<ChunkPos> {
        &self.removed
    }

    /// The Cells the Chunk at `pos`, by any of its addresses, had as this frame began, if it
    /// [`changed`](Self::changed) this frame: however many times it was replaced since, what it
    /// replaced first. `None` if it didn't change, or entered the view this frame.
    pub fn frame_start(&self, pos: ChunkPos) -> Option<&Arc<[Cell]>> {
        self.frame_start
            .get(&self.bounds.canonical_chunk(pos))
            .and_then(Option::as_ref)
    }

    /// Whether any Chunk changed or left the view this frame.
    pub(crate) fn has_changes(&self) -> bool {
        !self.changed.is_empty() || !self.removed.is_empty()
    }

    /// Starts a new frame's record of changes.
    pub(crate) fn clear_changes(&mut self) {
        self.changed.clear();
        self.removed.clear();
        self.frame_start.clear();
    }

    /// Adds the Chunk at `pos`, its canonical address, or replaces its Cells, keeping those it
    /// replaces as its previous snapshot.
    pub(crate) fn insert(&mut self, pos: ChunkPos, cells: Arc<[Cell]>) {
        debug_assert_eq!(cells.len(), CHUNK_SIZE.pow(3));
        debug_assert_eq!(pos, self.bounds.canonical_chunk(pos));
        let replaced = self.chunks.insert(pos, cells);
        self.frame_start
            .entry(pos)
            .or_insert_with(|| replaced.clone());
        if let Some(replaced) = replaced {
            self.previous.insert(pos, (replaced, self.ticks));
        }
        self.removed.remove(&pos);
        self.changed.insert(pos);
    }

    /// Records that the simulation finished a Tick: snapshots replaced before the previous Tick
    /// no longer count as previous, and are dropped.
    pub(crate) fn finish_tick(&mut self) {
        self.ticks += 1;
        let ticks = self.ticks;
        self.previous.retain(|_, (_, stamp)| *stamp + 1 >= ticks);
    }

    /// Records where the Active Region now is.
    pub(crate) fn set_active_region(&mut self, region: ActiveRegion) {
        self.active_region = Some(region);
    }

    /// Takes the Chunk at `pos`, its canonical address, out of the view.
    pub(crate) fn remove(&mut self, pos: ChunkPos) {
        self.previous.remove(&pos);
        if self.chunks.remove(&pos).is_some() {
            self.changed.remove(&pos);
            self.removed.insert(pos);
            // Back in the view this frame, it will have entered it.
            self.frame_start.insert(pos, None);
        }
    }
}

/// Splits a world position into the Chunk containing it and the Cell's index within that Chunk:
/// x fastest, then z, then y, as `sim::Simulation::chunk_cells` lists them.
pub(crate) fn locate(pos: CellPos) -> (ChunkPos, usize) {
    let chunk = ChunkPos::of(pos);
    let origin = chunk.origin();
    let local = |cell: i32, origin: i32| (cell - origin) as usize;
    let (x, y, z) = (
        local(pos.x, origin.x),
        local(pos.y, origin.y),
        local(pos.z, origin.z),
    );
    (chunk, (y * CHUNK_SIZE + z) * CHUNK_SIZE + x)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Chunk of nothing but `cell`.
    fn chunk_of(cell: Cell) -> Arc<[Cell]> {
        Arc::from(vec![cell; CHUNK_SIZE.pow(3)])
    }

    #[test]
    fn a_replaced_chunk_shows_its_previous_cells_until_a_tick_passes_without_change() {
        let pos = ChunkPos::new(0, 0, 0);
        let (a, b) = (chunk_of(Cell::VACUUM), chunk_of(Cell::VACUUM));
        let mut view = WorldView::default();
        // Both arrive during one Tick, before its Report.
        view.insert(pos, Arc::clone(&a));
        view.insert(pos, Arc::clone(&b));
        assert!(Arc::ptr_eq(view.previous_chunk(pos).unwrap(), &a));
        // Its Report: B is the latest snapshot, and A the one a Tick before it.
        view.finish_tick();
        assert!(Arc::ptr_eq(view.previous_chunk(pos).unwrap(), &a));
        // A Tick that leaves it as it was: B is its snapshot a Tick ago too.
        view.finish_tick();
        assert!(Arc::ptr_eq(view.previous_chunk(pos).unwrap(), &b));
    }

    #[test]
    fn a_chunk_inserted_once_has_itself_as_previous() {
        let pos = ChunkPos::new(0, 0, 0);
        let a = chunk_of(Cell::VACUUM);
        let mut view = WorldView::default();
        view.insert(pos, Arc::clone(&a));
        assert!(Arc::ptr_eq(view.previous_chunk(pos).unwrap(), &a));
        view.finish_tick();
        assert!(Arc::ptr_eq(view.previous_chunk(pos).unwrap(), &a));
    }

    #[test]
    fn a_chunk_changed_this_frame_keeps_the_cells_it_began_the_frame_with() {
        let pos = ChunkPos::new(0, 0, 0);
        let (a, b, c) = (
            chunk_of(Cell::VACUUM),
            chunk_of(Cell::VACUUM),
            chunk_of(Cell::VACUUM),
        );
        let mut view = WorldView::default();
        // It enters the view, and is replaced, in the same frame: it began the frame outside.
        view.insert(pos, Arc::clone(&a));
        view.insert(pos, Arc::clone(&b));
        assert!(view.frame_start(pos).is_none());
        // The next frame it changes twice, after an edit and after a Tick: it began it as B.
        view.clear_changes();
        assert!(view.frame_start(pos).is_none(), "it didn't change yet");
        view.insert(pos, Arc::clone(&c));
        view.insert(pos, Arc::clone(&a));
        assert!(Arc::ptr_eq(view.frame_start(pos).unwrap(), &b));
        // Leaving and coming back within a frame, it counts as having entered.
        view.clear_changes();
        view.remove(pos);
        view.insert(pos, Arc::clone(&b));
        assert!(view.frame_start(pos).is_none());
    }

    #[test]
    fn a_removed_chunk_has_no_previous() {
        let pos = ChunkPos::new(0, 0, 0);
        let mut view = WorldView::default();
        view.insert(pos, chunk_of(Cell::VACUUM));
        view.insert(pos, chunk_of(Cell::VACUUM));
        view.remove(pos);
        assert!(view.previous_chunk(pos).is_none());
        // Back in the view, it starts with no history.
        let again = chunk_of(Cell::VACUUM);
        view.insert(pos, Arc::clone(&again));
        assert!(Arc::ptr_eq(view.previous_chunk(pos).unwrap(), &again));
    }
}
