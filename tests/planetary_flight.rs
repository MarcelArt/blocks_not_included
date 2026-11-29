//! Seamless takeoff and landing in a headless `App` (`docs/plans/28-seamless-planetary-flight.md`):
//! climbing from the prototype Planet into orbit, steering round its globe, and descending to the
//! ground again, with the terrain at the destination held back to see the descent wait for it.
//!
//! The simulation runs on a thread of its own and loads Chunks in real time, so these tests wait
//! for it, with generous timeouts. The player moves on a fixed 20 ms frame. Keys go in as the
//! messages a window sends, so the input policy reads them as it does in the game.

use std::collections::HashSet;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use bevy::asset::AssetPlugin;
use bevy::camera::visibility::RenderLayers;
use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
use bevy::input::{ButtonState, InputPlugin};
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use bevy::window::{CursorOptions, PrimaryWindow};
use bevy_egui::input::EguiWantsInput;
use blocks_not_included::input_policy::InputPolicyPlugin;
use blocks_not_included::orbit::{
    GLOBE_CENTRE, GLOBE_LANDMARKS, Globe, GlobeMarker, LANDING_HEIGHT, ORBIT_LAYER, OrbitPlugin,
    Orbiting, REFERENCE_Y, TAKEOFF_HEIGHT, WarmUp, landing_cell, landing_ready,
};
use blocks_not_included::player::movement::{Body, FLY_SPEED, MoveMode};
use blocks_not_included::player::{AwaitingSpawn, Player, PlayerPlugin, feet_in};
use blocks_not_included::saves::PlayerState;
use blocks_not_included::session::{OpenWorld, SessionPlugin, WorldStart};
use blocks_not_included::sim_bridge::{
    Destination, SimBridge, SimBridgePlugin, SimCommand, SimFocus, SimStart,
};
use blocks_not_included::world::WorldView;
use sim::{Cell, CellPos, ChunkPos, ChunkSource, Edit, ElementTable, SimSettings};
use worldgen::PrototypePlanet;

/// Far longer than anything here should take, so a slow machine doesn't fail a test.
const TIMEOUT: Duration = Duration::from_secs(30);

/// Each frame moves the player by this much time.
const FRAME: Duration = Duration::from_millis(20);

const SHIPPED_ELEMENTS: &str = include_str!("../assets/elements.ron");
const SHIPPED_SETTINGS: &str = include_str!("../assets/sim_settings.ron");

// --- The terrain, held back where asked ---

/// Chunk columns by their canonical x and z.
type Columns = HashSet<(i32, i32)>;

/// The canonical Chunk columns whose Chunks aren't generated until it opens.
#[derive(Clone, Default)]
struct Gate(Arc<(Mutex<Columns>, Condvar)>);

impl Gate {
    fn close(&self, columns: impl IntoIterator<Item = (i32, i32)>) {
        self.0.0.lock().unwrap().extend(columns);
    }

    fn open(&self) {
        self.0.0.lock().unwrap().clear();
        self.0.1.notify_all();
    }

    /// Waits until the column at `column` isn't held back, or until long after any test would
    /// have failed.
    fn wait_for(&self, column: (i32, i32)) {
        let (held, opened) = &*self.0;
        let until = Instant::now() + TIMEOUT * 2;
        let mut held = held.lock().unwrap();
        while held.contains(&column) && Instant::now() < until {
            held = opened.wait_timeout(held, TIMEOUT).unwrap().0;
        }
    }
}

/// Opens the gate when dropped, so a failing test doesn't leave the simulation thread waiting, and
/// the app can shut it down.
struct OpenOnDrop(Gate);

impl Drop for OpenOnDrop {
    fn drop(&mut self) {
        self.0.open();
    }
}

/// The prototype Planet, whose Chunks wait at the gate. The simulation thread generates them, so
/// it waits there too, as when loading runs late.
struct GatedPlanet {
    planet: PrototypePlanet,
    gate: Gate,
}

impl ChunkSource for GatedPlanet {
    fn generate(&self, chunk: ChunkPos) -> Vec<Cell> {
        let canonical = PrototypePlanet::BOUNDS.canonical_chunk(chunk);
        self.gate.wait_for((canonical.x, canonical.z));
        self.planet.generate(chunk)
    }
}

fn rules() -> (ElementTable, SimSettings) {
    let elements = ElementTable::from_ron(SHIPPED_ELEMENTS).expect("the shipped Elements");
    let settings = ron::from_str(SHIPPED_SETTINGS).expect("the shipped settings");
    (elements, settings)
}

/// The prototype Planet, its player standing at its start, whose terrain waits at `gate`.
fn gated_planet(gate: &Gate) -> WorldStart {
    let (elements, settings) = rules();
    let planet = PrototypePlanet::new(&elements).expect("the shipped Elements are enough");
    let source = GatedPlanet {
        planet,
        gate: gate.clone(),
    };
    let sim = SimStart::planet(
        elements,
        settings,
        Box::new(source),
        PrototypePlanet::BOUNDS,
        PrototypePlanet::SPAWN,
    );
    let body = Body {
        grounded: true,
        ..Body::standing_at(feet_in(PrototypePlanet::SPAWN))
    };
    WorldStart {
        sim,
        player: Some(PlayerState::new(body, Quat::IDENTITY)),
    }
}

fn planet_prototype() -> WorldStart {
    let (elements, settings) = rules();
    WorldStart::planet_prototype(elements, settings).expect("the shipped Elements are enough")
}

fn globe() -> Globe {
    Globe::new(PrototypePlanet::BOUNDS, REFERENCE_Y).expect("the prototype Planet wraps")
}

// --- The app ---

#[derive(Resource)]
struct TestWindow(Entity);

/// A headless app with what flight needs: the session, the input policy, the sim bridge, the
/// player and the orbit.
fn flight_app() -> App {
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
    .add_plugins(bevy::image::ImagePlugin::default())
    .init_asset::<Mesh>()
    .init_asset::<StandardMaterial>()
    .init_resource::<EguiWantsInput>()
    .add_plugins((
        SessionPlugin,
        InputPolicyPlugin,
        SimBridgePlugin,
        PlayerPlugin,
        OrbitPlugin,
    ));
    let window = app
        .world_mut()
        .spawn((Window::default(), CursorOptions::default(), PrimaryWindow))
        .id();
    app.insert_resource(TestWindow(window));
    app.update();
    app
}

/// Opens `start`, waits for the player to be released, and moves time on by [`FRAME`] a frame.
fn open(app: &mut App, start: WorldStart) {
    app.world_mut().commands().queue(OpenWorld(start));
    app.world_mut().flush();
    update_until(app, "the player is released", |app| {
        app.world_mut()
            .query_filtered::<(), (With<Player>, Without<AwaitingSpawn>)>()
            .single(app.world())
            .is_ok()
    });
    app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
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
        thread::sleep(Duration::from_millis(2));
    }
}

fn key(app: &mut App, key_code: KeyCode, state: ButtonState) {
    let window = app.world().resource::<TestWindow>().0;
    app.world_mut().write_message(KeyboardInput {
        key_code,
        logical_key: Key::Unidentified(NativeKey::Unidentified),
        state,
        text: None,
        repeat: false,
        window,
    });
}

/// Holds `keys` for `frames` frames, checking `each` after every one, then lets them go.
fn hold(app: &mut App, keys: &[KeyCode], frames: usize, mut each: impl FnMut(&mut App)) {
    for &k in keys {
        key(app, k, ButtonState::Pressed);
    }
    for _ in 0..frames {
        app.update();
        each(app);
    }
    for &k in keys {
        key(app, k, ButtonState::Released);
    }
    app.update();
    each(app);
}

/// The player's body, camera, and orbit if they are in it.
fn player(app: &mut App) -> (Body, Transform, Option<Orbiting>) {
    let (player, transform, orbiting) = app
        .world_mut()
        .query::<(&Player, &Transform, Option<&Orbiting>)>()
        .single(app.world())
        .expect("the player");
    (**player, *transform, orbiting.copied())
}

fn in_orbit(app: &mut App) -> Option<Orbiting> {
    player(app).2
}

fn view(app: &App) -> &WorldView {
    app.world().resource::<WorldView>()
}

fn destination(app: &App) -> Option<CellPos> {
    app.world().resource::<Destination>().0
}

/// The render layers the player's camera sees.
fn camera_layers(app: &mut App) -> RenderLayers {
    app.world_mut()
        .query_filtered::<Option<&RenderLayers>, With<Player>>()
        .single(app.world())
        .expect("the player")
        .cloned()
        .unwrap_or_default()
}

/// Puts the player in flight on the ground at `feet`, looking as `look` does, and holds Jump and
/// `also` until they take off. Returns their body as it took off, the view they had on the ground,
/// and their orbit as it began. Lets go of the keys after.
fn take_off_from(
    app: &mut App,
    feet: Vec3,
    look: Quat,
    also: &[KeyCode],
) -> (Body, Quat, Orbiting) {
    {
        let mut player = app
            .world_mut()
            .query::<(&mut Player, &mut Transform)>()
            .single_mut(app.world_mut())
            .expect("the player");
        **player.0 = Body {
            feet,
            velocity: Vec3::ZERO,
            mode: MoveMode::Fly,
            grounded: false,
        };
        player.1.rotation = look;
    }
    let keys: Vec<KeyCode> = [KeyCode::Space].iter().chain(also).copied().collect();
    for &k in &keys {
        key(app, k, ButtonState::Pressed);
    }
    let mut on_the_ground = look;
    let taken_off = loop {
        app.update();
        let (body, transform, orbiting) = player(app);
        if let Some(orbiting) = orbiting {
            break (body, on_the_ground, orbiting);
        }
        assert!(
            body.feet.y < TAKEOFF_HEIGHT + 1.0,
            "{body:?} never took off"
        );
        on_the_ground = transform.rotation;
    };
    for &k in &keys {
        key(app, k, ButtonState::Released);
    }
    taken_off
}

/// Moves the player in orbit to above the ground position `ground`, at its height, looking as
/// `look` does, level with the globe: as if they had flown there.
fn place_in_orbit(app: &mut App, ground: Vec3, look: Quat) {
    let globe = globe();
    let mut orbiting = app
        .world_mut()
        .query::<&mut Orbiting>()
        .single_mut(app.world_mut())
        .expect("the player is in orbit");
    let position = globe.to_orbit(ground);
    *orbiting = Orbiting {
        position,
        frame: globe.ground_frame(position, ground.x),
        look,
        velocity: Vec3::ZERO,
        fallback_x: ground.x,
    };
}

/// Looking level along the ground's `direction`.
fn looking(direction: Vec3) -> Quat {
    Transform::default().looking_to(direction, Vec3::Y).rotation
}

/// How far apart two coordinates along a wrapped axis of the prototype Planet are, the short way.
fn wrapped(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(512.0);
    d.min(512.0 - d)
}

#[track_caller]
fn assert_within_one_cell(actual: Vec3, expected: Vec3) {
    assert!(
        wrapped(actual.x, expected.x) < 1.0
            && (actual.y - expected.y).abs() < 1.0
            && wrapped(actual.z, expected.z) < 1.0,
        "{actual} is more than a Cell from {expected}"
    );
}

#[track_caller]
fn assert_near(actual: Vec3, expected: Vec3, tolerance: f32) {
    assert!(
        actual.distance(expected) < tolerance,
        "{actual} is not within {tolerance} of {expected}"
    );
}

/// Asserts that a takeoff turned the player's position, motion and view on the ground onto the
/// globe: at the same place, moving and looking the same way through the ground frame there.
#[track_caller]
fn assert_carried_into_orbit(app: &mut App, body: Body, look: Quat, orbiting: Orbiting) {
    let globe = globe();
    assert_near(orbiting.position, globe.to_orbit(body.feet), 1e-3);
    let frame = globe.ground_frame(orbiting.position, body.feet.x.rem_euclid(512.0));
    assert_near(orbiting.velocity, frame * body.velocity, 1e-3);
    // Climbing as fast as on the ground, at flight's speed.
    let climb = orbiting.velocity.dot(orbiting.up());
    assert!((climb - FLY_SPEED).abs() < 1e-3, "climbing at {climb} m/s");
    // The camera looks the way the player looked, turned onto the globe.
    let (_, camera, _) = player(app);
    assert_near(*camera.forward(), frame * (look * Vec3::NEG_Z), 1e-3);
    assert_near(*camera.up(), frame * (look * Vec3::Y), 1e-3);
    // From the eyes, above the globe far below the ground.
    let eyes = GLOBE_CENTRE + orbiting.position + orbiting.up() * (body.eyes().y - body.feet.y);
    assert_near(camera.translation, eyes, 1e-2);
    assert_eq!(camera_layers(app), RenderLayers::layer(ORBIT_LAYER));
}

// --- Tests ---

#[test]
fn a_descent_waits_for_the_terrain_where_it_is_headed_while_steering_stays_free() {
    let mut app = flight_app();
    let gate = Gate::default();
    // Declared after the app, so it opens first as the test ends.
    let _open_at_end = OpenOnDrop(gate.clone());
    // The far side's Chunk columns 7 to 9 along x and z, round the far-side pyramid, wait until
    // the gate opens. Render distance round the start, 6 Chunks each way from Chunk (0, 0), never
    // reaches them.
    gate.close((7..=9).flat_map(|x| (7..=9).map(move |z| (x, z))));
    open(&mut app, gated_planet(&gate));
    let globe = globe();

    // Straight up from above the start, into orbit. Nothing is headed for yet.
    take_off_from(&mut app, Vec3::new(10.5, 86.0, 10.5), Quat::IDENTITY, &[]);
    assert_eq!(destination(&app), None);

    // Above A, a quarter of the way round from the start: hovering heads nowhere.
    let east = looking(Vec3::X);
    place_in_orbit(&mut app, Vec3::new(136.5, 80.0, 144.5), east);
    app.update();
    assert_eq!(destination(&app), None);
    // A few frames of Fly down head for the ground below. The terrain there loads, while the
    // player hovers above the overlap.
    hold(&mut app, &[KeyCode::ShiftLeft], 3, |_| {});
    let a = CellPos::new(136, 64, 144);
    assert_eq!(destination(&app), Some(a));
    update_until(&mut app, "the terrain below A is ready", |app| {
        landing_ready(view(app), a)
    });
    let o = in_orbit(&mut app).expect("still in orbit, above the overlap");
    assert!(globe.height_at(o.position) > 79.0);

    // A change of course: over to B, by the far-side pyramid, where the terrain is held back,
    // and down. The player comes down to the landing height, and no lower, though the terrain at
    // A, where they are no longer headed, is ready.
    place_in_orbit(&mut app, Vec3::new(264.5, 70.0, 272.5), east);
    key(&mut app, KeyCode::ShiftLeft, ButtonState::Pressed);
    // 6 m to come down at 12 m/s, in under 30 frames, then 20 frames held at the landing height.
    for frame in 0..50 {
        app.update();
        let o = in_orbit(&mut app).unwrap_or_else(|| panic!("landed on frame {frame}"));
        let y = globe.height_at(o.position);
        assert!(y >= LANDING_HEIGHT - 1e-3, "frame {frame}: {y}");
    }
    let o = in_orbit(&mut app).expect("in orbit");
    assert!((globe.height_at(o.position) - LANDING_HEIGHT).abs() < 1e-2);
    let b = CellPos::new(264, 64, 272);
    assert_eq!(destination(&app), Some(b));
    assert!(landing_ready(view(&app), a));
    assert!(!landing_ready(view(&app), b));

    // Steering stays free at the landing height: Forward goes east, 6 m in half a second, and the
    // destination follows. That is 6 m along the globe 145.5 m from its centre (81.5 m of radius
    // and 64 m up), at 5.6° south: 6 / (145.5 × cos 5.6°) of a turn of longitude, or 3.38 Cells of
    // x. Up there, a Cell of x spans 1.8 m.
    let before = o.ground(&globe);
    hold(&mut app, &[KeyCode::KeyW], 25, |app| {
        assert!(in_orbit(app).is_some(), "still in orbit");
    });
    let o = in_orbit(&mut app).expect("in orbit");
    let after = o.ground(&globe);
    assert!(
        (after.x - before.x - 3.38).abs() < 0.05,
        "{before} to {after}"
    );
    assert!((after.z - before.z).abs() < 0.5, "{before} to {after}");
    assert!((after.y - LANDING_HEIGHT).abs() < 1e-2, "{after}");
    assert_eq!(destination(&app), Some(landing_cell(after)));
    assert_ne!(destination(&app), Some(b));

    // Once the terrain arrives, the player lands where they are, flying down as they were.
    gate.open();
    update_until(&mut app, "the player lands", |app| in_orbit(app).is_none());
    key(&mut app, KeyCode::ShiftLeft, ButtonState::Released);
    let (body, camera, _) = player(&mut app);
    assert_eq!(body.mode, MoveMode::Fly);
    assert_within_one_cell(body.feet, after);
    assert!(
        body.feet.y <= LANDING_HEIGHT + 1e-3 && body.feet.y > LANDING_HEIGHT - 1.0,
        "{body:?}"
    );
    assert_near(body.velocity, Vec3::new(0.0, -FLY_SPEED, 0.0), 1e-2);
    // Looking east still, level, from the body's eyes, among the ground's Chunks.
    assert_near(*camera.forward(), Vec3::X, 1e-2);
    assert_near(camera.translation, body.eyes(), 1e-5);
    assert_eq!(camera_layers(&mut app), RenderLayers::default());
    let feet = body.feet.floor().as_ivec3();
    let feet = CellPos::new(feet.x, feet.y, feet.z);
    assert_eq!(app.world().resource::<SimFocus>().0, feet);
    assert_eq!(destination(&app), None);
    assert!(landing_ready(view(&app), landing_cell(body.feet)));
}

#[test]
fn a_round_trip_lands_back_by_the_edit_made_before_takeoff_without_bouncing_between_views() {
    let mut app = flight_app();
    open(&mut app, planet_prototype());
    let globe = globe();

    // The globe marks the same two landmarks as the ground has, where the projection puts them.
    let markers: Vec<(GlobeMarker, Transform)> = app
        .world_mut()
        .query::<(&GlobeMarker, &Transform)>()
        .iter(app.world())
        .map(|(marker, transform)| (*marker, *transform))
        .collect();
    assert_eq!(markers.len(), 2);
    for landmark in GLOBE_LANDMARKS {
        let (_, at) = markers
            .iter()
            .find(|(marker, _)| marker.name == landmark.name)
            .unwrap_or_else(|| panic!("no marker for {}", landmark.name));
        let pos = landmark.pos;
        let ground = Vec3::new(pos.x as f32 + 0.5, REFERENCE_Y, pos.z as f32 + 0.5);
        let up = globe.to_orbit(ground).normalize();
        assert_near((at.translation - GLOBE_CENTRE).normalize(), up, 1e-4);
        assert_near(at.rotation * Vec3::Y, up, 1e-4);
    }

    // A Granite block on the walkway beside the start, placed before takeoff.
    let granite = app
        .world()
        .resource::<blocks_not_included::sim_bridge::Elements>()
        .id_of("Granite")
        .expect("Granite");
    let block = Cell {
        element: granite,
        mass_grams: 2_700_000,
        temperature_k: 288.0,
    };
    let block_at = CellPos::new(14, 0, 10);
    app.world()
        .resource::<SimBridge>()
        .send(SimCommand::Edit(Edit::Place {
            pos: block_at,
            cell: block,
        }));
    update_until(&mut app, "the block shows", |app| {
        view(app).cell(block_at) == Some(block)
    });

    // Until the first takeoff, tiny copies of the globe and its two markers keep in front of the
    // camera on the ground, so the globe is ready to draw the moment the player reaches orbit.
    let warm_ups = |app: &mut App| {
        app.world_mut()
            .query_filtered::<(), With<WarmUp>>()
            .iter(app.world())
            .count()
    };
    assert_eq!(warm_ups(&mut app), 3);

    // Up from above the start, climbing and going forward, looking a little down: heading and
    // motion carry over into orbit.
    let look = looking(Vec3::new(1.0, 0.0, 0.5)) * Quat::from_rotation_x(-0.3);
    let (body, on_the_ground, orbiting) = take_off_from(
        &mut app,
        Vec3::new(10.5, 86.0, 10.5),
        look,
        &[KeyCode::KeyW],
    );
    assert!(body.feet.y >= TAKEOFF_HEIGHT && body.feet.y < TAKEOFF_HEIGHT + 0.3);
    assert_carried_into_orbit(&mut app, body, on_the_ground, orbiting);
    app.update();
    assert_eq!(warm_ups(&mut app), 0);

    // Small climbs and dips within the overlap don't hand the player back to the ground, though
    // the terrain below is ready.
    let in_orbit_above_the_landing_height = |app: &mut App| {
        let o = in_orbit(app).expect("still in orbit");
        let y = globe.height_at(o.position);
        assert!(y > LANDING_HEIGHT && y < TAKEOFF_HEIGHT + 5.0, "{y}");
    };
    for (k, frames) in [
        (KeyCode::ShiftLeft, 30),
        (KeyCode::Space, 20),
        (KeyCode::ShiftLeft, 40),
        (KeyCode::Space, 30),
    ] {
        hold(&mut app, &[k], frames, in_orbit_above_the_landing_height);
    }

    // To the far side, and down beside the far-side pyramid.
    place_in_orbit(&mut app, Vec3::new(256.5, 80.0, 256.5), looking(Vec3::Z));
    key(&mut app, KeyCode::ShiftLeft, ButtonState::Pressed);
    update_until(&mut app, "the player lands by the pyramid", |app| {
        in_orbit(app).is_none()
    });
    key(&mut app, KeyCode::ShiftLeft, ButtonState::Released);
    let (body, _, _) = player(&mut app);
    assert_within_one_cell(body.feet, Vec3::new(256.5, LANDING_HEIGHT, 256.5));
    // The pyramid's top below, and the start's Chunks gone from render distance.
    assert_eq!(
        view(&app)
            .cell(CellPos::new(256, 7, 256))
            .map(|cell| cell.element),
        Some(granite)
    );
    update_until(&mut app, "the start leaves render distance", |app| {
        view(app).chunk(ChunkPos::of(block_at)).is_none()
    });

    // Small climbs and dips within the overlap don't hand the player back to orbit.
    let on_the_ground_below_the_takeoff_height = |app: &mut App| {
        let (body, _, orbiting) = player(app);
        assert!(orbiting.is_none(), "{body:?} went back to orbit");
        assert!(body.feet.y > LANDING_HEIGHT - 2.0 && body.feet.y < TAKEOFF_HEIGHT);
    };
    for (k, frames) in [
        (KeyCode::Space, 40),
        (KeyCode::ShiftLeft, 30),
        (KeyCode::Space, 60),
        (KeyCode::ShiftLeft, 50),
    ] {
        hold(
            &mut app,
            &[k],
            frames,
            on_the_ground_below_the_takeoff_height,
        );
    }

    // Crossing back into space, going forward and to the right, carries heading and motion over.
    let (feet, look) = (player(&mut app).0.feet, looking(Vec3::new(-1.0, 0.0, 0.2)));
    let (body, on_the_ground, orbiting) = take_off_from(
        &mut app,
        Vec3::new(feet.x, TAKEOFF_HEIGHT - 1.0, feet.z),
        look,
        &[KeyCode::KeyW, KeyCode::KeyD],
    );
    assert!(body.velocity.with_y(0.0).length() > 1.0, "{body:?}");
    assert_carried_into_orbit(&mut app, body, on_the_ground, orbiting);

    // Back to the start, the short way: over the north pole from the far side. Heading north
    // (−z) on the line of longitude opposite the start's, x = 270.5, 12.5 Cells of z from the
    // pole, and on over it, the player comes down the start's, x = 14.5, heading south (+z).
    // 12.5 Cells of z is 12.5 / 512 × π = 0.0767 rad from the pole; each 20 ms frame at 12 m/s
    // goes 0.24 m, 161.5 m from the centre, or 0.001486 rad. So 103 frames reach 0.0764 rad past
    // it, z = 12.45.
    // All the way, the camera stays upright: its up points away from the globe's centre.
    place_in_orbit(&mut app, Vec3::new(270.5, 80.0, 12.5), looking(Vec3::NEG_Z));
    hold(&mut app, &[KeyCode::KeyW], 103, |app| {
        let (_, camera, orbiting) = player(app);
        let orbiting = orbiting.expect("still in orbit");
        assert_near(*camera.up(), orbiting.up(), 1e-4);
    });
    let o = in_orbit(&mut app).expect("in orbit");
    assert_within_one_cell(o.ground(&globe), Vec3::new(14.5, 80.0, 12.45));
    // And straight down beside the block, which is there as it was left. The player looks south
    // as they land, the way they were going.
    key(&mut app, KeyCode::ShiftLeft, ButtonState::Pressed);
    update_until(&mut app, "the player lands by the start", |app| {
        in_orbit(app).is_none()
    });
    key(&mut app, KeyCode::ShiftLeft, ButtonState::Released);
    let (body, camera, _) = player(&mut app);
    assert_within_one_cell(body.feet, Vec3::new(14.5, LANDING_HEIGHT, 12.45));
    assert_near(*camera.forward(), Vec3::Z, 1e-2);
    assert_eq!(view(&app).cell(block_at), Some(block));
}
