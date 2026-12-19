//! The bridge between the game and the simulation, which runs on a thread of its own (ADR 0003).
//!
//! The game sends the simulation thread [`SimCommand`]s. The thread sends back the Cells of every
//! Chunk within render distance that loads or changes, and where the Active Region is whenever it
//! moves, which the game keeps in [`WorldView`], and a [`SimReport`] after every Tick. It answers
//! a replaced Element table or settings with a [`ReplaceOutcome`], and a request for a capture
//! with a [`SimCapture`], on a channel of its own.
//!
//! # Starting and stopping
//!
//! The simulation thread runs only while a World is open ([`Session::Open`]). A [`SimStart`] says
//! what it starts from: a fresh world ([`SimStart::fresh`], [`SimStart::generated`]) or a capture
//! ([`SimStart::restored`]). A fresh world can be built and captured before its thread starts
//! ([`SimStart::capture_before_start`]), for a new World's first save. Opening a World starts the thread and inserts the World's resources:
//! [`SimBridge`], [`Elements`], [`SimFocus`], [`WorldView`], [`SimReport`] and [`TickRate`].
//! Closing it removes them all and shuts the thread down, so nothing that thread sends reaches
//! the next World, which starts from nothing.
//!
//! # Freezing
//!
//! The game's pause freezes the simulation ([`SimBridge::freeze`]): no Tick runs, and a Step is
//! ignored, until it is unfrozen. Freezing leaves the clock (Pause, Resume and Step, which the
//! debug panel drives) as it was, so unfreezing restores it. The thread acknowledges a freeze
//! between two Ticks, once it has handled every command sent before and sent the game everything
//! they changed.
//!
//! # The simulation thread
//!
//! It runs a Tick every [`TICK_INTERVAL`], against a deadline, and handles every pending command
//! before each one. A Tick that overruns is followed by the next one at once, but missed Ticks
//! are never made up.
//!
//! It also handles commands partway through a Tick, between its stages (ADR 0008): those that
//! change only Cells, the Survival player's Inventory or body, or the thread's own records
//! ([`SimCommand::applies_mid_tick`]). It sends the game the Chunks they changed straight away,
//! as they stand mid-Tick. The first other command waits for the Tick to end, and so does every
//! command sent after it, so commands are still handled in the order they were sent.
//!
//! Render distance holds about a thousand Chunks, which take seconds to generate. So the thread
//! loads them between Ticks, one at a time and nearest the focus first, rather than holding up
//! the clock.
//!
//! # Around a Planet
//!
//! On a Planet whose x and z wrap (`sim::Bounds`), the focus and render distance stay in
//! continuous local coordinates, and every Chunk the thread sends the game is sent once, by its
//! canonical address. Render distance never holds a Chunk twice: across a Planet narrower than it,
//! it narrows to fit. Nor does it reach past the world's vertical limits, which a Planet may set
//! for itself (`docs/plans/27-wrapped-simulation.md`).

use std::collections::{HashSet, VecDeque};
use std::ops::ControlFlow;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use bevy::prelude::*;
// Not `std::sync::mpsc`: crossbeam's `Receiver` is `Sync`, so the game's end of a channel can sit
// in a `Resource` without a `Mutex`, and its `recv_deadline`, which the simulation's clock waits
// with, is stable. Bevy depends on it already, so it costs no extra build time.
use crossbeam_channel::{Receiver, Sender, TryRecvError};
use sim::{
    ActiveRegion, BodyContacts, Bounds, CHUNK_SIZE, Cell, CellPos, Checkpoint, CheckpointError,
    ChunkPos, ChunkSource, Edit, ElementError, ElementTable, Phase, Physiology, SettingsError,
    SimSettings, SimStats, Simulation, Vitals,
};
use worldgen::{Biome, FIRST_PLANET_BOUNDS, Generator, MissingElements};

use crate::session::{Play, Session, SessionSystems};
use crate::world::{WorldView, locate};

/// Real time between Ticks: 5 Ticks per second, each covering 0.2 s of simulated time.
pub const TICK_INTERVAL: Duration = Duration::from_millis(200);

/// How far around the focus's Chunk the game keeps a copy of the world, so Dormant Chunks are
/// there to draw.
pub const RENDER_DISTANCE: RenderDistance = RenderDistance {
    horizontal: 6,
    vertical: 3,
};

/// How often the game logs how the simulation is doing.
const LOG_INTERVAL: Duration = Duration::from_secs(5);

/// How much real time each measurement of [`TickRate`] covers.
const TICK_RATE_INTERVAL: Duration = Duration::from_secs(1);

use crate::daylight::{DaylightClock, TICKS_PER_DAY};
use crate::debug_panel::console::WorkerControl;

/// Console-editable Sandbox body. It has no Survival physiology turn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SandboxBody {
    pub health: u32,
    pub temperature_k: f32,
}

impl Default for SandboxBody {
    fn default() -> Self {
        let rules = Physiology::default();
        Self {
            health: rules.max_health,
            temperature_k: rules.start_temperature_k,
        }
    }
}

/// What the game asks of the simulation thread. The thread handles commands in the order they
/// were sent: every pending one before each Tick, and those [`applies_mid_tick`] names also
/// between a Tick's stages.
///
/// [`applies_mid_tick`]: SimCommand::applies_mid_tick
#[derive(Clone, Debug)]
pub enum SimCommand {
    /// Applies an Edit. One to a Planet's floor is refused, as [`Simulation::apply`] refuses
    /// it.
    Edit(Edit),
    Console(WorkerControl, Option<Sender<String>>),
    DigHeld {
        life: u32,
        aim: Option<SurvivalAim>,
    },
    PlaceCarried {
        life: u32,
        sequence: u64,
        aim: SurvivalAim,
    },
    /// Selects Hotbar slot `selected` (0–8), whose stack Place then puts down.
    SelectHotbar {
        life: u32,
        selected: u8,
    },
    /// Moves, merges or swaps stacks in the Inventory, as the inventory screen asks.
    ArrangeInventory {
        life: u32,
        arrangement: sim::Arrangement,
    },
    /// Sets the grams Place puts down from the selected stack, clamped to what it can place.
    PlacementMass {
        life: u32,
        grams: u32,
    },
    /// In Survival, the Cells the player's body touches during its `life`th life (see
    /// [`SurvivalReport::life`]). The body's turn after each Tick uses the latest ones, and waits
    /// until some arrive: as the World opens, and after each death. Contacts sent for an earlier
    /// life, before the game heard of a death, are ignored. Ignored in Sandbox.
    Body {
        life: u32,
        contacts: BodyContacts,
    },
    /// Moves the focus, which the Active Region follows.
    Focus(CellPos),
    /// Moves render distance to `radius` around the Chunk at `center`. Chunks within it are
    /// loaded and sent to the game, nearest `center` first; Chunks beyond it leave [`WorldView`].
    LoadAround {
        center: ChunkPos,
        radius: RenderDistance,
    },
    /// Stops the clock. Edits still apply, and Chunks still load.
    Pause,
    /// Starts the clock again. The next Tick follows one [`TICK_INTERVAL`] later.
    Resume,
    /// While the clock is stopped, runs exactly one Tick. Ignored while it runs.
    Step,
    /// Replaces the Element table, as [`Simulation::replace_elements`] does. The answer arrives
    /// as a [`ReplaceOutcome`], and [`Elements`] holds the table once it is accepted.
    ReplaceElements(ElementTable),
    /// Replaces the tuning values, as [`Simulation::set_settings`] does. The answer arrives as a
    /// [`ReplaceOutcome`].
    ReplaceSettings(SimSettings),
    /// Captures the simulation, once every command sent before has been handled, and sends the
    /// [`SimCapture`] on this channel. [`SimBridge::capture`] sends this for you.
    Capture(Sender<SimCapture>),
    /// Freezes the simulation for the game's pause: no Tick runs, and Step is ignored, until
    /// [`SimCommand::Unfreeze`]. The clock stays as it is, so unfreezing restores it. Once every
    /// command sent before has been handled, and the game sent everything they changed, the
    /// thread answers with this number. [`SimBridge::freeze`] sends this for you.
    Freeze(u64),
    /// Ends a freeze. If the clock runs, the next Tick follows one [`TICK_INTERVAL`] later.
    Unfreeze,
    /// Ends the simulation thread. [`SimBridge`] sends this itself when the World closes or the
    /// app exits.
    Shutdown,
}

impl SimCommand {
    /// Whether the simulation thread handles this between two stages of a Tick (ADR 0008).
    /// These change only Cells, the Survival player's Inventory or body, or the thread's own
    /// records. The focus is recorded, and the Active Region follows it once the Tick ends. Any
    /// other command waits for the Tick to end, and so does everything sent after it.
    fn applies_mid_tick(&self) -> bool {
        match self {
            SimCommand::Edit(_)
            | SimCommand::PlaceCarried { .. }
            | SimCommand::DigHeld { .. }
            | SimCommand::Body { .. }
            | SimCommand::SelectHotbar { .. }
            | SimCommand::ArrangeInventory { .. }
            | SimCommand::PlacementMass { .. }
            | SimCommand::LoadAround { .. }
            | SimCommand::Focus(_) => true,
            SimCommand::Console(..)
            | SimCommand::Pause
            | SimCommand::Resume
            | SimCommand::Step
            | SimCommand::ReplaceElements(_)
            | SimCommand::ReplaceSettings(_)
            | SimCommand::Capture(_)
            | SimCommand::Freeze(_)
            | SimCommand::Unfreeze
            | SimCommand::Shutdown => false,
        }
    }
}

/// How many Chunks around a centre Chunk are within render distance, along each side: a box
/// `2 × horizontal + 1` Chunks across and `2 × vertical + 1` Chunks tall.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderDistance {
    pub horizontal: i32,
    pub vertical: i32,
}

/// How the simulation is doing, as of its latest Tick. Until the simulation first reports, as it
/// starts, it holds only the Tick count it starts from.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct SimReport {
    pub sandbox_body: SandboxBody,
    pub target_rate: f64,
    /// How many Ticks have run: the same as `stats.tick_count`.
    pub tick: u64,
    /// How long the latest Tick took to compute.
    pub tick_duration: Duration,
    pub stats: SimStats,
    /// In Survival, the player's body as of the latest Tick.
    pub survival: Option<SurvivalReport>,
    /// The Biome of the column the focus stands in, or `None` for a World with no generator.
    pub biome: Option<Biome>,
}

/// The face visible at the time of input. The worker checks it against current terrain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurvivalAim {
    pub origin: Vec3,
    pub direction: Vec3,
    pub hit: crate::player::raycast::Hit,
}

/// The Survival player's body, as of a Tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurvivalReport {
    pub dig_progress: Option<(u32, u32)>,
    pub action_note: Option<&'static str>,
    pub inventory: sim::Inventory,
    pub vitals: Vitals,
    /// How many times the player has died since the World opened. Each time it rises, the game
    /// returns the player to `spawn`, once.
    pub life: u32,
    /// Where the player returns after dying.
    pub spawn: CellPos,
}

/// The simulation's answer to a [`SimCommand::ReplaceElements`] or
/// [`SimCommand::ReplaceSettings`], sent as a message on the frame it arrives. A rejected table or
/// settings leaves the simulation as it was.
#[derive(Message, Clone, Debug, PartialEq)]
pub enum ReplaceOutcome {
    /// By the time this arrives, [`Elements`] holds an accepted table.
    Elements(Result<(), ElementError>),
    Settings(Result<(), SettingsError>),
}

/// The Ticks per second the simulation achieved over the latest [`TICK_RATE_INTERVAL`] of real
/// time. It is 0 until the first measurement, and while the clock is stopped.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct TickRate(pub f64);

/// The focus (`CONTEXT.md`): the Cell the Active Region is centred on. The bridge sends the
/// simulation every change while the World runs, and keeps render distance around the focus's
/// Chunk.
///
/// A fresh world's starts just above the surface at the origin, and a restored one's where it
/// was captured. It stays there until the player moves it.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SimFocus(pub CellPos);

/// The Element table the simulation runs with, for Element names and colours.
#[derive(Resource, Clone, Debug, Deref)]
pub struct Elements(pub ElementTable);

/// What a generated world's terrain comes from: its World Seed, and the Element table the world
/// generator was built with.
///
/// Hot reloads of the simulation's Elements leave it as it is, so every Chunk the generator makes
/// matches the ones it made before, which a [`Checkpoint`] relies on (ADR 0005).
#[derive(Clone, Debug, PartialEq)]
pub struct Generation {
    pub bounds: Bounds,
    pub seed: u64,
    pub elements: ElementTable,
}

impl Generation {
    /// The world generator these inputs make.
    pub fn generator(&self) -> Result<Generator, MissingElements> {
        Generator::with_bounds(self.seed, &self.elements, self.bounds)
    }
}

/// Survival progress owned by the simulation thread, captured between Ticks with the Cells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurvivalState {
    pub inventory: sim::Inventory,
    /// The original ground spawn, independent of the current player and Focus. The player
    /// returns here after dying.
    pub spawn: CellPos,
    /// The player's body: health, temperature, breath timing and any breath held.
    pub vitals: Vitals,
}

impl SurvivalState {
    /// A new Survival World's player, starting at `spawn` with a body as it starts.
    pub fn new(spawn: CellPos) -> Self {
        Self {
            spawn,
            inventory: Default::default(),
            vitals: Vitals::new(&Physiology::default()),
        }
    }
}

/// The simulation captured between two Ticks, as [`SimBridge::capture`] answers: its
/// [`Checkpoint`], with the rules it ran under and, for a generated world, what its terrain comes
/// from. [`SimStart::restored`] starts the simulation from it again.
///
/// It is owned: nothing the simulation does afterwards changes it, so it can be encoded and
/// written anywhere, at any pace. [`WorldStore`](crate::saves::WorldStore) saves it to disk.
#[derive(Clone, Debug, PartialEq)]
pub struct SimCapture {
    pub sandbox_body: SandboxBody,
    pub daylight: DaylightClock,
    pub survival: Option<SurvivalState>,
    pub checkpoint: Checkpoint,
    /// The Element table the simulation ran with: the last one it accepted, or the one it
    /// started with.
    pub elements: ElementTable,
    /// The tuning values the simulation ran with: the last ones it accepted, or the ones it
    /// started with.
    pub settings: SimSettings,
    /// What the world generator was built from, which reloads don't change. `None` for a world
    /// from another [`ChunkSource`].
    pub generation: Option<Generation>,
}

/// What a World's simulation starts from, and where its focus starts.
///
/// It is built before the World opens, on any thread: finding a fresh world's surface and
/// restoring a capture both take a while. A capture that fails its checks is rejected here,
/// before anything starts.
pub struct SimStart {
    daylight: DaylightClock,
    sandbox_body: SandboxBody,
    pub(crate) survival: Option<SurvivalState>,
    /// The Element table the simulation starts with, for [`Elements`].
    elements: ElementTable,
    generation: Option<Generation>,
    focus: CellPos,
    /// The Ticks the simulation has run before it starts.
    tick_count: u64,
    start: Start,
}

/// How the simulation thread gets its simulation.
enum Start {
    /// It makes a new one, reaching as far as `bounds` say, whose Chunks come from `source`.
    Fresh {
        elements: ElementTable,
        settings: SimSettings,
        source: Box<dyn ChunkSource>,
        bounds: Bounds,
    },
    /// It takes this one: restored from a checkpoint, or built and focused already.
    Built(Box<Simulation>),
}

impl SimStart {
    /// A simulation of `elements` under `settings`, whose Chunks come from `source`. The focus
    /// starts just above the surface at the origin.
    ///
    /// # Panics
    ///
    /// If `settings` are invalid.
    pub fn fresh(
        elements: ElementTable,
        settings: SimSettings,
        source: Box<dyn ChunkSource>,
    ) -> Self {
        Self::starting_fresh(elements, settings, source, None)
    }

    /// A simulation of `elements` under `settings`, in a world generated from `seed` and
    /// `elements`. The generator keeps these Elements whatever the simulation reloads later, and
    /// every [`SimCapture`] holds them in its [`Generation`].
    ///
    /// Rejects invalid settings, an oversized Active Region, or unsuitable terrain Elements.
    pub fn generated(
        seed: u64,
        elements: ElementTable,
        settings: SimSettings,
    ) -> Result<Self, String> {
        let bounds = FIRST_PLANET_BOUNDS;
        settings.validate().map_err(|err| err.to_string())?;
        if !bounds.fits_active_region(settings.active_region_chunks) {
            return Err("the Active Region is wider than the Planet".into());
        }
        elements.check_bedrock().map_err(|err| err.to_string())?;
        let generation = Generation {
            seed,
            elements,
            bounds,
        };
        let generator = generation.generator().map_err(|err| err.to_string())?;
        Ok(Self::starting_fresh(
            generation.elements.clone(),
            settings,
            Box::new(generator),
            Some(generation),
        ))
    }

    fn starting_fresh(
        elements: ElementTable,
        settings: SimSettings,
        source: Box<dyn ChunkSource>,
        generation: Option<Generation>,
    ) -> Self {
        let bounds = generation.as_ref().map_or(Bounds::INFINITE, |g| g.bounds);
        check(&settings, bounds);
        Self {
            survival: None,
            daylight: Default::default(),
            sandbox_body: Default::default(),
            focus: just_above_surface(&*source, &elements, bounds, 0, 0),
            tick_count: 0,
            generation,
            start: Start::Fresh {
                elements: elements.clone(),
                settings,
                source,
                bounds,
            },
            elements,
        }
    }

    /// The simulation `capture` holds, restored with its own rules, and with `source` for the
    /// Chunks it leaves to the world generator. For a generated world, that is the generator its
    /// [`Generation`] makes. The focus starts where the capture's was.
    ///
    /// The capture is checked against its rules and `source` first, as [`Simulation::restore`]
    /// does, and a capture that fails is rejected.
    pub fn restored(
        capture: SimCapture,
        source: Box<dyn ChunkSource>,
    ) -> Result<Self, CheckpointError> {
        let SimCapture {
            daylight,
            sandbox_body,
            checkpoint,
            elements,
            settings,
            generation,
            survival,
        } = capture;
        let tick_count = checkpoint.tick_count;
        let bounds = generation.as_ref().map_or(Bounds::INFINITE, |g| g.bounds);
        if bounds.floor_y().is_some() {
            elements
                .check_bedrock()
                .map_err(CheckpointError::Elements)?;
        }
        let sim = Simulation::restore_with_bounds(
            elements.clone(),
            settings,
            source,
            checkpoint,
            bounds,
        )?;
        Ok(Self {
            elements,
            generation,
            survival,
            sandbox_body,
            daylight,
            focus: sim.focus(),
            tick_count,
            start: Start::Built(Box::new(sim)),
        })
    }

    /// Where the focus starts.
    pub fn focus(&self) -> CellPos {
        self.focus
    }

    /// How far the world reaches.
    pub fn bounds(&self) -> Bounds {
        match &self.start {
            Start::Fresh { bounds, .. } => *bounds,
            Start::Built(sim) => sim.bounds(),
        }
    }

    /// Moves where the focus starts.
    pub fn set_focus(&mut self, pos: CellPos) {
        self.focus = pos;
    }

    /// The Element table the simulation starts with.
    pub fn elements(&self) -> &ElementTable {
        &self.elements
    }

    /// For a fresh simulation not built yet, the Chunk at `pos` as its source generates it: what
    /// the simulation will start with there. `None` otherwise.
    pub fn generate(&self, pos: ChunkPos) -> Option<Vec<Cell>> {
        match &self.start {
            Start::Fresh { source, .. } => Some(source.generate(pos)),
            Start::Built(_) => None,
        }
    }

    /// Builds the simulation now, focused where the focus starts, as its thread would before its
    /// first Tick, and captures it: for a new World's first save. The thread then starts with
    /// exactly the simulation captured.
    ///
    /// Generating the Active Region takes a while, so a caller may prefer another thread.
    pub fn capture_before_start(self) -> (SimStart, SimCapture) {
        let Self {
            elements,
            generation,
            survival,
            sandbox_body,
            daylight,
            focus,
            tick_count,
            start,
        } = self;
        let sim = match start {
            Start::Fresh {
                elements,
                settings,
                source,
                bounds,
            } => {
                let mut sim = build(elements, settings, source, bounds);
                sim.focus_on(focus);
                sim
            }
            Start::Built(sim) => *sim,
        };
        let capture = capture_of(&sim, &generation, survival, sandbox_body, daylight);
        let start = Self {
            elements,
            generation,
            survival,
            sandbox_body,
            daylight,
            focus,
            tick_count,
            start: Start::Built(Box::new(sim)),
        };
        (start, capture)
    }
}

/// Panics unless `settings` are valid, with an Active Region that fits within `bounds`.
fn check(settings: &SimSettings, bounds: Bounds) {
    if let Err(err) = settings.validate() {
        panic!("invalid simulation settings: {err}");
    }
    assert!(
        bounds.fits_active_region(settings.active_region_chunks),
        "invalid simulation settings: the Active Region of {:?} Chunks is wider than the Planet",
        settings.active_region_chunks
    );
}

/// A new simulation of `elements` under `settings`, reaching as far as `bounds` say, whose Chunks
/// come from `source`. The settings were checked as the [`SimStart`] was built.
fn build(
    elements: ElementTable,
    settings: SimSettings,
    source: Box<dyn ChunkSource>,
    bounds: Bounds,
) -> Simulation {
    let mut sim = Simulation::with_bounds(elements, source, bounds);
    sim.set_settings(settings)
        .expect("SimStart checked the settings");
    sim
}

/// `sim` as it stands, with its rules and what its terrain comes from.
fn capture_of(
    sim: &Simulation,
    generation: &Option<Generation>,
    survival: Option<SurvivalState>,
    sandbox_body: SandboxBody,
    daylight: DaylightClock,
) -> SimCapture {
    SimCapture {
        sandbox_body,
        daylight,
        survival,
        checkpoint: sim.checkpoint(),
        elements: sim.elements().clone(),
        settings: sim.settings().clone(),
        generation: generation.clone(),
    }
}

/// The [`SimStart`] of the World about to open. `crate::session::OpenWorld` inserts it, and
/// opening the World takes it. In a `Mutex` because a [`ChunkSource`] is `Send` but not `Sync`.
#[derive(Resource)]
pub(crate) struct PendingSim(pub(crate) Mutex<SimStart>);

/// Runs the simulation on a thread of its own while a World is open, steers it with [`SimFocus`]
/// and render distance while the World runs, and keeps [`WorldView`] and [`SimReport`] up to
/// date. Needs `crate::session::SessionPlugin`.
pub struct SimBridgePlugin;

impl Plugin for SimBridgePlugin {
    fn build(&self, app: &mut App) {
        let open = in_state(Session::Open);
        app.add_message::<ReplaceOutcome>()
            .add_systems(
                OnEnter(Session::Open),
                start_simulation.in_set(SessionSystems::Start),
            )
            .add_systems(OnExit(Session::Open), stop_simulation)
            .add_systems(First, receive_updates.run_if(open.clone()))
            .add_systems(
                Update,
                (measure_tick_rate, log_progress).chain().run_if(open),
            )
            // While paused, the focus stays where it is: the simulation hears of any change once
            // the World runs again.
            .add_systems(
                PostUpdate,
                follow_focus
                    .in_set(SendFocus)
                    .run_if(in_state(Play::Running)),
            )
            .add_systems(Last, shut_down_on_exit);
    }
}

/// The system that sends the simulation each change of [`SimFocus`], in `PostUpdate`. A command
/// sent after it, in the same frame, reaches the simulation after the focus the frame ended with.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SendFocus;

/// What the bridge's own systems keep for the World open.
#[derive(Resource, Default)]
struct BridgeState {
    /// The Chunk render distance was last moved around.
    view_centre: Option<ChunkPos>,
    /// When [`TickRate`] was last measured, and the Tick count then.
    measured: Option<(Duration, u64)>,
}

/// Starts the simulation thread for the World opening, from its [`PendingSim`], and inserts the
/// World's resources.
fn start_simulation(world: &mut World) {
    let PendingSim(start) = world
        .remove_resource::<PendingSim>()
        .expect("a World opens through `OpenWorld`, which says what it starts from");
    let start = start.into_inner().unwrap_or_else(PoisonError::into_inner);
    let bounds = start.bounds();
    let SimStart {
        elements,
        generation,
        survival,
        sandbox_body,
        daylight,
        focus,
        tick_count,
        start,
    } = start;
    world.insert_resource(crate::saves::GameMode::from_survival(survival));
    world.insert_resource(Elements(elements));
    world.insert_resource(SimFocus(focus));
    world.insert_resource(SimReport {
        sandbox_body,
        target_rate: 1. / TICK_INTERVAL.as_secs_f64(),
        tick: tick_count,
        ..default()
    });
    world.insert_resource(daylight);
    world.insert_resource(TickRate::default());
    world.insert_resource(WorldView::new(bounds));
    world.insert_resource(BridgeState::default());
    world.insert_resource(SimBridge::spawn(
        start,
        generation,
        survival,
        sandbox_body,
        daylight,
    ));
}

/// Shuts the simulation thread down as the World closes, and removes the World's resources.
fn stop_simulation(world: &mut World) {
    world.remove_resource::<crate::saves::GameMode>();
    // Dropping the bridge shuts the thread down and waits for it to end.
    world.remove_resource::<SimBridge>();
    world.remove_resource::<Elements>();
    world.remove_resource::<SimFocus>();
    world.remove_resource::<SimReport>();
    world.remove_resource::<DaylightClock>();
    world.remove_resource::<TickRate>();
    world.remove_resource::<WorldView>();
    world.remove_resource::<BridgeState>();
}

/// The game's end of the simulation thread, while a World is open. When the World closes, the app
/// exits, or this is dropped, it shuts the thread down and waits for it to end.
#[derive(Resource)]
pub struct SimBridge {
    commands: Sender<SimCommand>,
    updates: Receiver<SimUpdate>,
    /// `None` once the thread has ended.
    thread: Option<JoinHandle<()>>,
    freeze: Freeze,
    /// The number the next freeze asks the thread to answer with.
    next_freeze: u64,
}

/// Whether the game has frozen the simulation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Freeze {
    Unfrozen,
    /// Asked to freeze, with this number, and not yet answered.
    Requested(u64),
    /// Frozen once it had run this many Ticks.
    Frozen {
        tick: u64,
    },
}

impl SimBridge {
    /// Starts the simulation thread.
    fn spawn(
        start: Start,
        generation: Option<Generation>,
        survival: Option<SurvivalState>,
        sandbox_body: SandboxBody,
        daylight: DaylightClock,
    ) -> Self {
        let (commands, command_receiver) = crossbeam_channel::unbounded();
        let (update_sender, updates) = crossbeam_channel::unbounded();
        let thread = thread::Builder::new()
            .name("sim".into())
            .spawn(move || {
                let sim = match start {
                    Start::Fresh {
                        elements,
                        settings,
                        source,
                        bounds,
                    } => build(elements, settings, source, bounds),
                    Start::Built(sim) => *sim,
                };
                SimThread::new(
                    sim,
                    generation,
                    survival,
                    sandbox_body,
                    daylight,
                    command_receiver,
                    update_sender,
                )
                .run();
            })
            .expect("the simulation thread starts");
        Self {
            commands,
            updates,
            thread: Some(thread),
            freeze: Freeze::Unfrozen,
            next_freeze: 0,
        }
    }

    /// Sends `command` to the simulation thread. Does nothing once the thread has ended.
    pub fn send(&self, command: SimCommand) {
        // Sending fails only once the thread has ended, when there is nothing left to do.
        let _ = self.commands.send(command);
    }

    /// Asks the simulation for a [`SimCapture`], taken once it has handled every command sent
    /// before this one, and returns the channel it arrives on. It arrives between two Ticks.
    ///
    /// Wait for it away from the game's schedule, such as on the thread that encodes and writes
    /// it. If the simulation thread has ended, the channel is disconnected and nothing arrives.
    pub fn capture(&self) -> Receiver<SimCapture> {
        let (reply, answer) = crossbeam_channel::bounded(1);
        self.send(SimCommand::Capture(reply));
        answer
    }

    /// Freezes the simulation, unless it is frozen or asked to freeze already: no Tick runs, and
    /// Step is ignored, until [`unfreeze`](Self::unfreeze). The clock stays as it is.
    ///
    /// The thread answers once it has handled every command sent before, between two Ticks, and
    /// [`frozen_at`](Self::frozen_at) says so once the answer reaches the game. Everything those
    /// commands changed has reached [`WorldView`] by then.
    pub fn freeze(&mut self) {
        if self.freeze == Freeze::Unfrozen {
            let request = self.next_freeze;
            self.next_freeze += 1;
            self.send(SimCommand::Freeze(request));
            self.freeze = Freeze::Requested(request);
        }
    }

    /// Ends a freeze, answered or not. Does nothing unless frozen or asked to freeze.
    pub fn unfreeze(&mut self) {
        if self.freeze != Freeze::Unfrozen {
            self.send(SimCommand::Unfreeze);
            self.freeze = Freeze::Unfrozen;
        }
    }

    /// Whether the simulation is frozen or asked to freeze.
    pub fn is_freezing(&self) -> bool {
        self.freeze != Freeze::Unfrozen
    }

    /// The Tick count the simulation froze at, once it has answered the latest freeze.
    pub fn frozen_at(&self) -> Option<u64> {
        match self.freeze {
            Freeze::Frozen { tick } => Some(tick),
            Freeze::Unfrozen | Freeze::Requested(_) => None,
        }
    }

    /// Shuts the simulation thread down, and waits for it to end.
    fn shut_down(&mut self) {
        if let Some(thread) = self.thread.take() {
            self.send(SimCommand::Shutdown);
            match thread.join() {
                Ok(()) => info!("the simulation thread has shut down"),
                Err(_) => error!("the simulation thread panicked"),
            }
        }
    }
}

/// Dropping the bridge, as dropping the app does, shuts the simulation thread down.
impl Drop for SimBridge {
    fn drop(&mut self) {
        self.shut_down();
    }
}

/// Moves everything the simulation thread has sent into [`WorldView`], [`SimReport`] and
/// [`Elements`], passes its answers on as [`ReplaceOutcome`]s, and starts the frame's record of
/// changed Chunks.
fn receive_updates(
    mut bridge: ResMut<SimBridge>,
    mut view: ResMut<WorldView>,
    mut report: ResMut<SimReport>,
    mut elements: ResMut<Elements>,
    mut outcomes: MessageWriter<ReplaceOutcome>,
    mut daylight: ResMut<DaylightClock>,
) {
    if view.has_changes() {
        view.clear_changes();
    }
    loop {
        let received = bridge.updates.try_recv();
        match received {
            Ok(SimUpdate::Chunk(ChunkUpdate { pos, cells })) => view.insert(pos, cells),
            Ok(SimUpdate::ChunkLeftView(pos)) => view.remove(pos),
            Ok(SimUpdate::ActiveRegion(region)) => view.set_active_region(region),
            Ok(SimUpdate::Daylight(clock)) => *daylight = clock,
            Ok(SimUpdate::Report(latest)) => {
                // A Report ends every Tick, after the Chunks it changed. The worker also reports
                // as it starts, and when the console changes what it reports, without a Tick.
                if latest.tick != report.tick {
                    view.finish_tick();
                }
                *report = *latest;
            }
            Ok(SimUpdate::Inventory(inventory)) => {
                if let Some(state) = &mut report.survival {
                    state.inventory = *inventory;
                }
            }
            Ok(SimUpdate::Selection { selected, grams }) => {
                if let Some(state) = &mut report.survival {
                    state.inventory.selected = selected;
                    state.inventory.grams = grams;
                }
            }
            Ok(SimUpdate::ElementsReplaced(answer)) => {
                let answer = match answer {
                    Ok(table) => {
                        elements.0 = table;
                        Ok(())
                    }
                    Err(error) => Err(error),
                };
                outcomes.write(ReplaceOutcome::Elements(answer));
            }
            Ok(SimUpdate::SettingsReplaced(answer)) => {
                outcomes.write(ReplaceOutcome::Settings(answer));
            }
            Ok(SimUpdate::Frozen { request, tick }) => {
                // An answer to a freeze ended since is stale.
                if bridge.freeze == Freeze::Requested(request) {
                    bridge.freeze = Freeze::Frozen { tick };
                }
            }
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                // The thread has ended unasked, which only a panic or a `SimCommand::Shutdown`
                // from elsewhere does. Pass a panic on, so the game doesn't carry on frozen.
                if let Some(thread) = bridge.thread.take()
                    && let Err(panic) = thread.join()
                {
                    std::panic::resume_unwind(panic);
                }
                return;
            }
        }
    }
}

/// Sends the simulation every change of focus, and moves render distance whenever the focus
/// enters another Chunk.
fn follow_focus(focus: Res<SimFocus>, bridge: Res<SimBridge>, mut state: ResMut<BridgeState>) {
    if !focus.is_changed() {
        return;
    }
    bridge.send(SimCommand::Focus(focus.0));
    let chunk = ChunkPos::of(focus.0);
    if state.view_centre != Some(chunk) {
        state.view_centre = Some(chunk);
        bridge.send(SimCommand::LoadAround {
            center: chunk,
            radius: RENDER_DISTANCE,
        });
    }
}

/// Every [`TICK_RATE_INTERVAL`], measures the Ticks per second achieved since the last time.
fn measure_tick_rate(
    time: Res<Time<Real>>,
    report: Res<SimReport>,
    mut rate: ResMut<TickRate>,
    mut state: ResMut<BridgeState>,
) {
    let now = time.elapsed();
    let (measured_at, measured_tick) = *state.measured.get_or_insert((now, report.tick));
    let elapsed = now - measured_at;
    if elapsed >= TICK_RATE_INTERVAL {
        state.measured = Some((now, report.tick));
        rate.0 = report.tick.saturating_sub(measured_tick) as f64 / elapsed.as_secs_f64();
    }
}

/// Every [`LOG_INTERVAL`], logs the Ticks per second achieved and the simulation's stats.
fn log_progress(
    time: Res<Time<Real>>,
    report: Res<SimReport>,
    rate: Res<TickRate>,
    view: Res<WorldView>,
    mut logged_at: Local<Option<Duration>>,
) {
    let now = time.elapsed();
    if now - *logged_at.get_or_insert(now) < LOG_INTERVAL {
        return;
    }
    *logged_at = Some(now);
    let stats = report.stats;
    info!(
        "sim: {:.1} Ticks/s; Tick {} took {:.1} ms; \
         Chunks: {} active ({} Settled), {} Dormant, {} in view; \
         total Mass {:.3} kg",
        rate.0,
        report.tick,
        report.tick_duration.as_secs_f64() * 1_000.0,
        stats.active_chunks,
        stats.settled_chunks,
        stats.dormant_chunks,
        view.len(),
        stats.total_mass_grams as f64 / 1_000.0,
    );
}

/// Shuts the simulation thread down when the app exits with a World open.
fn shut_down_on_exit(mut exits: MessageReader<AppExit>, bridge: Option<ResMut<SimBridge>>) {
    if !exits.is_empty() {
        exits.clear();
        if let Some(mut bridge) = bridge {
            bridge.shut_down();
        }
    }
}

/// The Cell just above the highest solid or liquid Cell at `(x, z)`, or at `y = 0` if that whole
/// column of the world, within the vertical limits of `bounds`, is gas and Vacuum. Generates the
/// Chunks the column runs through from the top down, until it finds one.
fn just_above_surface(
    source: &dyn ChunkSource,
    elements: &ElementTable,
    bounds: Bounds,
    x: i32,
    z: i32,
) -> CellPos {
    let size = CHUNK_SIZE as i32;
    for chunk_y in bounds.chunk_layers().rev() {
        let chunk_origin = CellPos::new(x, chunk_y * size, z);
        let cells = source.generate(ChunkPos::of(chunk_origin));
        for y in (chunk_origin.y..chunk_origin.y + size).rev() {
            let pos = CellPos::new(x, y, z);
            let phase = elements.get(cells[locate(pos).1].element).phase;
            if matches!(phase, Phase::Solid | Phase::Liquid) {
                return CellPos::new(x, y + 1, z);
            }
        }
    }
    CellPos::new(x, 0, z)
}

/// Clamps the placement Mass to what Place can put down from the selected stack: at least 1 g,
/// and at most what the stack holds or a full Cell of its Element.
fn clamp_placement_mass(inventory: &mut sim::Inventory, elements: &ElementTable) {
    let mut grams = inventory.grams.max(1);
    if let Some(stack) = inventory.selected_stack() {
        grams = grams
            .min(stack.mass_grams)
            .min(elements.get(stack.element).full_cell_grams());
    }
    inventory.grams = grams;
}

/// What the simulation thread sends the game.
enum SimUpdate {
    Daylight(DaylightClock),
    Chunk(ChunkUpdate),
    /// The Chunk at this position has left render distance.
    ChunkLeftView(ChunkPos),
    /// The Active Region has moved here.
    ActiveRegion(ActiveRegion),
    Report(Box<SimReport>),
    Inventory(Box<sim::Inventory>),
    /// The selected Hotbar slot and placement Mass.
    Selection {
        selected: u8,
        grams: u32,
    },
    /// The answer to a [`SimCommand::ReplaceElements`]: the table now in use, or why it was
    /// rejected.
    ElementsReplaced(Result<ElementTable, ElementError>),
    /// The answer to a [`SimCommand::ReplaceSettings`].
    SettingsReplaced(Result<(), SettingsError>),
    /// The answer to a [`SimCommand::Freeze`]: its number, and the Ticks run.
    Frozen {
        request: u64,
        tick: u64,
    },
}

/// All the Cells of a Chunk within render distance that has loaded or changed.
struct ChunkUpdate {
    pos: ChunkPos,
    cells: Arc<[Cell]>,
}

/// The simulation thread: the simulation, its clock, and what the game has been sent.
struct SimThread {
    sandbox_body: SandboxBody,
    daylight: DaylightClock,
    rate: f64,
    last_tick_duration: Duration,
    interval: Duration,
    survival: Option<SurvivalState>,
    /// The Cells the Survival player's body touches in its current life, once the game says.
    body: Option<BodyContacts>,
    dig_hold: sim::DigHold,
    digging: Option<SurvivalAim>,
    last_place: u64,
    action_note: Option<(u64, &'static str)>,
    /// How many times the player has died since the World opened.
    life: u32,
    physiology: Physiology,
    sim: Simulation,
    /// What the world generator was built from, for captures.
    generation: Option<Generation>,
    /// A generator built from `generation`, for the Biome of the focus column. The one inside
    /// the simulation is behind a `ChunkSource`.
    biomes: Option<Generator>,
    commands: Receiver<SimCommand>,
    updates: Sender<SimUpdate>,
    /// Whether the clock is stopped.
    paused: bool,
    /// Whether the game has paused, which holds off Ticks whatever the clock says.
    frozen: bool,
    /// The Ticks run so far.
    tick_count: u64,
    /// When the next Tick is due.
    next_tick: Instant,
    /// The Chunks within render distance, once the game has said where that is. Until then,
    /// every Chunk counts as within it.
    view: Option<ChunkBox>,
    /// The Chunks in the game's [`WorldView`]: every Chunk sent to it, unless it has left render
    /// distance since.
    shown: HashSet<ChunkPos>,
    /// Chunks within render distance that aren't shown yet, nearest its centre first.
    to_show: VecDeque<ChunkPos>,
    /// The Active Region as the game was last told it.
    region_sent: Option<ActiveRegion>,
    /// The first command that arrived partway through a Tick and must wait for it to end.
    /// Nothing sent after it is handled until it has been.
    held: Option<SimCommand>,
    /// The focus last sent partway through a Tick, which the Active Region follows once the Tick
    /// ends.
    pending_focus: Option<CellPos>,
}

/// How long the simulation thread waits for a command.
enum Wait {
    No,
    Until(Instant),
    Indefinitely,
}

fn position(p: IVec3) -> CellPos {
    CellPos::new(p.x, p.y, p.z)
}

/// Why a placement into a Cell of this Phase was refused. Gas or liquid there had nowhere to go:
/// it is sealed in, so Clearing found no route out.
fn placement_refusal(phase: Phase) -> &'static str {
    match phase {
        Phase::Gas | Phase::Liquid => "Overpressurized",
        Phase::Solid => "A solid occupies this Cell",
        Phase::Vacuum => "This Cell is outside the editable region",
    }
}

impl SimThread {
    fn new(
        sim: Simulation,
        generation: Option<Generation>,
        survival: Option<SurvivalState>,
        sandbox_body: SandboxBody,
        daylight: DaylightClock,
        commands: Receiver<SimCommand>,
        updates: Sender<SimUpdate>,
    ) -> Self {
        let biomes = generation.as_ref().and_then(|g| g.generator().ok());
        Self {
            sim,
            generation,
            biomes,
            survival,
            sandbox_body,
            daylight,
            rate: 1. / TICK_INTERVAL.as_secs_f64(),
            last_tick_duration: Duration::ZERO,
            interval: TICK_INTERVAL,
            body: None,
            dig_hold: Default::default(),
            digging: None,
            last_place: 0,
            action_note: None,
            life: 0,
            physiology: Physiology::default(),
            commands,
            updates,
            paused: false,
            frozen: false,
            tick_count: 0,
            next_tick: Instant::now() + TICK_INTERVAL,
            view: None,
            shown: HashSet::new(),
            to_show: VecDeque::new(),
            region_sent: None,
            held: None,
            pending_focus: None,
        }
    }

    fn run(mut self) {
        // The Active Region, loaded when the simulation was made, and how the simulation starts.
        self.send_active_region();
        self.send_changed_chunks(None);
        self.report(Duration::ZERO);
        while self.handle_commands().is_continue() {
            // Edits, and Chunks that entered the Active Region as the focus moved.
            self.send_active_region();
            self.send_changed_chunks(None);
            if !self.paused && !self.frozen && Instant::now() >= self.next_tick {
                self.tick();
                self.next_tick = (self.next_tick + self.interval).max(Instant::now());
            }
            // Even when every Tick overruns, at least one Chunk loads between them.
            self.show_next_chunk();
        }
    }

    /// Waits for a command, unless there is other work to do, then handles every pending one,
    /// starting with any held back partway through a Tick. Breaks once the thread should end.
    fn handle_commands(&mut self) -> ControlFlow<()> {
        let mut wait = if self.held.is_some() || !self.to_show.is_empty() {
            Wait::No
        } else if self.paused || self.frozen {
            Wait::Indefinitely
        } else {
            Wait::Until(self.next_tick)
        };
        loop {
            // A Step handled here runs a Tick, which may hold a command back: it goes before
            // anything still in the channel.
            let command = match self.held.take() {
                Some(command) => command,
                None => match self.receive(wait)? {
                    Some(command) => command,
                    None => break,
                },
            };
            self.handle(command)?;
            wait = Wait::No;
        }
        ControlFlow::Continue(())
    }

    /// Handles, in order, the commands that have arrived partway through a Tick and may apply
    /// there, until one must wait for the Tick to end: it is held, with everything after it.
    fn handle_mid_tick(&mut self) {
        while self.held.is_none() {
            // A disconnected channel ends the thread once the Tick is over.
            let Ok(command) = self.commands.try_recv() else {
                return;
            };
            if command.applies_mid_tick() {
                // Only a Shutdown breaks, and it never applies mid-Tick.
                let _ = self.handle(command);
            } else {
                self.held = Some(command);
            }
        }
    }

    /// The next command, if one comes while waiting as `wait` says. Breaks if the game's end of
    /// the channel is gone.
    fn receive(&self, wait: Wait) -> ControlFlow<(), Option<SimCommand>> {
        let received = match wait {
            Wait::No => self
                .commands
                .try_recv()
                .map_err(|err| err.is_disconnected()),
            Wait::Until(deadline) => self
                .commands
                .recv_deadline(deadline)
                .map_err(|err| err.is_disconnected()),
            Wait::Indefinitely => self.commands.recv().map_err(|_| true),
        };
        match received {
            Ok(command) => ControlFlow::Continue(Some(command)),
            Err(true) => ControlFlow::Break(()),
            Err(false) => ControlFlow::Continue(None),
        }
    }

    fn handle(&mut self, command: SimCommand) -> ControlFlow<()> {
        match command {
            SimCommand::Edit(edit) => {
                if self.survival.is_none() && !self.sim.apply(edit) {
                    debug!("refused {edit:?}: no Edit changes a Planet's floor");
                }
            }
            SimCommand::DigHeld { life, aim } if life == self.life => {
                self.digging = aim.filter(|aim| self.valid_aim(*aim));
                self.dig_hold
                    .target(&self.sim, self.digging.map(|aim| position(aim.hit.cell)));
            }
            SimCommand::PlaceCarried {
                life,
                sequence,
                aim,
            } if life == self.life && sequence > self.last_place => {
                self.last_place = sequence;
                let note = if !self.valid_aim(aim) || aim.hit.normal == IVec3::ZERO {
                    Some("Aim at a solid face within reach")
                } else {
                    let pos = self
                        .sim
                        .bounds()
                        .canonical_cell(position(aim.hit.cell + aim.hit.normal));
                    if self.body.as_ref().is_none_or(|body| {
                        body.immersed
                            .iter()
                            .any(|c| self.sim.bounds().canonical_cell(c.pos) == pos)
                    }) {
                        Some("Your body occupies this Cell")
                    } else if let Some(state) = &mut self.survival {
                        let inv = &mut state.inventory;
                        match inv.selected_stack() {
                            None => Some("The selected slot is empty"),
                            Some(stack) if inv.grams > stack.mass_grams => {
                                Some("Placement Mass exceeds the stack")
                            }
                            Some(_) if inv.place(&mut self.sim, pos) => None,
                            Some(_) => Some(placement_refusal(
                                self.sim.elements().get(self.sim.get(pos).element).phase,
                            )),
                        }
                    } else {
                        None
                    }
                };
                self.action_note = note.map(|m| (self.tick_count + 12, m));
            }
            SimCommand::SelectHotbar { life, selected } => {
                if !self.frozen
                    && life == self.life
                    && selected < sim::HOTBAR_SLOTS
                    && let Some(state) = &mut self.survival
                {
                    let inventory = &mut state.inventory;
                    inventory.selected = selected;
                    clamp_placement_mass(inventory, self.sim.elements());
                    let (selected, grams) = (inventory.selected, inventory.grams);
                    self.send(SimUpdate::Selection { selected, grams });
                }
            }
            SimCommand::ArrangeInventory { life, arrangement } => {
                if !self.frozen
                    && life == self.life
                    && let Some(state) = &mut self.survival
                    && state.inventory.arrange(arrangement)
                {
                    clamp_placement_mass(&mut state.inventory, self.sim.elements());
                    let inventory = state.inventory;
                    self.send(SimUpdate::Inventory(Box::new(inventory)));
                }
            }
            SimCommand::PlacementMass { life, grams } => {
                if !self.frozen
                    && life == self.life
                    && let Some(state) = &mut self.survival
                {
                    let inventory = &mut state.inventory;
                    inventory.grams = grams;
                    clamp_placement_mass(inventory, self.sim.elements());
                    let (selected, grams) = (inventory.selected, inventory.grams);
                    self.send(SimUpdate::Selection { selected, grams });
                }
            }
            SimCommand::DigHeld { .. } | SimCommand::PlaceCarried { .. } => {}
            SimCommand::Body { life, contacts } => {
                if self.survival.is_some() && life == self.life {
                    self.body = Some(contacts);
                }
            }
            SimCommand::Focus(pos) if self.sim.is_mid_tick() => self.pending_focus = Some(pos),
            SimCommand::Focus(pos) => self.focus_on(pos),
            SimCommand::LoadAround { center, radius } => self.show_around(center, radius),
            SimCommand::Console(control, reply) => {
                let result = self.console(control);
                if let Some(reply) = reply {
                    let _ = reply.send(result);
                }
            }
            SimCommand::Pause => {
                self.dig_hold = Default::default();
                self.digging = None;
                self.paused = true;
            }
            SimCommand::Resume if self.paused => {
                self.paused = false;
                self.next_tick = Instant::now() + self.interval;
            }
            SimCommand::Step if self.paused && !self.frozen => self.tick(),
            SimCommand::Resume | SimCommand::Step => {}
            SimCommand::Freeze(request) => {
                self.dig_hold = Default::default();
                self.digging = None;
                self.frozen = true;
                // Everything the commands before changed reaches the game before the answer.
                self.send_active_region();
                self.send_changed_chunks(None);
                self.send(SimUpdate::Frozen {
                    request,
                    tick: self.tick_count,
                });
            }
            SimCommand::Unfreeze if self.frozen => {
                self.frozen = false;
                self.next_tick = Instant::now() + self.interval;
            }
            SimCommand::Unfreeze => {}
            SimCommand::ReplaceElements(elements) => {
                let check = if self.sim.bounds().floor_y().is_some() {
                    elements.check_bedrock()
                } else {
                    Ok(())
                };
                let answer = check.and_then(|()| self.sim.replace_elements(elements.clone()));
                self.send(SimUpdate::ElementsReplaced(answer.map(|()| elements)));
            }
            SimCommand::ReplaceSettings(settings) => {
                let answer = self.sim.set_settings(settings);
                self.send(SimUpdate::SettingsReplaced(answer));
            }
            SimCommand::Capture(reply) => {
                // Sending fails only if the asker has stopped waiting.
                let _ = reply.send(self.capture());
            }
            SimCommand::Shutdown => return ControlFlow::Break(()),
        }
        ControlFlow::Continue(())
    }

    fn console(&mut self, control: WorkerControl) -> String {
        match control {
            WorkerControl::Health(value) => {
                let health = self
                    .survival
                    .as_mut()
                    .map_or(&mut self.sandbox_body.health, |s| &mut s.vitals.health);
                if let Some(v) = value {
                    if v > self.physiology.max_health {
                        return "Health out of range".into();
                    }
                    *health = v;
                }
                let result = format!("{health} HP");
                if value.is_some() {
                    self.report(self.last_tick_duration);
                }
                result
            }
            WorkerControl::Temperature(value) => {
                let temp = self
                    .survival
                    .as_mut()
                    .map_or(&mut self.sandbox_body.temperature_k, |s| {
                        &mut s.vitals.temperature_k
                    });
                if let Some(v) = value {
                    if !(0.0..=10000.0).contains(&v) {
                        return "Temperature out of range".into();
                    }
                    *temp = v;
                }
                let result = format!("{temp} K");
                if value.is_some() {
                    self.report(self.last_tick_duration);
                }
                result
            }
            WorkerControl::Time(value) => {
                if let Some(m) = value {
                    if m >= 1440 {
                        return "Time out of range".into();
                    }
                    self.daylight.set_local_tick(
                        self.tick_count,
                        (u64::from(m) * TICKS_PER_DAY).div_ceil(1440),
                    );
                    self.send(SimUpdate::Daylight(self.daylight));
                }
                let minutes = self.daylight.local_tick(self.tick_count) * 1440 / TICKS_PER_DAY;
                format!("{:02}:{:02}", minutes / 60, minutes % 60)
            }
            WorkerControl::Rate(value) => {
                if let Some(v) = value {
                    if !(0.1..=100.).contains(&v) {
                        return "Rate out of range".into();
                    }
                    self.rate = v;
                    self.interval = Duration::from_secs_f64(1. / v);
                    self.next_tick = Instant::now() + self.interval;
                    self.report(self.last_tick_duration);
                }
                format!("{} Ticks/s", self.rate)
            }
            WorkerControl::Status => format!(
                "{} at Tick {}",
                if self.paused { "Stopped" } else { "Running" },
                self.tick_count
            ),
        }
    }

    /// The simulation as it stands, with its rules and what its terrain comes from.
    fn capture(&self) -> SimCapture {
        capture_of(
            &self.sim,
            &self.generation,
            self.survival,
            self.sandbox_body,
            self.daylight,
        )
    }

    /// Moves the focus to `pos`, and logs where the Active Region goes if it moves.
    fn focus_on(&mut self, pos: CellPos) {
        let before = self.sim.active_region();
        self.sim.focus_on(pos);
        let region = self.sim.active_region();
        if region != before {
            let (min, max) = (region.min(), region.max());
            info!(
                "the Active Region moved to Chunks ({}, {}, {}) to ({}, {}, {}), following the \
                 focus to ({}, {}, {})",
                min.x, min.y, min.z, max.x, max.y, max.z, pos.x, pos.y, pos.z,
            );
        }
    }

    /// Tells the game where the Active Region is, if it has moved since the game was last told.
    fn send_active_region(&mut self) {
        let region = self.sim.active_region();
        if self.region_sent != Some(region) {
            self.region_sent = Some(region);
            self.send(SimUpdate::ActiveRegion(region));
        }
    }

    fn valid_aim(&self, aim: SurvivalAim) -> bool {
        use crate::player::raycast::{REACH, raycast};
        let canonical = |p| self.sim.bounds().canonical_cell(p);
        !self.paused
            && !self.frozen
            && aim.origin.is_finite()
            && aim.direction.is_finite()
            && self.body.as_ref().is_some_and(|body| {
                canonical(body.head) == canonical(position(aim.origin.floor().as_ivec3()))
            })
            && raycast(aim.origin, aim.direction, REACH, |p| {
                self.sim
                    .elements()
                    .get(self.sim.get(position(p)).element)
                    .phase
                    == sim::Phase::Solid
            }) == Some(aim.hit)
    }

    fn advance_dig(&mut self) {
        if self.digging.is_some_and(|aim| self.valid_aim(aim)) {
            if let Some(state) = &mut self.survival
                && self.dig_hold.advance(&mut self.sim, &mut state.inventory) == Some(false)
            {
                let floor = self
                    .digging
                    .is_some_and(|aim| self.sim.bounds().floor_y() == Some(aim.hit.cell.y));
                self.action_note = Some((
                    self.tick_count + 12,
                    if floor {
                        "The Planet floor cannot be dug"
                    } else {
                        "No inventory capacity for this stack"
                    },
                ));
            }
        } else {
            self.dig_hold = Default::default();
            self.digging = None;
        }
    }

    /// Runs a Tick stage by stage, handling the commands that may apply between two stages and
    /// sending the game what they changed, then the player's turn and the report.
    fn tick(&mut self) {
        let started = Instant::now();
        // A dig that completes lands before the stages, so the game sees it as the Tick starts
        // and the stages move matter into the dug Cell.
        self.advance_dig();
        self.send_changed_chunks(None);
        self.sim.begin_tick();
        while !self.sim.advance_tick() {
            self.handle_mid_tick();
            self.send_changed_chunks(None);
        }
        self.advance_body();
        let tick_duration = started.elapsed();
        self.send_changed_chunks(None);
        self.last_tick_duration = tick_duration;
        self.report(tick_duration);
        // As if it had arrived between this Tick and the next, where it would have waited before.
        if let Some(pos) = self.pending_focus.take() {
            self.focus_on(pos);
        }
    }

    /// The Survival player's turn after a Tick, once the game has said what their body touches.
    /// A death restores the body at once and starts the next life, which waits for the game to
    /// return the player to the spawn and send their new contacts.
    fn advance_body(&mut self) {
        let (Some(state), Some(contacts)) = (&mut self.survival, &self.body) else {
            return;
        };
        if self
            .sim
            .advance_body(&mut state.vitals, contacts, &self.physiology)
            .died
        {
            state.vitals.respawn(&self.physiology);
            self.dig_hold = Default::default();
            self.digging = None;
            self.action_note = Some((self.tick_count + 16, "Respawned"));
            self.life += 1;
            self.body = None;
            let spawn = state.spawn;
            info!(
                "the player died, and returns to ({}, {}, {})",
                spawn.x, spawn.y, spawn.z
            );
        }
    }

    /// Sends the game how the simulation is doing, after a Tick that took `tick_duration`.
    fn report(&mut self, tick_duration: Duration) {
        let stats = self.sim.stats();
        self.tick_count = stats.tick_count;
        let survival = self.survival.map(|state| SurvivalReport {
            dig_progress: self.dig_hold.progress(&self.sim),
            action_note: self
                .action_note
                .filter(|(until, _)| self.tick_count < *until)
                .map(|(_, m)| m),
            inventory: state.inventory,
            vitals: state.vitals,
            life: self.life,
            spawn: state.spawn,
        });
        self.send(SimUpdate::Report(Box::new(SimReport {
            sandbox_body: self.sandbox_body,
            target_rate: self.rate,
            tick: stats.tick_count,
            tick_duration,
            stats,
            survival,
            biome: self.biomes.as_ref().map(|generator| {
                let focus = self.sim.focus();
                generator.biome(focus.x, focus.z)
            }),
        })));
    }

    /// Moves render distance to `radius` around `center`: Chunks beyond it leave the game's view,
    /// and Chunks within it that the game lacks are queued to be shown, by their canonical
    /// addresses.
    fn show_around(&mut self, center: ChunkPos, radius: RenderDistance) {
        let bounds = self.sim.bounds();
        let view = ChunkBox::around(center, radius, bounds);
        let mut leaving: Vec<ChunkPos> = self
            .shown
            .iter()
            .copied()
            .filter(|&pos| !view.contains(pos))
            .collect();
        leaving.sort();
        for pos in leaving {
            self.shown.remove(&pos);
            self.send(SimUpdate::ChunkLeftView(pos));
        }
        let mut entering: Vec<ChunkPos> = view
            .local_chunks()
            .filter(|&pos| !self.shown.contains(&bounds.canonical_chunk(pos)))
            .collect();
        entering.sort_by_key(|&pos| distance_squared(pos, center));
        self.to_show = (entering.into_iter())
            .map(|pos| bounds.canonical_chunk(pos))
            .collect();
        self.view = Some(view);
    }

    /// Loads the nearest queued Chunk the game lacks, if any, and sends it.
    fn show_next_chunk(&mut self) {
        while let Some(pos) = self.to_show.pop_front() {
            if !self.shown.contains(&pos) {
                self.sim.load(pos);
                self.send_changed_chunks(Some(pos));
                return;
            }
        }
    }

    /// Sends the game every Chunk within render distance that has loaded or changed since the
    /// last call, and `also`. A Chunk that holds nothing but Vacuum since it loaded isn't stored,
    /// so it isn't sent. A changed Chunk beyond render distance isn't sent either, but it will be
    /// once it enters, since the game lacks it.
    fn send_changed_chunks(&mut self, also: Option<ChunkPos>) {
        let mut chunks = self.sim.take_changed_chunks();
        if let Some(pos) = also
            && !chunks.contains(&pos)
        {
            chunks.push(pos);
        }
        for pos in chunks {
            if self.view.is_some_and(|view| !view.contains(pos)) {
                continue;
            }
            if let Some(cells) = self.sim.chunk_cells(pos) {
                let cells = Arc::from(cells);
                self.shown.insert(pos);
                self.send(SimUpdate::Chunk(ChunkUpdate { pos, cells }));
            }
        }
    }

    fn send(&self, update: SimUpdate) {
        // Sending fails only once the game's end is gone, and then a Shutdown is on its way, or
        // the commands channel is gone too.
        let _ = self.updates.send(update);
    }
}

/// A box of Chunks around a centre, from `min` to `max` inclusive, by their local addresses, within
/// the world's vertical limits. On a Planet, it holds a Chunk if it holds any of its addresses.
#[derive(Clone, Copy, Debug)]
struct ChunkBox {
    center: ChunkPos,
    min: ChunkPos,
    max: ChunkPos,
    bounds: Bounds,
}

impl ChunkBox {
    /// The box `radius` around `center`, narrowed along x and z to fit within a Planet of
    /// `bounds`, so it holds each Chunk once, and cut off at their vertical limits. It may then
    /// hold no Chunks at all.
    fn around(center: ChunkPos, radius: RenderDistance, bounds: Bounds) -> Self {
        let RenderDistance {
            horizontal: h,
            vertical: v,
        } = radius;
        let [h_x, h_z] = match bounds.wrap_chunks() {
            // 2 × h + 1 Chunks across, at most the Planet's size.
            Some([x, z]) => [x, z].map(|chunks| h.min((chunks as i32 - 1) / 2)),
            None => [h, h],
        };
        let layers = bounds.chunk_layers();
        Self {
            center,
            min: ChunkPos::new(
                center.x - h_x,
                (center.y - v).max(*layers.start()),
                center.z - h_z,
            ),
            max: ChunkPos::new(
                center.x + h_x,
                (center.y + v).min(*layers.end()),
                center.z + h_z,
            ),
            bounds,
        }
    }

    /// Whether the box holds the Chunk at `pos`, by any of its addresses.
    fn contains(self, pos: ChunkPos) -> bool {
        // The nearest address to the centre is in the box if any is: the box is narrower than
        // the Planet.
        let pos = self.bounds.nearest(pos, self.center);
        (self.min.x..=self.max.x).contains(&pos.x)
            && (self.min.y..=self.max.y).contains(&pos.y)
            && (self.min.z..=self.max.z).contains(&pos.z)
    }

    /// Every Chunk in the box, by its local address.
    fn local_chunks(self) -> impl Iterator<Item = ChunkPos> {
        let (min, max) = (self.min, self.max);
        (min.x..=max.x).flat_map(move |x| {
            (min.y..=max.y).flat_map(move |y| (min.z..=max.z).map(move |z| ChunkPos::new(x, y, z)))
        })
    }
}

/// The square of the straight-line distance between two Chunks, counted in Chunks.
pub(crate) fn distance_squared(a: ChunkPos, b: ChunkPos) -> i64 {
    let d = |a: i32, b: i32| i64::from(a - b).pow(2);
    d(a.x, b.x) + d(a.y, b.y) + d(a.z, b.z)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sealed_pocket_of_gas_or_liquid_refuses_placement_as_overpressurized() {
        assert_eq!(placement_refusal(Phase::Gas), "Overpressurized");
        assert_eq!(placement_refusal(Phase::Liquid), "Overpressurized");
        assert_eq!(
            placement_refusal(Phase::Solid),
            "A solid occupies this Cell"
        );
    }

    #[test]
    fn the_shipped_settings_are_the_defaults_with_heat_conduction_sped_up() {
        let settings: SimSettings = ron::from_str(include_str!("../assets/sim_settings.ron"))
            .expect("the shipped settings file parses");
        let expected = SimSettings {
            conduction_multiplier: 1_000.0,
            ..SimSettings::default()
        };
        assert_eq!(settings, expected);
        assert_eq!(settings.validate(), Ok(()));
    }

    #[test]
    fn render_distance_stops_at_a_planets_own_vertical_limits() {
        // The prototype Planet runs from y = −32 up to 128, Chunk layers −1 to 3, so render
        // distance, 3 layers each way from layer 0, keeps to those 5 of its 7.
        let bounds = Bounds::wrapped(16, 16)
            .with_vertical_limits(-32, 128)
            .with_floor();
        let view = ChunkBox::around(ChunkPos::new(0, 0, 0), RENDER_DISTANCE, bounds);
        let chunks: Vec<ChunkPos> = view.local_chunks().collect();
        let layers: HashSet<i32> = chunks.iter().map(|chunk| chunk.y).collect();
        assert_eq!(layers, HashSet::from([-1, 0, 1, 2, 3]));
        // 13 × 13 columns, each 5 Chunks tall.
        assert_eq!(chunks.len(), 13 * 13 * 5);
        assert!(!view.contains(ChunkPos::new(0, -2, 0)));
        assert!(!view.contains(ChunkPos::new(0, 4, 0)));
        // Above the Planet's ceiling, render distance holds nothing at all.
        let above = ChunkBox::around(ChunkPos::new(0, 10, 0), RENDER_DISTANCE, bounds);
        assert_eq!(above.local_chunks().count(), 0);
    }
}
