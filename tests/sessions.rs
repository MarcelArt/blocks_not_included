//! World sessions in a headless `App` (`docs/plans/18-world-sessions.md`): opening a World,
//! closing it and opening another, loading a saved player, pausing, and who the keyboard and mouse
//! are for.
//!
//! The simulation runs on a thread of its own, at 5 Ticks per second, so these tests wait in real
//! time, with generous timeouts. Keys and mouse buttons go in as the messages a window sends, so
//! the input policy reads them as it does in the game. There is no real window: a stand-in
//! primary window entity holds the cursor options the policy sets.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use bevy::asset::AssetPlugin;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::MouseButtonInput;
use bevy::input::{ButtonState, InputPlugin};
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use bevy_egui::input::EguiWantsInput;
use blocks_not_included::debug_panel::{DebugPanelPlugin, SimClock};
use blocks_not_included::input_policy::{InputPolicy, InputPolicyPlugin};
use blocks_not_included::player::movement::{
    Body, FLY_SPEED, MoveMode, RUN_SPEED, SNEAK_SPEED, WALK_SPEED,
};
use blocks_not_included::player::{AwaitingSpawn, Player, PlayerPlugin};
use blocks_not_included::render::{ChunkLayer, ChunkMesh, ChunkMeshPlugin};
use blocks_not_included::saves::{PlayerState, WorldSave};
use blocks_not_included::session::{
    CloseWorld, OpenWorld, Play, Session, SessionPlugin, WorldStart,
};
use blocks_not_included::sim_bridge::{
    Elements, Generation, RENDER_DISTANCE, ReplaceOutcome, SimBridge, SimBridgePlugin, SimCapture,
    SimCommand, SimFocus, SimReport, SimStart, TickRate,
};
use blocks_not_included::sim_files::{SettingsFile, SimFilesPlugin};
use blocks_not_included::tools::{Aim, GodToolsPlugin, cell_of};
use blocks_not_included::world::WorldView;
use sim::{
    CHUNK_SIZE, Cell, CellPos, ChunkPos, ChunkSource, Edit, Element, ElementId, ElementTable,
    Phase, SimSettings, Simulation,
};

/// Far longer than anything here should take, so a slow machine doesn't fail a test.
const TIMEOUT: Duration = Duration::from_secs(20);

const SHIPPED_ELEMENTS: &str = include_str!("../assets/elements.ron");
const SHIPPED_SETTINGS: &str = include_str!("../assets/sim_settings.ron");

// --- Worlds ---

/// TestRock up to `y = 4`, and TestGas above it, so every Chunk holds something and loads into
/// the world view. Records when it is dropped, if asked to: the simulation owns its source, so
/// once it is dropped, the simulation is gone too.
struct GroundSource {
    rock: ElementId,
    gas: ElementId,
    dropped: Option<Arc<AtomicBool>>,
}

impl GroundSource {
    fn new(rock: ElementId, gas: ElementId) -> Self {
        Self {
            rock,
            gas,
            dropped: None,
        }
    }
}

impl ChunkSource for GroundSource {
    fn generate(&self, chunk: ChunkPos) -> Vec<Cell> {
        (0..CHUNK_SIZE.pow(3))
            .map(|i| {
                // Cells are listed x fastest, then z, then y.
                let y = chunk.origin().y + (i / (CHUNK_SIZE * CHUNK_SIZE)) as i32;
                if y <= 4 {
                    rock_cell(self.rock)
                } else {
                    gas_cell(self.gas)
                }
            })
            .collect()
    }
}

impl Drop for GroundSource {
    fn drop(&mut self) {
        if let Some(dropped) = &self.dropped {
            dropped.store(true, Ordering::SeqCst);
        }
    }
}

fn rock_cell(rock: ElementId) -> Cell {
    Cell {
        element: rock,
        mass_grams: 1_000,
        temperature_k: 300.0,
    }
}

fn gas_cell(gas: ElementId) -> Cell {
    Cell {
        element: gas,
        mass_grams: 1_000,
        temperature_k: 300.0,
    }
}

/// Vacuum, TestRock and TestGas. Neither conducts heat, and the gas is spread evenly, so the
/// world never changes by itself.
fn elements() -> (ElementTable, ElementId, ElementId) {
    let mut elements = ElementTable::new();
    let rock = elements.add(Element::new("TestRock").density(1_000.0).specific_heat(1.0));
    let gas = elements.add(
        Element::new("TestGas")
            .phase(Phase::Gas)
            .density(1.0)
            .specific_heat(1.0),
    );
    (elements, rock, gas)
}

/// A new World of [`GroundSource`]: the player spawns on the ground at the origin.
fn new_world(dropped: Option<Arc<AtomicBool>>) -> WorldStart {
    let (elements, rock, gas) = elements();
    let source = GroundSource {
        dropped,
        ..GroundSource::new(rock, gas)
    };
    WorldStart {
        sim: SimStart::fresh(elements, SimSettings::default(), Box::new(source)),
        player: None,
    }
}

/// A saved World of [`GroundSource`] after `ticks` Ticks, with the focus at `player`'s feet and
/// `player` as saved.
fn saved_world(player: PlayerState, ticks: u64) -> WorldStart {
    let (elements, rock, gas) = elements();
    let mut sim = Simulation::with_source(elements.clone(), Box::new(GroundSource::new(rock, gas)));
    sim.focus_on(cell_of_feet(player.body.feet));
    for _ in 0..ticks {
        sim.tick();
    }
    let capture = SimCapture {
        checkpoint: sim.checkpoint(),
        elements,
        settings: SimSettings::default(),
        generation: None,
    };
    let sim = SimStart::restored(capture, Box::new(GroundSource::new(rock, gas)))
        .expect("the capture restores");
    WorldStart {
        sim,
        player: Some(player),
    }
}

fn cell_of_feet(feet: Vec3) -> CellPos {
    let cell = feet.floor().as_ivec3();
    CellPos::new(cell.x, cell.y, cell.z)
}

/// A walking player in mid-air at `feet`, falling at 1 m/s, looking `pitch` up or down.
fn falling_player(feet: Vec3, pitch: f32) -> PlayerState {
    PlayerState {
        body: Body {
            feet,
            velocity: Vec3::new(0.0, -1.0, 0.0),
            mode: MoveMode::Walk,
            grounded: false,
        },
        yaw: 0.5,
        pitch,
    }
}

// --- The app ---

/// The primary window's stand-in.
#[derive(Resource)]
struct TestWindow(Entity);

/// Every [`ReplaceOutcome`] the app has received, oldest first. Messages are cleared after two
/// frames, so a system copies them here.
#[derive(Resource, Default)]
struct Outcomes(Vec<ReplaceOutcome>);

/// A headless app with everything a World needs but drawing: the session, the input policy, the
/// sim bridge and its files, the player, the Chunk meshes, the god tools and the debug panel.
fn session_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        InputPlugin,
        AssetPlugin {
            file_path: concat!(env!("CARGO_MANIFEST_DIR"), "/assets").into(),
            watch_for_changes_override: Some(false),
            ..default()
        },
    ))
    // For the god tools' outline. Gizmos look for skinned meshes too.
    .add_plugins(bevy::gizmos::GizmoPlugin)
    .init_asset::<bevy::mesh::skinning::SkinnedMeshInverseBindposes>()
    .add_plugins(bevy::image::ImagePlugin::default())
    .init_asset::<Mesh>()
    .init_asset::<StandardMaterial>()
    // egui itself needs a renderer. Nothing here is drawn, so egui never wants input.
    .init_resource::<EguiWantsInput>()
    .add_plugins((
        SessionPlugin,
        InputPolicyPlugin,
        SimBridgePlugin,
        SimFilesPlugin,
        PlayerPlugin,
        ChunkMeshPlugin,
        GodToolsPlugin,
        DebugPanelPlugin,
    ))
    .init_resource::<Outcomes>()
    .add_systems(
        Update,
        |mut outcomes: MessageReader<ReplaceOutcome>, mut seen: ResMut<Outcomes>| {
            seen.0.extend(outcomes.read().cloned());
        },
    );
    let window = app
        .world_mut()
        .spawn((Window::default(), CursorOptions::default(), PrimaryWindow))
        .id();
    app.insert_resource(TestWindow(window));
    // Startup.
    app.update();
    app
}

fn open(app: &mut App, start: WorldStart) {
    app.world_mut().commands().queue(OpenWorld(start));
    app.world_mut().flush();
    app.update();
}

fn close(app: &mut App) {
    app.world_mut().commands().queue(CloseWorld);
    app.world_mut().flush();
    app.update();
}

fn send(app: &App, command: SimCommand) {
    app.world().resource::<SimBridge>().send(command);
}

fn tick(app: &App) -> u64 {
    app.world().resource::<SimReport>().tick
}

fn view(app: &App) -> &WorldView {
    app.world().resource::<WorldView>()
}

fn play(app: &App) -> Option<Play> {
    app.world()
        .get_resource::<State<Play>>()
        .map(|state| *state.get())
}

/// The player's body and camera rotation, and whether they are held while Chunks load.
fn player(app: &mut App) -> Option<(Body, Quat, Option<AwaitingSpawn>)> {
    app.world_mut()
        .query::<(&Player, &Transform, Option<&AwaitingSpawn>)>()
        .iter(app.world())
        .next()
        .map(|(player, transform, awaiting)| (**player, transform.rotation, awaiting.copied()))
}

fn player_released(app: &mut App) -> bool {
    player(app).is_some_and(|(_, _, awaiting)| awaiting.is_none())
}

fn chunk_meshes(app: &mut App) -> Vec<ChunkMesh> {
    app.world_mut()
        .query::<&ChunkMesh>()
        .iter(app.world())
        .copied()
        .collect()
}

fn cursor(app: &App) -> CursorOptions {
    let window = app.world().resource::<TestWindow>().0;
    app.world()
        .get::<CursorOptions>(window)
        .expect("the window's cursor options")
        .clone()
}

fn captured(cursor: &CursorOptions) -> bool {
    cursor.grab_mode == CursorGrabMode::Locked && !cursor.visible
}

fn key(app: &mut App, key_code: KeyCode, state: ButtonState) {
    let window = app.world().resource::<TestWindow>().0;
    app.world_mut().write_message(KeyboardInput {
        key_code,
        logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
        state,
        text: None,
        repeat: false,
        window,
    });
}

/// Presses and releases `key_code` over two frames.
fn tap(app: &mut App, key_code: KeyCode) {
    key(app, key_code, ButtonState::Pressed);
    app.update();
    key(app, key_code, ButtonState::Released);
    app.update();
}

fn mouse(app: &mut App, button: MouseButton, state: ButtonState) {
    let window = app.world().resource::<TestWindow>().0;
    app.world_mut().write_message(MouseButtonInput {
        button,
        state,
        window,
    });
}

/// Asks the simulation for a capture and waits for it.
fn capture(app: &App) -> SimCapture {
    app.world()
        .resource::<SimBridge>()
        .capture()
        .recv_timeout(TIMEOUT)
        .expect("the capture arrives")
}

/// Runs frames for `duration`, checking `each` after every one.
fn update_for(app: &mut App, duration: Duration, mut each: impl FnMut(&mut App)) {
    let start = Instant::now();
    while start.elapsed() < duration {
        app.update();
        each(app);
        thread::sleep(Duration::from_millis(5));
    }
}

/// Runs frames until `done` holds, failing the test after [`TIMEOUT`].
fn update_until(app: &mut App, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    let start = Instant::now();
    loop {
        app.update();
        if done(app) {
            return;
        }
        assert!(start.elapsed() < TIMEOUT, "timed out waiting until {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

/// Whether `pos` lies within render distance of the Chunk at `centre`.
fn within_render_distance(pos: ChunkPos, centre: ChunkPos) -> bool {
    let (h, v) = (RENDER_DISTANCE.horizontal, RENDER_DISTANCE.vertical);
    (pos.x - centre.x).abs() <= h && (pos.y - centre.y).abs() <= v && (pos.z - centre.z).abs() <= h
}

// --- Tests ---

#[test]
fn a_world_opened_after_another_closes_starts_from_nothing_of_the_first() {
    let mut app = session_app();
    // Nothing runs until a World opens.
    assert!(app.world().get_resource::<SimBridge>().is_none());

    let (_, rock, _) = elements();
    let a_dropped = Arc::new(AtomicBool::new(false));
    open(&mut app, new_world(Some(Arc::clone(&a_dropped))));
    update_until(&mut app, "World A's player spawns", player_released);
    update_until(&mut app, "World A's Chunks are drawn", |app| {
        !chunk_meshes(app).is_empty()
    });
    // An Edit only World A has: a Cell of TestRock in the gas above its ground.
    let edited = CellPos::new(3, 10, 3);
    send(
        &app,
        SimCommand::Edit(Edit::Place {
            pos: edited,
            cell: rock_cell(rock),
        }),
    );
    update_until(&mut app, "World A's Edit shows up", |app| {
        view(app).cell(edited) == Some(rock_cell(rock))
    });

    // Render distance is still loading and meshing as World A closes.
    close(&mut app);

    assert_eq!(
        app.world().resource::<State<Session>>().get(),
        &Session::Closed
    );
    assert!(
        a_dropped.load(Ordering::SeqCst),
        "World A's simulation thread was still running"
    );
    let world = app.world();
    assert!(world.get_resource::<SimBridge>().is_none());
    assert!(world.get_resource::<WorldView>().is_none());
    assert!(world.get_resource::<Elements>().is_none());
    assert!(world.get_resource::<SimFocus>().is_none());
    assert!(world.get_resource::<SimReport>().is_none());
    assert!(world.get_resource::<TickRate>().is_none());
    assert!(player(&mut app).is_none(), "the player and camera remain");
    assert!(
        chunk_meshes(&mut app).is_empty(),
        "World A's Chunks are drawn"
    );
    assert!(!captured(&cursor(&app)), "the cursor stays captured");

    // World B: saved after 3 Ticks, its player standing 64 Chunks along x from the origin, so far
    // beyond render distance of anything World A had.
    let far = PlayerState {
        body: Body {
            grounded: true,
            ..Body::standing_at(Vec3::new(2_048.5, 5.0, 0.5))
        },
        yaw: 0.0,
        pitch: 0.0,
    };
    let far_chunk = ChunkPos::of(cell_of_feet(far.body.feet));
    open(&mut app, saved_world(far, 3));
    update_until(&mut app, "World B's player is released", player_released);

    // For a second of meshing, every Chunk in view and every Chunk drawn is World B's.
    update_for(&mut app, Duration::from_secs(1), |app| {
        for (pos, _) in view(app).chunks() {
            assert!(within_render_distance(pos, far_chunk), "{pos:?} is in view");
        }
        for mesh in chunk_meshes(app) {
            assert!(
                within_render_distance(mesh.pos, far_chunk),
                "{:?} is drawn",
                mesh.pos
            );
        }
    });
    assert!(!chunk_meshes(&mut app).is_empty(), "World B isn't drawn");
    assert_eq!(view(&app).cell(edited), None);
    // World B's simulation carries on from its own 3 Ticks, and knows nothing of World A's Edit.
    assert!(tick(&app) >= 3, "Tick {}", tick(&app));
    let captured = capture(&app);
    assert!(captured.checkpoint.tick_count >= 3);
    assert!(
        !captured
            .checkpoint
            .chunks
            .contains_key(&ChunkPos::of(edited))
    );

    // World B again, from its save: render distance loads around the same Chunk as last time,
    // which the Chunks above the Active Region need before the player is released.
    close(&mut app);
    open(&mut app, saved_world(far, 3));
    update_until(
        &mut app,
        "World B's player is released again",
        player_released,
    );
}

/// Every focus the app has had, at the end of each frame of a World.
#[derive(Resource, Default)]
struct FocusSeen(Vec<CellPos>);

#[test]
fn a_saved_flying_player_far_from_the_origin_carries_on_where_they_were() {
    let elements = ElementTable::from_ron(SHIPPED_ELEMENTS).expect("the shipped Elements");
    let settings: SimSettings = ron::from_str(SHIPPED_SETTINGS).expect("the shipped settings");
    let generation = Generation {
        seed: 7,
        elements: elements.clone(),
    };
    let generator = generation
        .generator()
        .expect("the shipped Elements suffice");
    // High over terrain 2 km from the origin, flying.
    let saved = PlayerState {
        body: Body {
            feet: Vec3::new(2_000.5, 120.25, -1_500.5),
            velocity: Vec3::new(12.0, 0.0, 0.0),
            mode: MoveMode::Fly,
            grounded: false,
        },
        yaw: 2.0,
        pitch: -0.4,
    };
    let focus = cell_of_feet(saved.body.feet);
    // A Cell of Granite in the open sky beside the player, which only the save holds: generated,
    // its Chunk has nothing solid to draw.
    let granite_pos = CellPos::new(2_003, 121, -1_499);
    let granite_chunk = ChunkPos::of(granite_pos);
    let generated = generator.generate(granite_chunk);
    assert!(
        generated
            .iter()
            .all(|cell| elements.get(cell.element).phase != Phase::Solid),
        "the test needs a Chunk of open sky"
    );
    let mut sim = Simulation::with_source(elements.clone(), Box::new(generator));
    sim.set_settings(settings.clone()).expect("valid settings");
    sim.focus_on(focus);
    let granite = elements.id_of("Granite").expect("Granite");
    sim.apply(Edit::Place {
        pos: granite_pos,
        cell: cell_of(granite, 293.15, &elements),
    });
    let save = WorldSave {
        capture: SimCapture {
            checkpoint: sim.checkpoint(),
            elements,
            settings,
            generation: Some(generation),
        },
        player: saved,
    };
    drop(sim);

    let mut app = session_app();
    app.init_resource::<FocusSeen>().add_systems(
        Last,
        |focus: Option<Res<SimFocus>>, mut seen: ResMut<FocusSeen>| {
            seen.0.extend(focus.map(|focus| focus.0));
        },
    );
    open(
        &mut app,
        WorldStart::load_game(save).expect("the save loads"),
    );

    // Held while the Chunks around them load, as saved.
    let (body, rotation, awaiting) = player(&mut app).expect("the player");
    assert_eq!(awaiting, Some(AwaitingSpawn::AsSaved));
    assert_eq!(body, saved.body);
    assert!(rotation.abs_diff_eq(saved.rotation(), 1e-6));
    update_until(&mut app, "the player is released", |app| {
        let (body, _, awaiting) = player(app).expect("the player");
        if awaiting.is_some() {
            assert_eq!(body, saved.body, "the player moved while held");
        }
        awaiting.is_none()
    });
    // Released once the Chunk they are in and all 26 around it had loaded.
    let centre = ChunkPos::of(focus);
    for x in -1..=1 {
        for y in -1..=1 {
            for z in -1..=1 {
                let pos = ChunkPos::new(centre.x + x, centre.y + y, centre.z + z);
                assert!(view(&app).chunk(pos).is_some(), "{pos:?} isn't loaded");
            }
        }
    }
    update_until(&mut app, "the Granite is drawn", |app| {
        chunk_meshes(app).contains(&ChunkMesh {
            pos: granite_chunk,
            layer: ChunkLayer::Solid,
        })
    });

    // Flying with no keys held, the body stays where it was saved, and still flies.
    let (body, rotation, _) = player(&mut app).expect("the player");
    assert_eq!(body.feet, saved.body.feet);
    assert_eq!(body.mode, MoveMode::Fly);
    let (yaw, pitch, _) = rotation.to_euler(EulerRot::YXZ);
    // Rounding through a quaternion and back.
    assert!((yaw - saved.yaw).abs() < 1e-5, "yaw {yaw}");
    assert!((pitch - saved.pitch).abs() < 1e-5, "pitch {pitch}");
    // The focus was the save's from the first frame on.
    let seen = &app.world().resource::<FocusSeen>().0;
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|&seen| seen == focus), "{seen:?}");
    // Every Chunk drawn lies around the saved player, none around the origin.
    for mesh in chunk_meshes(&mut app) {
        assert!(
            within_render_distance(mesh.pos, ChunkPos::of(focus)),
            "{:?} is drawn",
            mesh.pos
        );
    }
}

/// Sets the settings file's `conduction_multiplier`, as a hot reload of the file would, once the
/// asset server has loaded it.
fn reload_settings(app: &mut App, conduction_multiplier: f32) {
    update_until(app, "the settings file loads", |app| {
        !app.world().resource::<Assets<SettingsFile>>().is_empty()
    });
    let mut files = app.world_mut().resource_mut::<Assets<SettingsFile>>();
    let id = files.ids().next().expect("the settings file");
    files.get_mut(id).expect("loaded").0.conduction_multiplier = conduction_multiplier;
}

fn outcomes(app: &App) -> &[ReplaceOutcome] {
    &app.world().resource::<Outcomes>().0
}

/// Everything a pause must hold still: the Tick count, the player's pose, and the simulation.
fn frozen_state(app: &mut App) -> (u64, Body, Quat, SimCapture) {
    let (body, rotation, _) = player(app).expect("the player");
    (tick(app), body, rotation, capture(app))
}

#[test]
fn a_pause_with_the_clock_running_holds_the_world_still_until_resumed() {
    let mut app = session_app();
    // Falling from high up, so the pose changes on every frame of play.
    open(
        &mut app,
        saved_world(falling_player(Vec3::new(0.5, 60.0, 0.5), 0.0), 0),
    );
    update_until(&mut app, "the player is released", player_released);
    update_until(&mut app, "the clock runs", |app| tick(app) >= 2);
    assert!(captured(&cursor(&app)));

    key(&mut app, KeyCode::Escape, ButtonState::Pressed);
    app.update();
    // The same frame Esc goes down, input stops being gameplay and the cursor shows.
    assert!(!app.world().resource::<InputPolicy>().gameplay);
    assert!(!captured(&cursor(&app)));
    assert!(matches!(play(&app), Some(Play::Pausing | Play::Paused)));
    key(&mut app, KeyCode::Escape, ButtonState::Released);
    update_until(&mut app, "the simulation acknowledges the pause", |app| {
        play(app) == Some(Play::Paused)
    });
    let paused = frozen_state(&mut app);

    // Neither the debug clock's Step, from its key or sent straight to the simulation, nor a hot
    // reload changes the paused World.
    tap(&mut app, KeyCode::KeyN);
    send(&app, SimCommand::Step);
    reload_settings(&mut app, 3.0);
    update_for(&mut app, Duration::from_secs(1), |_| {});
    assert_eq!(frozen_state(&mut app), paused);
    assert!(outcomes(&app).is_empty(), "{:?}", outcomes(&app));

    tap(&mut app, KeyCode::Escape);
    assert_eq!(play(&app), Some(Play::Running));
    assert!(captured(&cursor(&app)));
    // The clock runs again, the reload held back during the pause is taken up, and the player
    // falls on.
    update_until(&mut app, "the clock runs again", |app| tick(app) > paused.0);
    update_until(&mut app, "the held-back reload is answered", |app| {
        !outcomes(app).is_empty()
    });
    assert_eq!(outcomes(&app), [ReplaceOutcome::Settings(Ok(()))]);
    assert_eq!(capture(&app).settings.conduction_multiplier, 3.0);
    let (body, _, _) = player(&mut app).expect("the player");
    assert!(body.feet.y < paused.1.feet.y, "the player stopped falling");
}

#[test]
fn a_pause_with_the_clock_stopped_resumes_with_it_still_stopped() {
    let mut app = session_app();
    open(
        &mut app,
        saved_world(falling_player(Vec3::new(0.5, 60.0, 0.5), 0.0), 0),
    );
    update_until(&mut app, "the player is released", player_released);
    update_until(&mut app, "the clock runs", |app| tick(app) >= 1);

    // P stops the debug clock. A Tick may be under way; 0.6 s is three Tick intervals.
    tap(&mut app, KeyCode::KeyP);
    assert!(app.world().resource::<SimClock>().paused);
    update_for(&mut app, Duration::from_millis(600), |_| {});
    let stopped_at = tick(&app);

    tap(&mut app, KeyCode::Escape);
    update_until(&mut app, "the simulation acknowledges the pause", |app| {
        play(app) == Some(Play::Paused)
    });
    let paused = frozen_state(&mut app);
    // While paused, the debug clock's keys do nothing, and a Step sent straight to the stopped
    // clock runs no Tick.
    tap(&mut app, KeyCode::KeyN);
    tap(&mut app, KeyCode::KeyP);
    send(&app, SimCommand::Step);
    update_for(&mut app, Duration::from_millis(600), |_| {});
    assert_eq!(frozen_state(&mut app), paused);
    assert!(app.world().resource::<SimClock>().paused);

    tap(&mut app, KeyCode::Escape);
    assert_eq!(play(&app), Some(Play::Running));
    // The debug clock is still stopped: five Tick intervals pass without a Tick, and N runs
    // exactly one.
    assert!(app.world().resource::<SimClock>().paused);
    update_for(&mut app, Duration::from_secs(1), |_| {});
    assert_eq!(tick(&app), stopped_at);
    tap(&mut app, KeyCode::KeyN);
    update_until(&mut app, "the Step's Tick", |app| tick(app) > stopped_at);
    update_for(&mut app, Duration::from_millis(600), |_| {});
    assert_eq!(tick(&app), stopped_at + 1);
    // The player fell on throughout: physics follows the pause, not the debug clock.
    let (body, _, _) = player(&mut app).expect("the player");
    assert!(body.feet.y < paused.1.feet.y, "the player stopped falling");
}

#[test]
fn holding_alt_frees_the_pointer_without_using_a_tool_while_physics_carries_on() {
    let (_, rock, _) = elements();
    let mut app = session_app();
    // 1.5 m above the ground, falling, looking straight down at it, with Dig in hand.
    let player_start = falling_player(Vec3::new(0.5, 6.5, 0.5), -1.55);
    open(&mut app, saved_world(player_start, 0));
    update_until(&mut app, "the player is released", player_released);
    assert!(app.world().resource::<InputPolicy>().gameplay);
    assert!(captured(&cursor(&app)));

    key(&mut app, KeyCode::AltLeft, ButtonState::Pressed);
    app.update();
    assert!(!app.world().resource::<InputPolicy>().gameplay);
    assert!(!captured(&cursor(&app)), "the cursor is still captured");
    let (before, _, _) = player(&mut app).expect("the player");
    // Clicks while Alt is held are for the debug panel.
    mouse(&mut app, MouseButton::Left, ButtonState::Pressed);
    update_until(&mut app, "the player lands", |app| {
        player(app).expect("the player").0.grounded
    });
    let (landed, _, _) = player(&mut app).expect("the player");
    assert!(
        landed.feet.y < before.feet.y,
        "physics stopped while Alt was held"
    );
    let target = app
        .world()
        .resource::<Aim>()
        .expect("the ground below is in reach")
        .cell;
    let target = CellPos::new(target.x, target.y, target.z);
    assert_eq!(view(&app).cell(target), Some(rock_cell(rock)));

    // Releasing Alt with the button still down captures the cursor again, but the click from
    // while it was free isn't a click on the world.
    key(&mut app, KeyCode::AltLeft, ButtonState::Released);
    app.update();
    assert!(app.world().resource::<InputPolicy>().gameplay);
    assert!(captured(&cursor(&app)));
    assert!(
        !app.world()
            .resource::<ButtonInput<MouseButton>>()
            .pressed(MouseButton::Left)
    );
    // Long enough for an Edit to come back: three Tick intervals.
    update_for(&mut app, Duration::from_millis(600), |_| {});
    assert_eq!(
        view(&app).cell(target),
        Some(rock_cell(rock)),
        "a tool was used"
    );

    // A fresh click on the world digs.
    mouse(&mut app, MouseButton::Left, ButtonState::Released);
    app.update();
    mouse(&mut app, MouseButton::Left, ButtonState::Pressed);
    update_until(&mut app, "the click digs", |app| {
        view(app).cell(target) == Some(Cell::VACUUM)
    });
}

#[test]
fn a_loaded_world_keeps_its_saved_rules_until_a_file_changes_during_play() {
    let mut app = session_app();
    // The settings file changes with no World open, just before one is loaded.
    reload_settings(&mut app, 3.0);
    app.update();
    // Saved with the default settings, unlike the shipped file's.
    open(
        &mut app,
        saved_world(falling_player(Vec3::new(0.5, 5.0, 0.5), 0.0), 0),
    );
    update_for(&mut app, Duration::from_millis(600), |_| {});
    assert!(outcomes(&app).is_empty(), "{:?}", outcomes(&app));
    assert_eq!(capture(&app).settings, SimSettings::default());

    // A change during play is taken up.
    reload_settings(&mut app, 4.0);
    update_until(&mut app, "the reload is answered", |app| {
        !outcomes(app).is_empty()
    });
    assert_eq!(outcomes(&app), [ReplaceOutcome::Settings(Ok(()))]);
    assert_eq!(capture(&app).settings.conduction_multiplier, 4.0);
}

/// Step 21 (`docs/plans/21-movement-controls.md`): in the game, two presses of Jump switch flying
/// on and off, and F no longer does. A first press is forgotten over a pause, or while Alt is
/// held. In flight Jump rises and Shift flies down. On foot, Ctrl widens the view while running,
/// without moving the camera from the body's eyes, and the view narrows again once running stops.
#[test]
fn jump_pressed_twice_switches_flying_and_running_widens_the_view() {
    let mut app = session_app();
    open(&mut app, new_world(None));
    update_until(&mut app, "the player stands on the ground", |app| {
        player(app).is_some_and(|(body, _, awaiting)| awaiting.is_none() && body.grounded)
    });
    let body = |app: &mut App| player(app).expect("the player").0;
    let clock = |app: &mut App, ms: u64| {
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            ms,
        )));
    };
    // Frames of 20 ms on the app's clocks.
    clock(&mut app, 20);

    tap(&mut app, KeyCode::KeyF);
    tap(&mut app, KeyCode::KeyF);
    assert_eq!(body(&mut app).mode, MoveMode::Walk, "F no longer flies");

    // Two taps of Space, 40 ms apart: the first jumps, and the second flies.
    tap(&mut app, KeyCode::Space);
    tap(&mut app, KeyCode::Space);
    assert_eq!(body(&mut app).mode, MoveMode::Fly);

    // Space rises, and Shift flies down: 12 m/s for 10 frames, then for 5.
    let hovering = body(&mut app).feet.y;
    for (held, frames, rise) in [(KeyCode::Space, 10, 2.4), (KeyCode::ShiftLeft, 5, -1.2)] {
        let from = body(&mut app).feet.y;
        key(&mut app, held, ButtonState::Pressed);
        for _ in 0..frames {
            app.update();
        }
        key(&mut app, held, ButtonState::Released);
        clock(&mut app, 0);
        app.update();
        clock(&mut app, 20);
        let risen = body(&mut app).feet.y - from;
        assert!((risen - rise).abs() < 1e-3, "{held:?}: {risen}");
    }
    assert!(body(&mut app).feet.y > hovering);
    // Long enough that the hold of Shift's companion press of Space is forgotten.
    clock(&mut app, 400);
    app.update();

    // While the clocks stand still, every press is within 300 ms of the last. A pause between
    // two forgets the first, and so does holding Alt.
    clock(&mut app, 0);
    tap(&mut app, KeyCode::Space);
    tap(&mut app, KeyCode::Escape);
    update_until(&mut app, "the World pauses", |app| {
        play(app) == Some(Play::Paused)
    });
    tap(&mut app, KeyCode::Escape);
    assert_eq!(play(&app), Some(Play::Running));
    tap(&mut app, KeyCode::Space);
    assert_eq!(
        body(&mut app).mode,
        MoveMode::Fly,
        "the pause forgot the first press"
    );
    clock(&mut app, 400);
    app.update();
    clock(&mut app, 0);
    tap(&mut app, KeyCode::Space);
    tap(&mut app, KeyCode::AltLeft);
    tap(&mut app, KeyCode::Space);
    assert_eq!(
        body(&mut app).mode,
        MoveMode::Fly,
        "Alt forgot the first press"
    );

    // Two more presses land, and the body falls back to the ground.
    clock(&mut app, 400);
    app.update();
    clock(&mut app, 20);
    tap(&mut app, KeyCode::Space);
    tap(&mut app, KeyCode::Space);
    assert_eq!(body(&mut app).mode, MoveMode::Walk);
    for _ in 0..100 {
        app.update();
    }
    assert!(body(&mut app).grounded);

    // Running: Ctrl and W for 0.5 s widen the view to 76°, then 0.3 s after letting go of W it
    // is back to 70°. The camera stays at the body's eyes throughout.
    let view = |app: &mut App| {
        let (player, transform, projection) = app
            .world_mut()
            .query::<(&Player, &Transform, &Projection)>()
            .single(app.world())
            .expect("the player's camera");
        assert_eq!(
            transform.translation,
            player.eyes(),
            "the camera left the eyes"
        );
        match projection {
            Projection::Perspective(perspective) => perspective.fov.to_degrees(),
            other => panic!("{other:?}"),
        }
    };
    assert!((view(&mut app) - 70.0).abs() < 1e-3);
    key(&mut app, KeyCode::ControlLeft, ButtonState::Pressed);
    key(&mut app, KeyCode::KeyW, ButtonState::Pressed);
    for _ in 0..25 {
        app.update();
        view(&mut app);
    }
    assert!((view(&mut app) - 76.0).abs() < 1e-3);
    key(&mut app, KeyCode::KeyW, ButtonState::Released);
    for _ in 0..15 {
        app.update();
        view(&mut app);
    }
    assert!((view(&mut app) - 70.0).abs() < 1e-3);
}

/// How the player goes during the frame just run: the view's vertical field of view, in degrees,
/// and their speed across the ground, in metres per second. The camera must be at their eyes.
fn going(app: &mut App) -> (f32, f32) {
    let (player, transform, projection) = app
        .world_mut()
        .query::<(&Player, &Transform, &Projection)>()
        .single(app.world())
        .expect("the player's camera");
    assert_eq!(
        transform.translation,
        player.eyes(),
        "the camera left the eyes"
    );
    let fov = match projection {
        Projection::Perspective(perspective) => perspective.fov.to_degrees(),
        other => panic!("{other:?}"),
    };
    (fov, player.velocity.with_y(0.0).length())
}

/// Asserts that the player goes as [`going`] says: within 0.001° and 0.001 m/s.
#[track_caller]
fn assert_going(app: &mut App, fov: f32, speed: f32, why: &str) {
    let (actual_fov, actual_speed) = going(app);
    assert!(
        (actual_fov - fov).abs() < 1e-3 && (actual_speed - speed).abs() < 1e-3,
        "{why}: {actual_fov}° at {actual_speed} m/s, not {fov}° at {speed} m/s"
    );
}

/// Step 25 (`docs/plans/25-tap-run.md`): in the game, with the default bindings, a tap of Ctrl
/// while W is held runs, and running lasts once Ctrl is let go. Shift, letting go of W, and a
/// pause each stop it, and W then walks until Ctrl goes down again. Ctrl tapped before W runs
/// nothing.
#[test]
fn a_tap_of_run_while_going_forward_runs_until_sneak_forward_released_or_a_pause() {
    let mut app = session_app();
    open(&mut app, new_world(None));
    // Cells of unloaded Chunks stop the body like walls, so wait for the Chunks around it.
    update_until(&mut app, "the Chunks around the player load", |app| {
        let Some((body, _, None)) = player(app) else {
            return false;
        };
        let feet = body.feet.floor().as_ivec3();
        let centre = ChunkPos::of(CellPos::new(feet.x, feet.y, feet.z));
        body.grounded
            && (-1..=1).all(|x| {
                (-1..=1).all(|z| {
                    view(app)
                        .chunk(ChunkPos::new(centre.x + x, centre.y, centre.z + z))
                        .is_some()
                })
            })
    });
    // Frames of 20 ms: 15 of them, 0.3 s, ease the view fully in or out.
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        20,
    )));
    let frames = |app: &mut App, frames: usize| {
        for _ in 0..frames {
            app.update();
            going(app);
        }
    };
    let (walking, running, sneaking) = (WALK_SPEED, RUN_SPEED, SNEAK_SPEED);

    tap(&mut app, KeyCode::ControlLeft);
    key(&mut app, KeyCode::KeyW, ButtonState::Pressed);
    frames(&mut app, 15);
    assert_going(&mut app, 70.0, walking, "Ctrl tapped before W");

    tap(&mut app, KeyCode::ControlLeft);
    frames(&mut app, 15);
    assert_going(
        &mut app,
        76.0,
        running,
        "Ctrl tapped with W held, then let go",
    );

    key(&mut app, KeyCode::ShiftLeft, ButtonState::Pressed);
    app.update();
    assert!((going(&mut app).1 - sneaking).abs() < 1e-3, "Shift sneaks");
    key(&mut app, KeyCode::ShiftLeft, ButtonState::Released);
    frames(&mut app, 15);
    assert_going(&mut app, 70.0, walking, "W alone, after Shift");

    key(&mut app, KeyCode::ControlLeft, ButtonState::Pressed);
    frames(&mut app, 15);
    assert_going(&mut app, 76.0, running, "Ctrl down again, and held");
    key(&mut app, KeyCode::KeyW, ButtonState::Released);
    app.update();
    key(&mut app, KeyCode::KeyW, ButtonState::Pressed);
    frames(&mut app, 15);
    assert_going(
        &mut app,
        70.0,
        walking,
        "W let go and pressed again, Ctrl held",
    );

    key(&mut app, KeyCode::ControlLeft, ButtonState::Released);
    tap(&mut app, KeyCode::ControlLeft);
    frames(&mut app, 15);
    assert_going(&mut app, 76.0, running, "Ctrl tapped again");
    key(&mut app, KeyCode::ControlLeft, ButtonState::Pressed);
    tap(&mut app, KeyCode::Escape);
    update_until(&mut app, "the World pauses", |app| {
        play(app) == Some(Play::Paused)
    });
    tap(&mut app, KeyCode::Escape);
    assert_eq!(play(&app), Some(Play::Running));
    frames(&mut app, 15);
    assert_going(&mut app, 70.0, walking, "resumed with W and Ctrl held");
}

// --- The prototype Planet (`docs/plans/26-wrapped-planet.md`, `27-wrapped-simulation.md`) ---

/// The prototype Planet under the shipped rules.
fn planet_prototype() -> WorldStart {
    let elements = ElementTable::from_ron(SHIPPED_ELEMENTS).expect("the shipped Elements");
    let settings: SimSettings = ron::from_str(SHIPPED_SETTINGS).expect("the shipped settings");
    WorldStart::planet_prototype(elements, settings).expect("the shipped Elements are enough")
}

/// Every Chunk mesh drawn, and where it is drawn from.
fn drawn_chunks(app: &mut App) -> Vec<(ChunkMesh, Vec3)> {
    app.world_mut()
        .query::<(&ChunkMesh, &Transform)>()
        .iter(app.world())
        .map(|(mesh, transform)| (*mesh, transform.translation))
        .collect()
}

/// Where the solid mesh of the Chunk at `pos`, its canonical address, is drawn from, if it is.
fn solid_drawn_at(app: &mut App, pos: ChunkPos) -> Option<Vec3> {
    drawn_chunks(app)
        .into_iter()
        .find(|(mesh, _)| mesh.pos == pos && mesh.layer == ChunkLayer::Solid)
        .map(|(_, at)| at)
}

/// The Chunk a mesh drawn from `at` stands for, by its local address.
fn local_chunk(at: Vec3) -> ChunkPos {
    let chunk = (at / CHUNK_SIZE as f32).round().as_ivec3();
    ChunkPos::new(chunk.x, chunk.y, chunk.z)
}

/// Asserts that every Chunk mesh drawn on the prototype Planet, 16 Chunks around, stands for a
/// Chunk by its canonical address, once per layer, within the Planet's vertical limits, and is
/// drawn within render distance of the Chunk at `centre`, by its local address: no gap, and no
/// duplicate across a seam.
#[track_caller]
fn assert_drawn_once_around(app: &mut App, centre: ChunkPos) {
    let mut seen = std::collections::HashSet::new();
    for (mesh, at) in drawn_chunks(app) {
        let pos = mesh.pos;
        assert!(
            (0..16).contains(&pos.x) && (0..16).contains(&pos.z),
            "{mesh:?} by a local address"
        );
        // From y = −32 up to 128: Chunk layers −1 to 3.
        assert!(
            (-1..=3).contains(&pos.y),
            "{mesh:?} lies outside the Planet"
        );
        assert!(seen.insert((pos, mesh.layer)), "{mesh:?} drawn twice");
        assert!(
            within_render_distance(local_chunk(at), centre),
            "{mesh:?} is drawn from {at}"
        );
    }
}

#[test]
fn the_prototype_planet_opens_at_the_corner_with_its_seams_drawn_whole_and_its_clock_running() {
    let mut app = session_app();
    open(&mut app, planet_prototype());
    update_until(&mut app, "the player is released", player_released);

    // On the walkway crossing near the corner, 10 Cells from each seam, facing the corner.
    let (body, rotation, _) = player(&mut app).expect("the player");
    assert_eq!(body.feet, Vec3::new(10.5, 0.0, 10.5));
    let facing = rotation * Vec3::NEG_Z;
    assert!(facing.x < -0.7 && facing.z < -0.7, "facing {facing}");

    // The corner pillar's four quarters, by the Chunks on either side of both seams, are drawn
    // around the corner: those past a seam one Chunk before it, not 15 Chunks after it.
    for (pos, at) in [
        (ChunkPos::new(0, 0, 0), Vec3::new(0.0, 0.0, 0.0)),
        (ChunkPos::new(15, 0, 0), Vec3::new(-32.0, 0.0, 0.0)),
        (ChunkPos::new(0, 0, 15), Vec3::new(0.0, 0.0, -32.0)),
        (ChunkPos::new(15, 0, 15), Vec3::new(-32.0, 0.0, -32.0)),
    ] {
        update_until(&mut app, &format!("{pos:?} is drawn"), |app| {
            solid_drawn_at(app, pos).is_some()
        });
        assert_eq!(solid_drawn_at(&mut app, pos), Some(at), "{pos:?}");
    }
    // And every Chunk drawn is drawn once, within render distance of the player's, by its local
    // address, while the rest of render distance loads and is meshed.
    let centre = ChunkPos::of(cell_of_feet(body.feet));
    update_for(&mut app, Duration::from_millis(500), |app| {
        assert_drawn_once_around(app, centre);
    });

    // The clock runs, and Water spills across the X seam in the basin beside it, which starts
    // with Oxygen past the seam (`crates/worldgen/tests/prototype_planet.rs`): the game sees it
    // arrive on the far side, by both addresses of the Cell there.
    assert!(!app.world().resource::<SimClock>().paused);
    let water = app
        .world()
        .resource::<Elements>()
        .id_of("Water")
        .expect("Water");
    let far_side = [CellPos::new(0, -4, 21), CellPos::new(512, -4, 21)];
    update_until(&mut app, "Water crosses the X seam", |app| {
        far_side.iter().all(|&pos| {
            view(app)
                .cell(pos)
                .is_some_and(|cell| cell.element == water)
        })
    });
    assert!(tick(&app) > 0);
    // And P stops the clock, as in any World. A Tick under way when the thread hears of it still
    // ends, however long it takes, so the clock stops at the Tick count a capture asked for after
    // P sees: the thread takes it once it has handled the Pause.
    tap(&mut app, KeyCode::KeyP);
    let stopped_at = capture(&app).checkpoint.tick_count;
    update_for(&mut app, Duration::from_millis(600), |_| {});
    assert!(app.world().resource::<SimClock>().paused);
    assert_eq!(tick(&app), stopped_at);
}

#[test]
fn walking_across_a_seam_meets_an_edit_made_by_the_far_sides_address() {
    let mut app = session_app();
    open(&mut app, planet_prototype());
    update_until(&mut app, "the player is released", player_released);
    // Ground on both sides of the X seam, and the air above it, at z = 32 to 63.
    update_until(&mut app, "the Chunks across the X seam load", |app| {
        [0, 15].into_iter().all(|x| {
            [-1, 0]
                .into_iter()
                .all(|y| view(app).chunk(ChunkPos::new(x, y, 1)).is_some())
        })
    });
    // Nothing solid stands in the air there yet.
    assert_eq!(solid_drawn_at(&mut app, ChunkPos::new(15, 0, 1)), None);

    // A wall of Granite at canonical x = 509, three Cells high, across the player's path: by its
    // local address, 3 Cells before the X seam.
    let elements = app.world().resource::<Elements>().0.clone();
    let granite = elements.id_of("Granite").expect("Granite");
    let wall = Cell {
        element: granite,
        mass_grams: 2_700_000,
        temperature_k: 288.0,
    };
    for y in 0..=2 {
        for z in 38..=45 {
            let pos = CellPos::new(509, y, z);
            send(&app, SimCommand::Edit(Edit::Place { pos, cell: wall }));
        }
    }
    update_until(&mut app, "the wall shows up by both addresses", |app| {
        let view = view(app);
        view.cell(CellPos::new(509, 2, 45)) == Some(wall)
            && view.cell(CellPos::new(-3, 2, 45)) == Some(wall)
    });
    // Its Chunk is drawn beside the player, just past the seam, not a lap away.
    update_until(&mut app, "the wall is drawn", |app| {
        solid_drawn_at(app, ChunkPos::new(15, 0, 1)).is_some()
    });
    assert_eq!(
        solid_drawn_at(&mut app, ChunkPos::new(15, 0, 1)),
        Some(Vec3::new(-32.0, 0.0, 32.0))
    );

    // The player stands 4.5 m past the seam, facing back across it towards the wall, and walks.
    {
        let mut player = app
            .world_mut()
            .query::<(&mut Player, &mut Transform)>()
            .single_mut(app.world_mut())
            .expect("the player");
        **player.0 = Body {
            grounded: true,
            ..Body::standing_at(Vec3::new(4.5, 0.0, 41.5))
        };
        *player.1 = Transform::default().looking_to(Vec3::NEG_X, Vec3::Y);
    }
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        20,
    )));
    key(&mut app, KeyCode::KeyW, ButtonState::Pressed);
    // 6.2 m at 4.5 m/s takes under 1.4 s: 3 s of frames is plenty.
    for frame in 0..150 {
        app.update();
        let (body, _, _) = player(&mut app).expect("the player");
        // The ground runs on across the seam: the body neither falls nor stumbles.
        assert!(
            body.grounded && body.feet.y == 0.0,
            "frame {frame}: {body:?}"
        );
    }
    key(&mut app, KeyCode::KeyW, ButtonState::Released);
    app.update();

    // The wall's face, at local x = −2, stopped the body's side, 0.3 m from its feet.
    let (body, _, _) = player(&mut app).expect("the player");
    assert!((body.feet.x + 1.7).abs() < 0.01, "{body:?}");
    assert!((body.feet.z - 41.5).abs() < 0.01, "{body:?}");
    // The focus followed the body across the seam in continuous local coordinates.
    assert_eq!(
        app.world().resource::<SimFocus>().0,
        CellPos::new(-2, 0, 41)
    );
    // Render distance follows it there: every Chunk drawn lies around the player's local Chunk,
    // −1 along x, once.
    update_for(&mut app, Duration::from_millis(500), |app| {
        assert_drawn_once_around(app, ChunkPos::new(-1, 0, 1));
    });
}

// --- Flight at every height (`docs/plans/29-remove-planetary-takeoff.md`) ---

/// The height above which flight on the prototype Planet handed the player to orbit in
/// `docs/plans/28-seamless-planetary-flight.md`, before step 29 removed the orbit.
const OLD_TAKEOFF_HEIGHT: f32 = 88.0;

fn body(app: &mut App) -> Body {
    player(app).expect("the player").0
}

/// Runs a frame with the keys as they are, and asserts that the body flew `went` during it, from
/// `from`, within 1 mm, with the camera at its eyes and the focus at its feet. Returns the body
/// after.
#[track_caller]
fn assert_flies(app: &mut App, from: Body, went: Vec3) -> Body {
    app.update();
    let (player, transform) = app
        .world_mut()
        .query::<(&Player, &Transform)>()
        .single(app.world())
        .expect("the player's camera");
    let body = **player;
    assert_eq!(body.mode, MoveMode::Fly);
    assert!(
        (body.feet - from.feet - went).length() < 1e-3,
        "went from {} to {}, not by {went}",
        from.feet,
        body.feet
    );
    assert_eq!(
        transform.translation,
        body.eyes(),
        "the camera left the eyes"
    );
    assert_eq!(
        app.world().resource::<SimFocus>().0,
        cell_of_feet(body.feet),
        "the focus left the feet"
    );
    body
}

/// On the prototype Planet, with the default bindings, flight climbs past the height where step 28
/// took off into orbit, crosses both seams at the corner, comes back down and walks again, in the
/// one terrain view throughout. Every frame of flight moves the body at flight's speed, through
/// the old takeoff height both ways, with the camera at its eyes and the focus at its feet. Render
/// distance follows it across the corner, and a block Placed before the climb is still there,
/// drawn, after the landing.
#[test]
fn flight_past_the_old_takeoff_height_and_back_down_across_the_corner_stays_in_the_terrain_view() {
    let mut app = session_app();
    open(&mut app, planet_prototype());
    // Cells of unloaded Chunks stop a walking body like walls, so wait for the ground and the air
    // above it all round the start, which takes in where the player comes down, past the corner.
    update_until(&mut app, "the Chunks around the start load", |app| {
        let standing =
            player(app).is_some_and(|(body, _, awaiting)| awaiting.is_none() && body.grounded);
        let loaded = |x, z| {
            [-1, 0]
                .iter()
                .all(|&y| view(app).chunk(ChunkPos::new(x, y, z)).is_some())
        };
        standing && (-1..=1).all(|x| (-1..=1).all(|z| loaded(x, z)))
    });

    // A Granite block in the air beside the X walkway, in a Chunk with nothing solid above the
    // ground till then, Placed before the climb.
    let block_at = CellPos::new(14, 0, 40);
    let block_chunk = ChunkPos::of(block_at);
    assert_eq!(block_chunk, ChunkPos::new(0, 0, 1));
    assert_eq!(solid_drawn_at(&mut app, block_chunk), None);
    let granite = app
        .world()
        .resource::<Elements>()
        .id_of("Granite")
        .expect("Granite");
    let block = Cell {
        element: granite,
        mass_grams: 2_700_000,
        temperature_k: 288.0,
    };
    send(
        &app,
        SimCommand::Edit(Edit::Place {
            pos: block_at,
            cell: block,
        }),
    );
    update_until(&mut app, "the block is drawn", |app| {
        view(app).cell(block_at).map(|cell| cell.element) == Some(granite)
            && solid_drawn_at(app, block_chunk).is_some()
    });

    // Frames of 50 ms on the app's clocks: flight goes 12 m/s × 0.05 s = 0.6 m a frame.
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        50,
    )));
    let step = FLY_SPEED * 0.05;

    // Two taps of Space fly, as in any World.
    tap(&mut app, KeyCode::Space);
    tap(&mut app, KeyCode::Space);
    let mut flying = body(&mut app);
    assert_eq!(flying.mode, MoveMode::Fly);
    assert!(flying.feet.y < 2.0, "{flying:?}");

    // Holding Space climbs at 0.6 m a frame, through the old takeoff height and on past it.
    key(&mut app, KeyCode::Space, ButtonState::Pressed);
    let mut frames = 0;
    while flying.feet.y < OLD_TAKEOFF_HEIGHT + 2.0 {
        flying = assert_flies(&mut app, flying, Vec3::Y * step);
        frames += 1;
        assert!(frames < 200, "still climbing at {flying:?}");
    }
    key(&mut app, KeyCode::Space, ButtonState::Released);
    flying = assert_flies(&mut app, flying, Vec3::ZERO);

    // Up there, W flies the way the player faces, towards the corner, and on across both seams,
    // in continuous local coordinates: from 10.5 to past −10 along x and z.
    let (_, rotation, _) = player(&mut app).expect("the player");
    let facing = (rotation * Vec3::NEG_Z).with_y(0.0).normalize();
    assert!(facing.x < -0.7 && facing.z < -0.7, "facing {facing}");
    key(&mut app, KeyCode::KeyW, ButtonState::Pressed);
    let mut frames = 0;
    while flying.feet.x > -10.0 || flying.feet.z > -10.0 {
        flying = assert_flies(&mut app, flying, facing * step);
        frames += 1;
        assert!(frames < 100, "still flying at {flying:?}");
    }
    key(&mut app, KeyCode::KeyW, ButtonState::Released);
    flying = assert_flies(&mut app, flying, Vec3::ZERO);
    assert!(flying.feet.y > OLD_TAKEOFF_HEIGHT, "{flying:?}");

    // Render distance follows the player across the corner, 6 Chunks each way from theirs,
    // (−1, 2, −1). The Chunk at canonical (9, 0, 9), by its local address (−7, 0, −7), arrives,
    // now 6 Chunks away along both seams, and every Chunk drawn lies around the player's.
    let centre = ChunkPos::of(cell_of_feet(flying.feet));
    assert_eq!(centre, ChunkPos::new(-1, 2, -1));
    update_until(&mut app, "render distance follows the player", |app| {
        let drawn = drawn_chunks(app);
        view(app).chunk(ChunkPos::new(9, 0, 9)).is_some()
            && view(app).chunk(ChunkPos::new(6, 0, 6)).is_none()
            && drawn
                .iter()
                .all(|&(_, at)| within_render_distance(local_chunk(at), centre))
    });
    update_for(&mut app, Duration::from_millis(300), |app| {
        assert_drawn_once_around(app, centre);
    });

    // Holding Shift flies down at 0.6 m a frame, back through the old takeoff height, to just
    // above the ground.
    key(&mut app, KeyCode::ShiftLeft, ButtonState::Pressed);
    let mut frames = 0;
    while flying.feet.y > 2.0 {
        flying = assert_flies(&mut app, flying, Vec3::NEG_Y * step);
        frames += 1;
        assert!(frames < 200, "still descending at {flying:?}");
    }
    key(&mut app, KeyCode::ShiftLeft, ButtonState::Released);
    assert_flies(&mut app, flying, Vec3::ZERO);

    // Two more taps of Space walk again, and the body falls onto the ground past the corner.
    tap(&mut app, KeyCode::Space);
    tap(&mut app, KeyCode::Space);
    assert_eq!(body(&mut app).mode, MoveMode::Walk);
    for _ in 0..40 {
        app.update();
    }
    let landed = body(&mut app);
    assert!(landed.grounded && landed.feet.y == 0.0, "{landed:?}");
    assert!(landed.feet.x < -10.0 && landed.feet.z < -10.0, "{landed:?}");
    assert_eq!(
        app.world().resource::<SimFocus>().0,
        cell_of_feet(landed.feet)
    );

    // The block Placed before the climb is still there, drawn where its Chunk was, beside the
    // player across the corner.
    assert_eq!(
        view(&app).cell(block_at).map(|cell| cell.element),
        Some(granite)
    );
    assert_eq!(
        solid_drawn_at(&mut app, block_chunk),
        Some(Vec3::new(0.0, 0.0, 32.0))
    );
}
