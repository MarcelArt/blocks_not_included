use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::bounds::Bounds;
use crate::cell::{Cell, CellPos};
use crate::checkpoint::{Checkpoint, CheckpointError, ChunkCheckpoint, ChunkContents};
use crate::chunk::{ActiveChunks, CHUNK_SIZE, CHUNK_VOLUME, Chunk, ChunkPos, fingerprint, locate};
use crate::edit::Edit;
use crate::element::{ElementError, ElementId, ElementTable};
use crate::region::{ActiveRegion, Placement};
use crate::settings::{SettingsError, SimSettings};
use crate::settled::TickStart;
use crate::transfer::FACES;
use crate::{gas, heat, liquid, loose, phase_transition};

/// Simulated time covered by one Tick.
pub(crate) const TICK_SECONDS: f32 = 0.2;

/// How many threads a Tick is split across unless [`Simulation::set_threads`] says otherwise.
/// The game's Bevy task pools share the machine (`docs/plans/BEVY-0.20-NOTES.md`), so the
/// simulation keeps to a few threads of its own.
const DEFAULT_THREADS: usize = 3;

/// The stages of a Tick, in the order they run. Each one plans from the state at its own start
/// and keeps every gram, so between two of them the simulation is in a valid state, and Edits may
/// apply there (ADR 0008).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Heat,
    GasLayeringAndDisplacement,
    GasSpreading,
    Liquid,
    LooseTransitionsAndSettling,
}

const STAGES: [Stage; 5] = [
    Stage::Heat,
    Stage::GasLayeringAndDisplacement,
    Stage::GasSpreading,
    Stage::Liquid,
    Stage::LooseTransitionsAndSettling,
];

/// A Tick partway done: the Chunks awake as it began, and how many of its stages have run.
struct TickInProgress {
    start: TickStart,
    stages_run: usize,
}

/// Where new Chunks come from: the world generator, or a test's own.
pub trait ChunkSource: Send {
    /// The Cells of the Chunk at `chunk`, which the simulation has never loaded: `CHUNK_SIZE³` of
    /// them, in the order [`Simulation::chunk_cells`] lists them.
    ///
    /// The simulation asks for each Chunk at most once, by its canonical address, and only for
    /// Chunks within the world's vertical limits ([`Bounds::bottom_y`] up to [`Bounds::top_y`]).
    fn generate(&self, chunk: ChunkPos) -> Vec<Cell>;
}

/// The source behind [`Simulation::new`]: every Chunk is all Vacuum.
struct VacuumSource;

impl ChunkSource for VacuumSource {
    fn generate(&self, _: ChunkPos) -> Vec<Cell> {
        vec![Cell::VACUUM; CHUNK_VOLUME]
    }
}

/// A summary of the simulation's state, for the debug panel and the log.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SimStats {
    /// How many Ticks have run.
    pub tick_count: u64,
    /// Stored Chunks in the Active Region: `awake_chunks + settled_chunks`. A Chunk that has held
    /// nothing but Vacuum since it was loaded needs no storage, and isn't counted.
    pub active_chunks: usize,
    /// Active Chunks that the next Tick simulates.
    pub awake_chunks: usize,
    /// Settled Chunks (`CONTEXT.md`), which the next Tick skips.
    pub settled_chunks: usize,
    /// Stored Dormant Chunks (`CONTEXT.md`): loaded, but outside the Active Region, so their time
    /// is stopped.
    pub dormant_chunks: usize,
    /// The Mass of every Cell in the world added together.
    pub total_mass_grams: u64,
}

/// The whole simulated world.
///
/// Only the Active Region (`CONTEXT.md`) is simulated: a box of Chunks around the focus, which
/// [`focus_on`](Self::focus_on) moves. A Chunk entering it is loaded, from memory if it was loaded
/// before and from the [`ChunkSource`] otherwise. Chunks outside it are Dormant: their time is
/// stopped, and the Active Region's edge is sealed, so no Mass or heat crosses into them
/// (ADR 0001). A Cell in a Chunk that isn't loaded reads as Vacuum.
///
/// Between Ticks, [`checkpoint`](Self::checkpoint) captures it, and [`restore`](Self::restore)
/// builds a simulation from a checkpoint that carries on exactly as it would have.
///
/// Its world goes on without end along x and z, or wraps around a Planet
/// ([`with_bounds`](Self::with_bounds)). On a Planet, every method that takes a Cell's or a
/// Chunk's position takes any of its addresses, and finds the one Cell or Chunk stored by its
/// canonical address (`bounds.rs`). The focus stays where it is sent, in continuous local
/// coordinates, and the Active Region follows it there.
pub struct Simulation {
    elements: ElementTable,
    settings: SimSettings,
    bounds: Bounds,
    source: Box<dyn ChunkSource>,
    /// The stored Chunks of the Active Region, which every phenomenon works on.
    active: ActiveChunks,
    /// The stored Dormant Chunks.
    dormant: HashMap<ChunkPos, Chunk>,
    /// Chunks the source generated as nothing but Vacuum. They count as loaded without being
    /// stored until something enters them, so this may also list some that are stored by now.
    vacuum_only: HashSet<ChunkPos>,
    focus: CellPos,
    /// Where the Active Region's box sits; it follows the focus.
    placement: Placement,
    /// How many Ticks have run; seeds the flow tie-breaks.
    ticks: u64,
    /// Chunks loaded with something in them, or in which a Cell has changed, since the last call
    /// to `take_changed_chunks`.
    changed: BTreeSet<ChunkPos>,
    /// How many threads a Tick is split across.
    threads: usize,
    /// The threads themselves, started by the first Tick.
    pool: Option<rayon::ThreadPool>,
    /// The Tick begun and not yet finished, if any.
    in_progress: Option<TickInProgress>,
}

impl Simulation {
    /// A world of nothing but Vacuum.
    pub fn new(elements: ElementTable) -> Self {
        Self::with_source(elements, Box::new(VacuumSource))
    }

    /// A world without end along x and z, whose Chunks come from `source`. The Active Region
    /// around the default focus, the origin, is loaded straight away.
    pub fn with_source(elements: ElementTable, source: Box<dyn ChunkSource>) -> Self {
        Self::with_bounds(elements, source, Bounds::INFINITE)
    }

    /// A world reaching as far as `bounds` say, whose Chunks come from `source`, which is asked
    /// for each Chunk by its canonical address. The Active Region around the default focus, the
    /// origin, is loaded straight away.
    ///
    /// Where the Active Region straddles a seam, a Tick moves Mass and heat across it as across
    /// any other face (`docs/plans/27-wrapped-simulation.md`).
    ///
    /// # Panics
    ///
    /// If the default Active Region, 4 Chunks along x and z, is wider than the Planet.
    pub fn with_bounds(
        elements: ElementTable,
        source: Box<dyn ChunkSource>,
        bounds: Bounds,
    ) -> Self {
        let settings = SimSettings::default();
        assert!(
            bounds.fits_active_region(settings.active_region_chunks),
            "the default Active Region is wider than {bounds:?}"
        );
        let focus = CellPos::new(0, 0, 0);
        let placement = Placement::around(focus, settings.active_region_chunks);
        let mut sim = Self {
            elements,
            settings,
            bounds,
            source,
            active: ActiveChunks::new(ActiveRegion::EMPTY),
            dormant: HashMap::new(),
            vacuum_only: HashSet::new(),
            focus,
            placement,
            ticks: 0,
            changed: BTreeSet::new(),
            threads: DEFAULT_THREADS,
            pool: None,
            in_progress: None,
        };
        sim.move_region(placement.region(bounds));
        sim
    }

    /// The simulation `checkpoint` captured, restored with `elements` and `settings` as its rules
    /// and `source` for every Chunk the checkpoint leaves to it. Given the rules and the source
    /// the checkpoint was captured with, it carries on exactly as the captured simulation would
    /// have. Every stored Chunk counts as changed, for [`take_changed_chunks`](Self::take_changed_chunks).
    ///
    /// Dormant Chunks the source can regenerate aren't in a checkpoint, so they load from the
    /// source when they are needed. Until then, they are missing from
    /// [`stats`](Self::stats)' Dormant Chunks and total Mass, and their Cells read as Vacuum.
    ///
    /// `elements` must hold every Element the checkpoint names, at the same position, and may
    /// append more, as [`replace_elements`](Self::replace_elements) allows. Like
    /// [`new`](Self::new), this doesn't [validate](ElementTable::validate) the table.
    pub fn restore(
        elements: ElementTable,
        settings: SimSettings,
        source: Box<dyn ChunkSource>,
        checkpoint: Checkpoint,
    ) -> Result<Self, CheckpointError> {
        Self::restore_with_bounds(elements, settings, source, checkpoint, Bounds::INFINITE)
    }

    /// Restores the checkpoint in its original local frame, under the saved world geometry.
    pub fn restore_with_bounds(
        elements: ElementTable,
        settings: SimSettings,
        source: Box<dyn ChunkSource>,
        checkpoint: Checkpoint,
        bounds: Bounds,
    ) -> Result<Self, CheckpointError> {
        settings.validate().map_err(CheckpointError::Settings)?;
        elements
            .check_holds(checkpoint.element_positions())
            .map_err(CheckpointError::Elements)?;
        if checkpoint.placement_chunks != settings.active_region_chunks {
            return Err(CheckpointError::RegionSize {
                checkpoint: checkpoint.placement_chunks,
                settings: settings.active_region_chunks,
            });
        }
        let placement = Placement::at(checkpoint.placement_min, checkpoint.placement_chunks);
        if placement.follow(checkpoint.focus) != placement {
            return Err(CheckpointError::RegionAwayFromFocus {
                focus: checkpoint.focus,
                placement_min: checkpoint.placement_min,
            });
        }
        if !bounds.fits_active_region(settings.active_region_chunks) {
            return Err(CheckpointError::RegionTooWide);
        }
        let region = placement.region(bounds);
        checkpoint.validate_chunks(region)?;

        let mut sim = Self {
            elements,
            settings,
            bounds,
            source,
            active: ActiveChunks::new(region),
            dormant: HashMap::new(),
            vacuum_only: HashSet::new(),
            focus: checkpoint.focus,
            placement,
            ticks: checkpoint.tick_count,
            changed: BTreeSet::new(),
            threads: DEFAULT_THREADS,
            pool: None,
            in_progress: None,
        };
        for (pos, listed) in checkpoint.chunks {
            if bounds
                .floor_y()
                .is_some_and(|y| pos.y == y / CHUNK_SIZE as i32)
                && !matches!(listed.contents, ChunkContents::Generated)
            {
                // Cells are stored in horizontal layers, starting at the bottom.
                let generated = sim.source.generate(pos);
                let floor = &generated[..CHUNK_SIZE * CHUNK_SIZE];
                let matches = match &listed.contents {
                    ChunkContents::Cells(cells) => cells[..floor.len()] == *floor,
                    ChunkContents::Vacuum => floor.iter().all(|cell| *cell == Cell::VACUUM),
                    ChunkContents::Generated => unreachable!(),
                };
                if !matches {
                    return Err(CheckpointError::ChangedFloor { chunk: pos });
                }
            }
            let mut chunk = match listed.contents {
                ChunkContents::Generated => sim
                    .generate_cells(pos)
                    .map_or_else(Chunk::new, Chunk::generated),
                ChunkContents::Vacuum => Chunk::restored(vec![Cell::VACUUM; CHUNK_VOLUME]),
                ChunkContents::Cells(cells) => Chunk::restored(cells),
            };
            chunk.settled = listed.settled;
            sim.changed.insert(pos);
            if region.contains(pos) {
                sim.active.insert(pos, chunk);
            } else {
                sim.dormant.insert(pos, chunk);
            }
        }
        for pos in region.chunks() {
            if !sim.active.contains_key(&pos) {
                if sim.generate_cells(pos).is_some() {
                    return Err(CheckpointError::MissingChunk { chunk: pos });
                }
                sim.vacuum_only.insert(pos);
            }
        }
        Ok(sim)
    }

    /// Captures the simulation as it stands, between Ticks, for [`restore`](Self::restore).
    ///
    /// It holds the Cells of every Chunk that has changed since it was loaded, by Ticks or by
    /// Edits, active or Dormant, unless it has come back to exactly what the source generates. A
    /// Chunk that holds nothing but Vacuum, where the source generates something else, holds no
    /// Cells but [`ChunkContents::Vacuum`]. It holds no Cells of any other Chunk.
    ///
    /// [`take_changed_chunks`](Self::take_changed_chunks) doesn't affect it.
    pub fn checkpoint(&self) -> Checkpoint {
        self.assert_between_ticks("checkpoint");
        let mut chunks = BTreeMap::new();
        for (&pos, chunk) in self.active.iter() {
            let listed = ChunkCheckpoint {
                contents: self.contents(pos, chunk),
                settled: chunk.settled,
            };
            chunks.insert(pos, listed);
        }
        for (&pos, chunk) in &self.dormant {
            let contents = self.contents(pos, chunk);
            if contents != ChunkContents::Generated {
                // Whether a Dormant Chunk was Settled doesn't matter: it wakes as it enters the
                // Active Region.
                let listed = ChunkCheckpoint {
                    contents,
                    settled: false,
                };
                chunks.insert(pos, listed);
            }
        }
        Checkpoint {
            element_names: self
                .elements
                .iter()
                .map(|(_, element)| element.name.clone())
                .collect(),
            focus: self.focus,
            placement_min: self.placement.min(),
            placement_chunks: self.placement.size(),
            tick_count: self.ticks,
            // Retired in step 56: gas no longer leaves the world.
            mass_lost_to_space_grams: 0,
            chunks,
        }
    }

    /// The Element table the simulation runs with.
    pub fn elements(&self) -> &ElementTable {
        &self.elements
    }

    /// Replaces the tuning values, which take effect from the next Tick, and wakes every Chunk,
    /// since a Chunk at rest under the old values may not be under the new ones. A new Active
    /// Region size takes effect at once, with the box best centred on the focus.
    ///
    /// Rejects settings that fail [`SimSettings::validate`], or whose Active Region is wider than
    /// the Planet along x or z, keeping the previous ones.
    pub fn set_settings(&mut self, settings: SimSettings) -> Result<(), SettingsError> {
        self.assert_between_ticks("set_settings");
        settings.validate()?;
        if !self
            .bounds
            .fits_active_region(settings.active_region_chunks)
        {
            let [planet_x, _] =
                (self.bounds.wrap_chunks()).expect("only a Planet can be too narrow");
            let [along_x, _, along_z] = settings.active_region_chunks;
            let (value, allowed) = if along_x > planet_x {
                (along_x, "no more than the Planet's size along x")
            } else {
                (along_z, "no more than the Planet's size along z")
            };
            return Err(SettingsError {
                setting: "active_region_chunks",
                value: f64::from(value),
                allowed,
            });
        }
        let resized = settings.active_region_chunks != self.settings.active_region_chunks;
        self.settings = settings;
        for chunk in self.active.values_mut() {
            chunk.settled = false;
        }
        if resized {
            self.placement = Placement::around(self.focus, self.settings.active_region_chunks);
            self.move_region(self.placement.region(self.bounds));
        }
        Ok(())
    }

    pub fn settings(&self) -> &SimSettings {
        &self.settings
    }

    /// Replaces the Element table, which takes effect from the next Tick, and wakes every Chunk,
    /// since a Chunk at rest under the old properties may not be under the new ones.
    ///
    /// Cells store their Element as an [`ElementId`], its position in the table. So `elements`
    /// must hold every Element of the current table, under the same name and at the same
    /// position; it may change their properties, and append new Elements after them. Otherwise it
    /// is rejected with [`ElementError::MissingElement`] or [`ElementError::ElementMoved`], and
    /// the current table stays.
    ///
    /// Like [`new`](Self::new), this doesn't [validate](ElementTable::validate) the table.
    pub fn replace_elements(&mut self, elements: ElementTable) -> Result<(), ElementError> {
        self.assert_between_ticks("replace_elements");
        self.elements.check_replacement(&elements)?;
        self.elements = elements;
        for chunk in self.active.values_mut() {
            chunk.settled = false;
        }
        Ok(())
    }

    /// Sets how many threads each Tick is split across, from the next Tick on; 0 counts as 1.
    /// The default is 3.
    ///
    /// A Tick gives exactly the same result whatever the number of threads.
    pub fn set_threads(&mut self, threads: usize) {
        let threads = threads.max(1);
        if threads != self.threads {
            self.threads = threads;
            self.pool = None;
        }
    }

    /// How many threads each Tick is split across.
    pub fn threads(&self) -> usize {
        self.threads
    }

    /// Moves the focus of the Active Region to `pos`, such as the player's Cell. The Active
    /// Region follows with hysteresis (see `region.rs`), so walking back and forth doesn't shift
    /// it. Chunks entering it are loaded and woken; Chunks leaving it become Dormant.
    ///
    /// On a Planet, `pos` stays as it is, in continuous local coordinates, and the Active
    /// Region's box follows it there, across seams and laps.
    pub fn focus_on(&mut self, pos: CellPos) {
        self.assert_between_ticks("focus_on");
        self.focus = pos;
        self.placement = self.placement.follow(pos);
        self.move_region(self.placement.region(self.bounds));
    }

    /// The focus of the Active Region, as [`focus_on`](Self::focus_on) last moved it. It starts
    /// at the origin.
    pub fn focus(&self) -> CellPos {
        self.focus
    }

    pub fn active_region(&self) -> ActiveRegion {
        self.active.region
    }

    /// How far the world reaches.
    pub fn bounds(&self) -> Bounds {
        self.bounds
    }

    /// Loads the Chunk at `chunk` without making it active, for render distance: outside the
    /// Active Region it is Dormant. Does nothing if it is loaded already, or if it lies outside
    /// the world's vertical limits.
    pub fn load(&mut self, chunk: ChunkPos) {
        let chunk = self.bounds.canonical_chunk(chunk);
        if self.bounds.holds_chunk_layer(chunk.y)
            && !self.is_loaded(chunk)
            && let Some(loaded) = self.generate(chunk)
        {
            // Every Chunk of the Active Region is loaded already, so this one is Dormant.
            self.dormant.insert(chunk, loaded);
        }
    }

    /// Overwrites the Cell at `pos`, for tests and world generation, and wakes its Chunk.
    ///
    /// A Chunk that was never loaded is loaded first. In a Dormant Chunk the change is stored, and
    /// takes effect once the Chunk is active. Outside the world's vertical limits, where no Chunk
    /// is ever loaded, nothing happens.
    pub fn set(&mut self, pos: CellPos, cell: Cell) {
        let (chunk_pos, index) = self.locate(pos);
        let Some(chunk) = self.stored_mut(chunk_pos) else {
            return;
        };
        let changed = chunk.cells[index] != cell;
        chunk.write(index, cell);
        chunk.settled = false;
        if changed {
            self.changed.insert(chunk_pos);
        }
    }

    /// Applies `edit` straight away, and says whether it did. The game calls this between Ticks,
    /// or between two stages of a Tick in progress ([`begin_tick`](Self::begin_tick)), where the
    /// stages still to run see the change.
    /// Like [`set`](Self::set), an Edit to a Dormant Chunk takes effect once the Chunk is active.
    ///
    /// An Edit to a Planet's floor ([`Bounds::floor_y`]), by any address, is refused: nothing
    /// changes, and this returns `false`.
    pub fn apply(&mut self, edit: Edit) -> bool {
        let pos = edit.pos();
        if self.bounds.floor_y() == Some(pos.y) {
            return false;
        }
        let cell = edit.result(self.get(pos));
        self.set(pos, cell);
        true
    }

    /// Places a solid, moving any fluid out first. On failure every Cell stays as it was.
    pub fn place_solid(&mut self, pos: CellPos, solid: Cell) -> bool {
        if self.elements.id_at(solid.element.index()) != Some(solid.element)
            || self.elements.get(solid.element).phase != crate::Phase::Solid
        {
            return false;
        }
        crate::player_displacement::replace(self, self.ticks, pos, solid)
    }

    /// Emits a breath at head height. On failure every Cell stays as it was.
    pub fn exhale(&mut self, head: CellPos, grams: u32, temperature_k: f32) -> bool {
        let Some(element) = self.elements.id_of("Carbon Dioxide") else {
            return false;
        };
        if self.elements.get(element).phase != crate::Phase::Gas {
            return false;
        }
        crate::player_displacement::replace(
            self,
            self.ticks,
            head,
            Cell {
                element,
                mass_grams: grams,
                temperature_k,
            },
        )
    }

    /// Runs the player's body for one Tick against the Cells as they stand: it exchanges heat with
    /// the Cells `contacts` name, breathes at the head when a breath is due, and loses health to
    /// whatever harms it (`physiology.rs`). Call it once after each [`tick`](Self::tick).
    ///
    /// Only Cells of the Active Region, off a Planet's floor, are touched. The Mass of every Cell
    /// plus [`Vitals::pending_exhale_grams`] stays the same.
    pub fn advance_body(
        &mut self,
        vitals: &mut crate::Vitals,
        contacts: &crate::BodyContacts,
        rules: &crate::Physiology,
    ) -> crate::BodyTick {
        crate::physiology::advance(self, vitals, contacts, rules)
    }

    /// The Cell at `pos`. A Cell in a Chunk that isn't loaded reads as Vacuum.
    pub fn get(&self, pos: CellPos) -> Cell {
        let (chunk, index) = self.locate(pos);
        self.stored(chunk)
            .map_or(Cell::VACUUM, |chunk| chunk.cells[index])
    }

    /// The Cells of the loaded Chunk at `chunk`, or `None` if it isn't loaded or has held nothing
    /// but Vacuum since it was.
    ///
    /// There are `CHUNK_SIZE³` of them, x fastest, then z, then y: the Cell at
    /// `chunk.origin()` offset by `(x, y, z)` is at index `(y × CHUNK_SIZE + z) × CHUNK_SIZE + x`.
    pub fn chunk_cells(&self, chunk: ChunkPos) -> Option<&[Cell]> {
        self.stored(chunk).map(|chunk| &*chunk.cells)
    }

    /// The Mass of every Cell in the world added together.
    pub fn total_mass_grams(&self) -> u64 {
        self.active
            .values()
            .chain(self.dormant.values())
            .map(Chunk::mass_grams)
            .sum()
    }

    /// Every Chunk loaded with something in it, or in which any Cell has changed, since the last
    /// call, sorted by x, then y, then z. The list starts empty again afterwards.
    pub fn take_changed_chunks(&mut self) -> Vec<ChunkPos> {
        std::mem::take(&mut self.changed).into_iter().collect()
    }

    pub fn stats(&self) -> SimStats {
        let settled_chunks = self.active.values().filter(|chunk| chunk.settled).count();
        SimStats {
            tick_count: self.ticks,
            active_chunks: self.active.len(),
            awake_chunks: self.active.len() - settled_chunks,
            settled_chunks,
            dormant_chunks: self.dormant.len(),
            total_mass_grams: self.total_mass_grams(),
        }
    }

    /// Advances the Active Region by one Tick: all its stages, with nothing in between (see
    /// [`begin_tick`](Self::begin_tick)). Dormant Chunks don't change. No Mass leaves the world:
    /// its ceiling is sealed, so gas that rises to the top layer gathers there (`gas.rs`).
    pub fn tick(&mut self) {
        self.begin_tick();
        while !self.advance_tick() {}
    }

    /// Starts a Tick, recording which Chunks are awake as it begins. Run its stages with
    /// [`advance_tick`](Self::advance_tick), in this order:
    ///
    /// 1. heat;
    /// 2. gas layering and Displacement;
    /// 3. gas spreading;
    /// 4. liquid;
    /// 5. Loose solids falling into the room liquid left, then Phase Transitions, then deciding
    ///    which Chunks are Settled.
    ///
    /// Until the last one finishes, the Tick is in progress. Between two stages, Cells may change
    /// through [`apply`](Self::apply), [`set`](Self::set), [`place_solid`](Self::place_solid) and
    /// [`exhale`](Self::exhale): the change wakes its Chunk, and the stages still to run see it.
    /// [`checkpoint`](Self::checkpoint), [`focus_on`](Self::focus_on),
    /// [`set_settings`](Self::set_settings) and [`replace_elements`](Self::replace_elements)
    /// panic.
    ///
    /// # Panics
    ///
    /// If a Tick is in progress already.
    pub fn begin_tick(&mut self) {
        assert!(
            !self.is_mid_tick(),
            "a Tick begins once the one before it has finished"
        );
        let pool = thread_pool(&mut self.pool, self.threads);
        let (chunks, settings) = (&mut self.active, &self.settings);
        let start = pool.install(|| TickStart::record(chunks, settings));
        self.in_progress = Some(TickInProgress {
            start,
            stages_run: 0,
        });
    }

    /// Runs the next stage of the Tick in progress, and says whether that finished the Tick. Once
    /// it has, the Tick count has risen by one, and every Chunk the Tick changed is listed for
    /// [`take_changed_chunks`](Self::take_changed_chunks).
    ///
    /// # Panics
    ///
    /// If no Tick is in progress.
    pub fn advance_tick(&mut self) -> bool {
        let progress = self
            .in_progress
            .as_mut()
            .expect("advance_tick runs a stage of a Tick that has begun");
        let stage = STAGES[progress.stages_run];
        progress.stages_run += 1;
        let pool = thread_pool(&mut self.pool, self.threads);
        let chunks = &mut self.active;
        let (elements, settings, ticks) = (&self.elements, &self.settings, self.ticks);
        match stage {
            Stage::Heat => pool.install(|| {
                heat::conduct(chunks, elements, settings.conduction_multiplier);
            }),
            Stage::GasLayeringAndDisplacement => pool.install(|| {
                gas::layer_and_displace(chunks, elements, ticks, settings);
            }),
            Stage::GasSpreading => pool.install(|| gas::spread(chunks, elements, ticks, settings)),
            Stage::Liquid => pool.install(|| liquid::flow(chunks, elements, ticks, settings)),
            Stage::LooseTransitionsAndSettling => {
                let TickInProgress { start, .. } =
                    self.in_progress.take().expect("a Tick is in progress");
                pool.install(|| {
                    loose::fall(chunks, elements);
                    phase_transition::transform(chunks, elements);
                    start.settle(chunks, settings);
                });
                self.changed.extend(
                    chunks
                        .iter()
                        .filter(|(_, chunk)| chunk.touched)
                        .map(|(&pos, _)| pos),
                );
                self.ticks += 1;
                return true;
            }
        }
        false
    }

    /// Whether a Tick has begun and not yet finished.
    pub fn is_mid_tick(&self) -> bool {
        self.in_progress.is_some()
    }

    /// Panics if a Tick is in progress: `what` runs only between Ticks.
    fn assert_between_ticks(&self, what: &str) {
        assert!(
            !self.is_mid_tick(),
            "{what} is called between Ticks, not partway through one"
        );
    }

    /// Makes `region` the Active Region. Chunks leaving it become Dormant, and Chunks entering it
    /// are loaded: from memory if they were loaded before, and from the source otherwise.
    ///
    /// A Chunk at rest against the old edge may not be at rest against the new one, and a Chunk
    /// that was Settled when it left may face new neighbours. So every Chunk that entered, or
    /// that shares a face with a Chunk that entered or left, is woken.
    fn move_region(&mut self, region: ActiveRegion) {
        let old = self.active.region;
        if region == old {
            return;
        }
        let leaving: Vec<ChunkPos> = self
            .active
            .keys()
            .copied()
            .filter(|&pos| !region.contains(pos))
            .collect();
        for pos in leaving {
            let chunk = self.active.remove(&pos).expect("listed as active");
            self.dormant.insert(pos, chunk);
        }
        self.active.region = region;
        for pos in region.chunks().filter(|&pos| !old.contains(pos)) {
            let chunk = match self.dormant.remove(&pos) {
                Some(chunk) => Some(chunk),
                None if self.vacuum_only.contains(&pos) => None,
                None => self.generate(pos),
            };
            if let Some(chunk) = chunk {
                self.active.insert(pos, chunk);
            }
        }
        let moved = |pos: ChunkPos| old.contains(pos) != region.contains(pos);
        for (&pos, chunk) in self.active.iter_mut() {
            if moved(pos) || FACES.into_iter().any(|face| moved(pos.offset(face))) {
                chunk.settled = false;
            }
        }
    }

    /// Whether the Chunk at `chunk`, its canonical address, is loaded. Every Chunk of the Active
    /// Region is.
    fn is_loaded(&self, chunk: ChunkPos) -> bool {
        self.active.region.contains(chunk)
            || self.dormant.contains_key(&chunk)
            || self.vacuum_only.contains(&chunk)
    }

    /// Generates the never-loaded Chunk at `chunk`, its canonical address, with the source. A
    /// Chunk of nothing but Vacuum isn't stored, so it gives `None`. Any other is listed as
    /// changed, so it gets drawn.
    fn generate(&mut self, chunk: ChunkPos) -> Option<Chunk> {
        let Some(cells) = self.generate_cells(chunk) else {
            self.vacuum_only.insert(chunk);
            return None;
        };
        self.changed.insert(chunk);
        Some(Chunk::generated(cells))
    }

    /// The Cells the source generates for the Chunk at `chunk`, or `None` if they are nothing but
    /// Vacuum.
    fn generate_cells(&self, chunk: ChunkPos) -> Option<Vec<Cell>> {
        let cells = self.source.generate(chunk);
        assert_eq!(
            cells.len(),
            CHUNK_VOLUME,
            "a ChunkSource must give CHUNK_SIZE³ Cells, but it gave {} for {chunk:?}",
            cells.len()
        );
        let vacuum = cells.iter().all(|cell| cell.element == ElementId::VACUUM);
        (!vacuum).then_some(cells)
    }

    /// What a checkpoint holds of `chunk`, the stored Chunk at `pos`.
    fn contents(&self, pos: ChunkPos, chunk: &Chunk) -> ChunkContents {
        if !chunk.modified || self.is_as_generated(pos, chunk) {
            ChunkContents::Generated
        } else if chunk
            .cells
            .iter()
            .all(|cell| cell.is_identical(&Cell::VACUUM))
        {
            ChunkContents::Vacuum
        } else {
            ChunkContents::Cells(chunk.cells.to_vec())
        }
    }

    /// Whether `chunk`, the stored Chunk at `pos`, holds exactly what the source generates for
    /// it, as it was stored when loaded. Only a fingerprint match is confirmed by generating the
    /// Chunk again, so a Chunk that has changed rarely costs more than the fingerprint.
    fn is_as_generated(&self, pos: ChunkPos, chunk: &Chunk) -> bool {
        if chunk.baseline != Some(fingerprint(&chunk.cells)) {
            return false;
        }
        let generated = self
            .generate_cells(pos)
            .unwrap_or_else(|| vec![Cell::VACUUM; CHUNK_VOLUME]);
        generated
            .iter()
            .zip(&chunk.cells)
            .all(|(generated, cell)| generated.is_identical(cell))
    }

    /// The canonical Chunk containing the Cell at `pos`, and the Cell's index within it.
    fn locate(&self, pos: CellPos) -> (ChunkPos, usize) {
        locate(self.bounds.canonical_cell(pos))
    }

    /// The stored Chunk at `chunk`, by any of its addresses, if it is loaded.
    fn stored(&self, chunk: ChunkPos) -> Option<&Chunk> {
        let chunk = self.bounds.canonical_chunk(chunk);
        self.active.get(&chunk).or_else(|| self.dormant.get(&chunk))
    }

    /// The stored Chunk at `chunk`, its canonical address, loaded first if it never was, and
    /// stored if it held nothing but Vacuum. `None` outside the world's vertical limits.
    fn stored_mut(&mut self, chunk: ChunkPos) -> Option<&mut Chunk> {
        debug_assert_eq!(chunk, self.bounds.canonical_chunk(chunk));
        if !self.bounds.holds_chunk_layer(chunk.y) {
            return None;
        }
        self.load(chunk);
        let chunks = if self.active.region.contains(chunk) {
            &mut *self.active
        } else {
            &mut self.dormant
        };
        Some(chunks.entry(chunk).or_insert_with(Chunk::new))
    }
}

/// The threads a Tick is split across, started the first time they are needed.
fn thread_pool(pool: &mut Option<rayon::ThreadPool>, threads: usize) -> &rayon::ThreadPool {
    pool.get_or_insert_with(|| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|i| format!("sim-tick-{i}"))
            .build()
            .expect("the simulation's threads start")
    })
}
