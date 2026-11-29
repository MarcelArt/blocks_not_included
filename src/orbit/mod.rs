//! Seamless takeoff and landing (`docs/plans/28-seamless-planetary-flight.md`): on a Planet whose
//! x and z wrap, the player flies up from the ground into orbit round a globe of the Planet
//! ([`Globe`]), steers round it with the same flight controls, and descends to the ground
//! anywhere on it, in one view, with no loading screen.
//!
//! # Two frames, one view
//!
//! - **On the ground**, the player's body moves through the Cells as ever (`crate::player`).
//! - **In orbit** ([`Orbiting`]), the player flies round the globe: Jump climbs away from it, Fly
//!   down descends towards it, and the movement actions go round it, level with its surface, the
//!   way the view faces. The higher they are, the faster they go ([`orbit_speed`]). The mouse looks
//!   around as on the ground, with the globe's surface as level.
//!
//! The player's camera moves between the two. The globe, its landmarks and the sun that lights it
//! are drawn on a render layer of their own, [`ORBIT_LAYER`], round [`GLOBE_CENTRE`], far below the
//! ground, and the camera sees that layer only in orbit, and the ground's only on the ground.
//!
//! # Handing off
//!
//! Climbing past [`TAKEOFF_HEIGHT`] in flight hands the view to orbit. Descending to
//! [`LANDING_HEIGHT`] in orbit hands it back to the ground, once the terrain and collision data
//! around where the player comes down have loaded ([`landing_ready`]). Between the two heights,
//! nothing hands off, so small climbs and dips can't bounce between the views. Each handoff turns
//! the player's position through the projection, and their heading and motion through the ground
//! frame there ([`Globe::ground_frame`]), so they carry on looking and moving the same way.
//!
//! On the ground, the player lands at the canonical x and z beneath them, and the focus, which
//! stayed where they took off, moves there with them.
//!
//! # Ahead of a landing
//!
//! While the player heads down, the [`Destination`] is where their course meets
//! [`LANDING_HEIGHT`] ([`entry_point`]), or right below them once they are down to it, and the sim
//! bridge loads the Chunks around it. If they arrive before it has, they stop descending at
//! [`LANDING_HEIGHT`], still free to steer, until the terrain beneath them is ready.
//!
//! # Haze
//!
//! The sky darkens towards space with height, and the haze is at its thickest through the whole
//! overlap between the handoff heights ([`sky_at`], [`haze_at`]). Both depend on height alone,
//! and are the same in both frames, so a handoff doesn't change the colour of the sky or how far
//! the eye reaches through the haze.

mod globe;
mod projection;

use bevy::camera::visibility::RenderLayers;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use sim::{CellPos, ChunkPos};
use worldgen::{Landmark, PrototypePlanet};

use crate::input_policy::{InputPolicy, gameplay_input};
use crate::player::movement::{Body, EYE_HEIGHT, FLY_SPEED, MoveMode};
use crate::player::{
    Controls, MAX_FRAME_STEP, OnTheGround, Player, PlayerSystems, ground_column, turned,
};
use crate::session::{Play, Session, SessionSystems};
use crate::settings::{ActionInput, Settings};
use crate::sim_bridge::{Destination, SimFocus};
use crate::world::WorldView;
pub use globe::{GlobeMarker, GlobeSurface, WarmUp};
pub use projection::{Globe, POLAR_CAP_CELLS};

/// The height of the ground the globe's surface stands for: where a body stands on the prototype
/// Planet, on its top layer of Cells at y = −1 ([`PrototypePlanet::SPAWN`]).
pub const REFERENCE_Y: f32 = PrototypePlanet::SPAWN.y as f32;

/// The two landmarks the globe marks, from the prototype Planet's own list: the Z seam pond, on
/// the Z seam beside where the player starts, and the far-side pyramid, half a lap from both
/// seams.
pub const GLOBE_LANDMARKS: [Landmark; 2] =
    [PrototypePlanet::LANDMARKS[2], PrototypePlanet::LANDMARKS[4]];

/// The height above which flight on the ground hands the view to orbit.
///
/// Render distance reaches 3 Chunk layers below the focus's, and the ground's top layer of Cells,
/// at y = −1, lies in layer −1. So the ground stays in view only while the focus is below layer
/// 3, at y = 96: this keeps 8 m below that.
pub const TAKEOFF_HEIGHT: f32 = 88.0;

/// The height at or below which orbit hands the view back to the ground, once the terrain beneath
/// is ready: the bottom of Chunk layer 2, so the overlap with [`TAKEOFF_HEIGHT`] is 24 m, two
/// seconds of climbing in flight.
pub const LANDING_HEIGHT: f32 = 64.0;

/// The highest orbit goes, from where the globe looks about 15° across.
pub const ORBIT_CEILING: f32 = 600.0;

/// How much faster orbital flight goes for each metre above [`TAKEOFF_HEIGHT`], in metres per
/// second: at the ceiling, 268 m/s, a lap of the globe's equator in about 16 s.
pub const ORBIT_SPEEDUP: f32 = 0.5;

/// The render layer of the globe, its landmarks and its sun. The camera sees it only in orbit.
pub const ORBIT_LAYER: usize = 1;

/// Where the globe's centre is drawn: far below the ground, so the orbital frame's positions
/// never meet the ground's Cells.
pub const GLOBE_CENTRE: Vec3 = Vec3::new(0.0, -10_000.0, 0.0);

/// How many Chunks around the column of the Cell where the player comes down, along x and z,
/// must have loaded before they land: the 3 × 3 columns around it.
pub const LANDING_REACH: i32 = 1;

/// How far above [`LANDING_HEIGHT`] still counts as down to it, for rounding.
const LANDING_TOLERANCE: f32 = 1e-3;

/// The slowest descent that counts as heading down, in metres per second.
const DESCENDING: f32 = 1e-3;

/// The colour of the sky in space.
const SPACE: Color = Color::srgb(0.01, 0.012, 0.03);

/// The height from which the sky starts darkening and the haze thickening. The haze is at its
/// thickest from [`LANDING_HEIGHT`] up to [`TAKEOFF_HEIGHT`], so it is the same at both handoffs.
pub const HAZE_FROM: f32 = 16.0;

/// The height from which the sky is space's colour.
pub const SPACE_FROM: f32 = 400.0;

/// The height above which the haze has cleared again in orbit.
pub const HAZE_TO: f32 = 300.0;

/// The haze at its thickest, between the handoff heights: from where it starts to where it hides
/// everything, in metres. Looking down from there, the ground beneath shows through, and the edge
/// of render distance, some 200 m away, doesn't.
const HAZE_NEAR: (f32, f32) = (60.0, 220.0);

/// No haze: it starts beyond anything drawn.
const HAZE_CLEAR: (f32, f32) = (2_000.0, 4_000.0);

/// Flight round the globe of a Planet whose x and z wrap, and the handoffs between it and the
/// ground. Needs the session, the input policy, the sim bridge and the player.
pub struct OrbitPlugin;

impl Plugin for OrbitPlugin {
    fn build(&self, app: &mut App) {
        // The ground's sky colour, which the scene sets.
        app.init_resource::<ClearColor>()
            .add_systems(
                OnEnter(Session::Open),
                set_up_globe.in_set(SessionSystems::Build),
            )
            .add_systems(OnExit(Session::Open), |mut commands: Commands| {
                commands.remove_resource::<Globe>();
            })
            .add_systems(
                Update,
                (
                    look_around_in_orbit.run_if(gameplay_input),
                    fly_in_orbit,
                    land,
                    take_off,
                )
                    .chain()
                    .in_set(OrbitSystems)
                    .after(PlayerSystems)
                    .run_if(in_state(Play::Running))
                    .run_if(resource_exists::<Globe>),
            )
            .add_systems(
                Update,
                (add_haze, follow_haze, keep_warm_up_in_view)
                    .chain()
                    .after(OrbitSystems)
                    .run_if(in_state(Session::Open))
                    .run_if(resource_exists::<Globe>),
            );
    }
}

/// The orbit's systems in `Update`, after the player's. Once they have run, the player has moved
/// for the frame, in whichever frame they ended it.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct OrbitSystems;

/// The player in orbit, round the globe. Its entity is the player's.
///
/// The player's view in orbit is `look`, as on the ground, within `frame`, which the player
/// carries round the globe with them: its +y always points away from the centre, and it turns
/// only as much as it must to keep it so. Flying over a pole therefore carries on the way it went,
/// though east and south turn round there.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Orbiting {
    /// Where the player's feet are, from the globe's centre.
    pub position: Vec3,
    /// The player's level frame: +y away from the globe's centre.
    pub frame: Quat,
    /// The view within `frame`: yaw and pitch only, as on the ground.
    pub look: Quat,
    /// How fast the player moved during the last frame, in metres per second.
    pub velocity: Vec3,
    /// The x the projection falls back on at a pole: the last the player had outside the polar
    /// cap, starting with where they took off ([`Globe::to_ground`]).
    pub fallback_x: f32,
}

impl Orbiting {
    /// The player taking off from the ground in `body`, looking as `look` does there: at the
    /// same place on the globe, looking and moving the same way, through the ground frame there.
    pub fn taking_off(globe: &Globe, body: &Body, look: Quat) -> Self {
        let position = globe.to_orbit(body.feet);
        let fallback_x = globe.to_ground(position, body.feet.x).x;
        let frame = globe.ground_frame(position, fallback_x);
        Self {
            position,
            frame,
            look,
            velocity: frame * body.velocity,
            fallback_x,
        }
    }

    /// Where the player is on the ground: canonical x and z, and height.
    pub fn ground(&self, globe: &Globe) -> Vec3 {
        globe.to_ground(self.position, self.fallback_x)
    }

    /// Away from the globe's centre.
    pub fn up(&self) -> Vec3 {
        self.position.normalize()
    }

    /// The camera: at the player's eyes, looking as they do.
    pub fn camera(&self) -> Transform {
        Transform::from_translation(GLOBE_CENTRE + self.position + self.up() * EYE_HEIGHT)
            .with_rotation(self.frame * self.look)
    }

    /// The player as they land: flying on the ground, at the canonical x and z beneath them, and
    /// their view there, each looking and moving the same way, through the ground frame there.
    pub fn landing(&self, globe: &Globe) -> (Body, Quat) {
        let to_ground = globe.ground_frame(self.position, self.fallback_x).inverse();
        let body = Body {
            feet: self.ground(globe),
            velocity: to_ground * self.velocity,
            mode: MoveMode::Fly,
            grounded: false,
        };
        (body, level(to_ground * self.frame * self.look))
    }

    /// Moves the player to `next` during `dt` seconds: carries their frame along, and their
    /// fallback x.
    fn move_to(&mut self, globe: &Globe, next: Vec3, dt: f32) {
        // The least turn that keeps its +y away from the centre, which also takes back the
        // little that rounding drifted it last frame.
        self.frame = (Quat::from_rotation_arc(self.frame * Vec3::Y, next.normalize()) * self.frame)
            .normalize();
        self.velocity = if dt > 0.0 {
            (next - self.position) / dt
        } else {
            Vec3::ZERO
        };
        self.position = next;
        self.fallback_x = globe.to_ground(next, self.fallback_x).x;
    }
}

/// How fast flight goes in orbit at height `y`: as fast as flight on the ground up to
/// [`TAKEOFF_HEIGHT`], so neither handoff changes it, and [`ORBIT_SPEEDUP`] faster for each metre
/// above.
pub fn orbit_speed(y: f32) -> f32 {
    FLY_SPEED + ORBIT_SPEEDUP * (y - TAKEOFF_HEIGHT).max(0.0)
}

/// Where a flight from `position` along `velocity`, both in the orbital frame, first comes down to
/// `distance` from the globe's centre, if it heads down: `position` itself if it is that close
/// already. `None` for a flight climbing, level, or passing by without coming down that far.
pub fn entry_point(position: Vec3, velocity: Vec3, distance: f32) -> Option<Vec3> {
    if velocity.dot(position.normalize()) > -DESCENDING {
        return None;
    }
    let c = position.length_squared() - distance * distance;
    if c <= 0.0 {
        return Some(position);
    }
    // |position + t × velocity| = distance, at the first t.
    let a = velocity.length_squared();
    let b = 2.0 * position.dot(velocity);
    let discriminant = b * b - 4.0 * a * c;
    if discriminant < 0.0 {
        return None;
    }
    let t = (-b - discriminant.sqrt()) / (2.0 * a);
    Some(position + velocity * t)
}

/// The Cell where a player coming down above the ground position `ground` hands off to the
/// ground: at [`LANDING_HEIGHT`], above it.
pub fn landing_cell(ground: Vec3) -> CellPos {
    CellPos::new(
        ground.x.floor() as i32,
        LANDING_HEIGHT as i32,
        ground.z.floor() as i32,
    )
}

/// Whether the terrain and collision data around `landing`, a Cell where a player hands off from
/// orbit, have loaded into `view`: every Chunk within [`LANDING_REACH`] of its column, through the
/// Chunk layers below it that the player's ground column looks through, down to the Planet's
/// floor.
pub fn landing_ready(view: &WorldView, landing: CellPos) -> bool {
    let reach = -LANDING_REACH..=LANDING_REACH;
    ground_column(landing, view.bounds()).all(|chunk| {
        reach.clone().all(|x| {
            reach.clone().all(|z| {
                view.chunk(ChunkPos::new(chunk.x + x, chunk.y, chunk.z + z))
                    .is_some()
            })
        })
    })
}

/// The colour of the sky at height `y`: `sky`, the colour from the ground, darkening to space's
/// from [`HAZE_FROM`] up to [`SPACE_FROM`].
pub fn sky_at(sky: Color, y: f32) -> Color {
    sky.mix(&SPACE, rise(HAZE_FROM, SPACE_FROM, y))
}

/// The haze at height `y`: none near the ground, thickening up to [`LANDING_HEIGHT`], at its
/// thickest up to [`TAKEOFF_HEIGHT`], and clearing again up to [`HAZE_TO`]. Its distances change
/// by the same factor for each step of thickness, so it thickens evenly to the eye.
pub fn haze_at(y: f32) -> FogFalloff {
    let thickness = rise(HAZE_FROM, LANDING_HEIGHT, y) * (1.0 - rise(TAKEOFF_HEIGHT, HAZE_TO, y));
    let between = |clear: f32, near: f32| clear * (near / clear).powf(thickness);
    FogFalloff::Linear {
        start: between(HAZE_CLEAR.0, HAZE_NEAR.0),
        end: between(HAZE_CLEAR.1, HAZE_NEAR.1),
    }
}

/// From 0 at `from` and below to 1 at `to` and above, eased at both ends.
fn rise(from: f32, to: f32, at: f32) -> f32 {
    let t = ((at - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `rotation` with its roll taken out: its yaw and pitch only.
fn level(rotation: Quat) -> Quat {
    let (yaw, pitch, _) = rotation.to_euler(EulerRot::YXZ);
    Quat::from_euler(EulerRot::YXZ, yaw, pitch, 0.0)
}

/// On a Planet whose x and z wrap, as its World opens: its globe, the two landmarks on it, and
/// the sun that lights them.
fn set_up_globe(
    mut commands: Commands,
    view: Res<WorldView>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(globe) = Globe::new(view.bounds(), REFERENCE_Y) else {
        return;
    };
    globe::spawn(&mut commands, &mut meshes, &mut materials, &globe);
    commands.insert_resource(globe);
}

/// Turns the view in orbit with the mouse, as on the ground.
fn look_around_in_orbit(
    motion: Res<AccumulatedMouseMotion>,
    settings: Res<Settings>,
    mut orbiting: Single<&mut Orbiting>,
) {
    if motion.delta != Vec2::ZERO {
        orbiting.look = turned(orbiting.look, motion.delta, settings.mouse_sensitivity);
    }
}

/// What [`fly_in_orbit`] changes on the player.
type FlyingPlayer = (&'static mut Orbiting, &'static mut Transform);

/// Moves the player in orbit as the controls say, keeps the camera at their eyes, and keeps the
/// [`Destination`] where their course meets [`LANDING_HEIGHT`], while they head down. They go no
/// lower than that until the terrain beneath them is ready, nor higher than [`ORBIT_CEILING`].
/// Without gameplay input, they move as if no control were held.
fn fly_in_orbit(
    time: Res<Time>,
    actions: ActionInput,
    policy: Res<InputPolicy>,
    globe: Res<Globe>,
    view: Res<WorldView>,
    mut destination: ResMut<Destination>,
    player: Single<FlyingPlayer>,
) {
    let (mut orbiting, mut transform) = player.into_inner();
    let controls = if policy.gameplay {
        Controls::read(&actions)
    } else {
        Controls::default()
    };
    let input = controls.move_input(&Transform::from_rotation(orbiting.look), false);
    let vertical = f32::from(i8::from(input.up) - i8::from(input.down));
    let y = globe.height_at(orbiting.position);
    let velocity = orbiting.frame * ((input.direction + Vec3::Y * vertical) * orbit_speed(y));

    let landing_distance = globe.distance_at(LANDING_HEIGHT);
    let down_to_landing = y <= LANDING_HEIGHT + LANDING_TOLERANCE;
    let entry = entry_point(orbiting.position, velocity, landing_distance)
        .or(down_to_landing.then_some(orbiting.position));
    if let Some(entry) = entry {
        let cell = landing_cell(globe.to_ground(entry, orbiting.fallback_x));
        destination.set_if_neq(Destination(Some(cell)));
    }

    let dt = time.delta_secs().min(MAX_FRAME_STEP);
    let next = orbiting.position + velocity * dt;
    let below = landing_cell(globe.to_ground(next, orbiting.fallback_x));
    let lowest = if landing_ready(&view, below) {
        globe.radius()
    } else {
        landing_distance
    };
    let distance = next
        .length()
        .clamp(lowest, globe.distance_at(ORBIT_CEILING));
    orbiting.move_to(&globe, next.normalize() * distance, dt);
    *transform = orbiting.camera();
}

/// Hands a player in orbit back to the ground, once they are down to [`LANDING_HEIGHT`] and the
/// terrain beneath them is ready: they fly on there, and the focus moves to them.
fn land(
    mut commands: Commands,
    globe: Res<Globe>,
    view: Res<WorldView>,
    mut destination: ResMut<Destination>,
    mut focus: ResMut<SimFocus>,
    player: Single<(Entity, &mut Player, &Orbiting, &mut Transform)>,
) {
    let (entity, mut player, orbiting, mut transform) = player.into_inner();
    let ground = orbiting.ground(&globe);
    if ground.y > LANDING_HEIGHT + LANDING_TOLERANCE || !landing_ready(&view, landing_cell(ground))
    {
        return;
    }
    let (body, look) = orbiting.landing(&globe);
    **player = body;
    *transform = Transform::from_translation(body.eyes()).with_rotation(look);
    commands.entity(entity).remove::<(Orbiting, RenderLayers)>();
    destination.set_if_neq(Destination(None));
    let cell = body.feet.floor().as_ivec3();
    focus.set_if_neq(SimFocus(CellPos::new(cell.x, cell.y, cell.z)));
    info!(
        "landed at ({:.1}, {:.1}, {:.1})",
        body.feet.x, body.feet.y, body.feet.z
    );
}

/// Hands a player flying on the ground past [`TAKEOFF_HEIGHT`] to orbit. The focus stays where
/// they took off. The globe is ready to draw by now, so its [`WarmUp`] copies go.
fn take_off(
    mut commands: Commands,
    globe: Res<Globe>,
    mut destination: ResMut<Destination>,
    warm_ups: Query<Entity, With<WarmUp>>,
    player: Single<(Entity, &Player, &mut Transform), OnTheGround>,
) {
    let (entity, player, mut transform) = player.into_inner();
    if player.mode != MoveMode::Fly || player.feet.y < TAKEOFF_HEIGHT {
        return;
    }
    let orbiting = Orbiting::taking_off(&globe, player, transform.rotation);
    *transform = orbiting.camera();
    commands
        .entity(entity)
        .insert((orbiting, RenderLayers::layer(ORBIT_LAYER)));
    destination.set_if_neq(Destination(None));
    for warm_up in &warm_ups {
        commands.entity(warm_up).despawn();
    }
    let ground = orbiting.ground(&globe);
    info!(
        "took off from ({:.1}, {:.1}, {:.1})",
        ground.x, ground.y, ground.z
    );
}

/// The player's camera on the ground, apart from the [`WarmUp`] copies.
type GroundCamera = (With<Player>, Without<Orbiting>, Without<WarmUp>);

/// Keeps the [`WarmUp`] copies a metre in front of the camera on the ground, where it sees them.
fn keep_warm_up_in_view(
    camera: Single<&Transform, GroundCamera>,
    mut warm_ups: Query<&mut Transform, With<WarmUp>>,
) {
    let at = camera.translation + camera.forward() * 1.0;
    for mut warm_up in &mut warm_ups {
        if warm_up.translation != at {
            warm_up.translation = at;
        }
    }
}

/// Gives the player's camera the haze, once it is spawned.
fn add_haze(mut commands: Commands, cameras: Query<Entity, (With<Player>, Without<DistanceFog>)>) {
    for camera in &cameras {
        commands.entity(camera).insert(DistanceFog {
            color: Color::NONE,
            directional_light_color: Color::NONE,
            falloff: haze_at(0.0),
            ..default()
        });
    }
}

/// Colours the sky, and the haze, as the player's height says, in whichever frame they are.
fn follow_haze(
    globe: Res<Globe>,
    sky: Res<ClearColor>,
    player: Single<(&Player, Option<&Orbiting>, &mut Camera, &mut DistanceFog)>,
) {
    let (player, orbiting, mut camera, mut haze) = player.into_inner();
    let y = match orbiting {
        Some(orbiting) => globe.height_at(orbiting.position),
        None => player.feet.y,
    };
    let sky = sky_at(sky.0, y);
    if !matches!(camera.clear_color, ClearColorConfig::Custom(shown) if shown == sky) {
        camera.clear_color = ClearColorConfig::Custom(sky);
    }
    let falloff = haze_at(y);
    let same_haze = matches!(
        (&haze.falloff, &falloff),
        (FogFalloff::Linear { start: a, end: b }, FogFalloff::Linear { start: c, end: d })
            if a == c && b == d
    );
    if haze.color != sky || !same_haze {
        haze.color = sky;
        haze.falloff = falloff;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn distances(falloff: FogFalloff) -> (f32, f32) {
        match falloff {
            FogFalloff::Linear { start, end } => (start, end),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_haze_is_thickest_at_both_handoffs_and_clear_on_the_ground_and_high_in_orbit() {
        // The same, at its thickest, at both ends of the overlap and between them, whichever
        // frame shows it.
        for y in [LANDING_HEIGHT, 76.0, TAKEOFF_HEIGHT] {
            assert_eq!(distances(haze_at(y)), HAZE_NEAR, "at {y} m");
        }
        // None near the ground, nor once it clears in orbit: it starts beyond render distance
        // there, and beyond the far side of the globe.
        for y in [0.0, HAZE_FROM, HAZE_TO, ORBIT_CEILING] {
            assert_eq!(distances(haze_at(y)), HAZE_CLEAR, "at {y} m");
        }
        // Halfway up to the landing height, at 40 m, each distance is the geometric mean of its
        // clear and thickest ones: √(2000 × 60) = 346 m and √(4000 × 220) = 938 m.
        let (start, end) = distances(haze_at((HAZE_FROM + LANDING_HEIGHT) / 2.0));
        assert!((start - 346.4).abs() < 0.1, "{start}");
        assert!((end - 938.1).abs() < 0.1, "{end}");
        // And the sky darkens with height alone.
        let sky = Color::srgb(0.55, 0.75, 0.95);
        assert_eq!(sky_at(sky, 0.0), sky);
        assert_eq!(sky_at(sky, SPACE_FROM), SPACE);
    }
}
