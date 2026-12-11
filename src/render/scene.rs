//! The sky, its light, which dims where little of the sky shows, the sun, and a lamp by the
//! camera. The camera is the player's (`crate::player`). The sun lasts as long as the World.

use bevy::asset::RenderAssetUsages;
use bevy::light::CascadeShadowConfigBuilder;
use bevy::prelude::*;
use bevy::render::render_resource::{
    Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
};
use sim::{CHUNK_SIZE, CellPos, Phase};

use crate::daylight::{DaylightClock, TICKS_PER_DAY};
use crate::overlay::ShownOverlay;
use crate::player::Player;
use crate::player::raycast::raycast;
use crate::session::{Session, SessionSystems};
use crate::sim_bridge::SimReport;
use crate::sim_bridge::{Elements, RENDER_DISTANCE};
use crate::world::WorldView;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::PrimitiveTopology;

/// A clear daytime blue.
const SKY: Color = Color::srgb(0.55, 0.75, 0.95);

// Under the camera's default exposure (EV100 9.7), a face lit by `E` lux at angle θ shows at
// about its colour × E × cos θ / π × 0.001, and sky light of intensity `B` from the way it faces
// adds its colour × B × 0.001. These values put a sunlit top face at about its Element's colour,
// sides the sun reaches at about 0.7 and 0.5 of it, and shade at 0.2 to 0.55 by which way a face
// points, so every Element keeps its colour and each side of a cube has its own shade. Brighter
// light washes the colours out.

/// The sun's illuminance, in lux: about 0.65 of a top face's colour.
const SUN_ILLUMINANCE: f32 = 2_500.0;

/// Beyond the surface render distance, so terrain occludes celestial objects.
const SKY_RADIUS: f32 = 1600.0;

/// Light from the sky, which also reaches faces the sun doesn't: slightly blue.
const SKY_LIGHT: Color = Color::srgb(0.8, 0.87, 1.0);

/// How bright the sky light is on a face that points up: about 0.55 of its colour.
const SKY_LIGHT_INTENSITY: f32 = 550.0;

/// The share of [`SKY_LIGHT_INTENSITY`] a face gets by which way it points. Flat ambient light
/// leaves faces of one colour alike wherever the sun doesn't reach, as in a cave, so that a floor
/// can't be told from the wall or the drop beyond it. The sky is brightest overhead and darkest
/// underfoot, and the x and z sides differ so that two walls meeting at a corner do too.
const SKY_LIGHT_UP: f32 = 1.0;
const SKY_LIGHT_X: f32 = 0.72;
const SKY_LIGHT_Z: f32 = 0.56;
const SKY_LIGHT_DOWN: f32 = 0.4;

/// The sky light's intensity where no sky shows at all, as when sealed in underground: dark, but
/// every face still shows in the shade of the way it points, so the shapes of the Cells do too.
const ENCLOSED_SKY_LIGHT_INTENSITY: f32 = 45.0;

/// The share of the sky the player must see for full daylight. Beside a cliff or under an
/// overhang, at least this much shows. Less dims the sky light towards
/// [`ENCLOSED_SKY_LIGHT_INTENSITY`].
const OPEN_SKY: f32 = 0.4;

/// How far a ray looks for the sky, in metres. One that meets nothing solid within it counts as
/// reaching the sky.
const SKY_REACH: f32 = 48.0;

/// How often the sky the player sees is looked for again, in seconds.
const SKY_CHECK_INTERVAL: f32 = 0.1;

/// How quickly the light follows the sky the player sees, like eyes adjusting: the share of the
/// way it goes in a second is 1 − e^(−rate).
const DAYLIGHT_RATE: f32 = 2.0;

/// The lamp's luminous power, in lumens, where no sky shows; it fades out as daylight comes in.
/// 0 turns it off. At 200,000, from a metre behind the eyes, it adds about 0.2 of a face's colour
/// 4 m ahead (200,000 / (4π × 5²) ≈ 640 lux), and a seventh of that 12 m ahead.
const LAMP_INTENSITY: f32 = 0.0;

/// How far the lamp reaches, in metres.
const LAMP_RANGE: f32 = 40.0;

/// Where the lamp hangs from the camera: above and behind the eyes, so the faces right in front
/// of the player aren't washed out.
const LAMP_OFFSET: Vec3 = Vec3::new(0.0, 0.4, 1.0);

/// Warm, against the sky light's blue.
const LAMP_COLOR: Color = Color::srgb(1.0, 0.95, 0.86);

/// The sky colour and its light, which dims where little of the sky shows, the sun, and the lamp
/// that lights the player's way where the sky doesn't. Needs the session and the sim bridge.
pub struct ScenePlugin;

impl Plugin for ScenePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(SKY))
            // The sky light takes its place.
            .insert_resource(GlobalAmbientLight::NONE)
            .init_resource::<SkyLight>()
            .add_systems(Startup, (make_sky_light, make_celestial_assets))
            .add_systems(
                OnEnter(Session::Open),
                spawn_sun.in_set(SessionSystems::Build),
            )
            .add_systems(
                Update,
                (
                    light_cameras_with_the_sky,
                    update_sky.after(crate::player::PlayerSystems),
                    follow_daylight,
                )
                    .chain()
                    .run_if(in_state(Session::Open)),
            );
    }
}

#[derive(Component)]
struct Sun;

#[derive(Component)]
enum SkyBody {
    Disc,
    Stars,
}

#[derive(Resource)]
struct CelestialAssets {
    disc: Handle<Mesh>,
    stars: Handle<Mesh>,
    sunlight: Handle<StandardMaterial>,
    starlight: Handle<StandardMaterial>,
}

fn make_celestial_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // A fixed hemisphere of small triangles. One mesh keeps the whole star field one draw.
    let mut vertices = Vec::new();
    let mut random = 7321_u32;
    let mut sample = || {
        random = random.wrapping_mul(1664525).wrapping_add(1013904223);
        (random >> 8) as f32 / 16777216.0
    };
    for _ in 0..900 {
        let y = sample();
        let azimuth = sample() * std::f32::consts::TAU;
        let horizontal = Vec3::new(azimuth.cos(), 0.0, azimuth.sin());
        let direction = horizontal * (1.0 - y * y).sqrt() + Vec3::Y * y;
        let centre = direction * SKY_RADIUS;
        let radius = 1.3 + 2.8 * sample().powi(3);
        let right = horizontal.cross(Vec3::Y);
        let up = right.cross(direction);
        vertices.extend(
            [
                centre + up * radius,
                centre - (right + up) * radius,
                centre + (right - up) * radius,
            ]
            .map(|p| p.to_array()),
        );
    }
    let stars = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vertices);
    let material = |color| StandardMaterial {
        base_color: color,
        unlit: true,
        fog_enabled: false,
        cull_mode: None,
        ..default()
    };
    commands.insert_resource(CelestialAssets {
        disc: meshes.add(Sphere::new(30.0)),
        stars: meshes.add(stars),
        sunlight: materials.add(material(Color::srgb(1.0, 0.94, 0.73))),
        starlight: materials.add(material(Color::WHITE)),
    });
}

fn spawn_sun(mut commands: Commands, assets: Res<CelestialAssets>) {
    for (body, mesh, material) in [
        (SkyBody::Stars, &assets.stars, &assets.starlight),
        (SkyBody::Disc, &assets.disc, &assets.sunlight),
    ] {
        commands.spawn((
            body,
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            NotShadowCaster,
            NotShadowReceiver,
            DespawnOnExit(Session::Open),
        ));
    }
    let render_distance = (RENDER_DISTANCE.horizontal as usize * CHUNK_SIZE) as f32;
    commands.spawn((
        DespawnOnExit(Session::Open),
        Sun,
        DirectionalLight {
            illuminance: SUN_ILLUMINANCE,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::default(),
        CascadeShadowConfigBuilder {
            first_cascade_far_bound: 24.0,
            maximum_distance: render_distance,
            ..default()
        }
        .build(),
    ));
}

/// The tilted arc keeps the noon sun off the zenith and casts readable shadows.
fn sun_direction(local_tick: u64) -> Vec3 {
    let angle = local_tick as f32 / TICKS_PER_DAY as f32 * std::f32::consts::TAU;
    Vec3::X * angle.sin() - Vec3::new(0.0, 0.90, 0.436).normalize() * angle.cos()
}

fn daylight_strength(elevation: f32) -> f32 {
    let t = ((elevation + 0.12) / 0.48).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update_sky(
    clock: Res<DaylightClock>,
    report: Res<SimReport>,
    overlay: Option<Res<ShownOverlay>>,
    mut camera: Query<(&Transform, &mut Camera), (With<Player>, Without<Sun>, Without<SkyBody>)>,
    mut sun: Query<(&mut Transform, &mut DirectionalLight), (With<Sun>, Without<SkyBody>)>,
    mut bodies: Query<(&SkyBody, &mut Transform, &mut Visibility)>,
    assets: Res<CelestialAssets>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Ok((eye, mut camera)) = camera.single_mut() else {
        return;
    };
    let direction = sun_direction(clock.local_tick(report.tick));
    let elevation = direction.y;
    let day = daylight_strength(elevation);
    let night = Color::srgb(0.036, 0.052, 0.11);
    let dusk = Color::srgb(0.90, 0.48, 0.36);
    let sky = night
        .mix(&dusk, ((elevation + 0.22) / 0.22).clamp(0.0, 1.0))
        .mix(&SKY, (elevation / 0.36).clamp(0.0, 1.0));
    let hidden = overlay.is_some_and(|overlay| overlay.0.is_some());
    camera.clear_color = if hidden {
        ClearColorConfig::Default
    } else {
        ClearColorConfig::Custom(sky)
    };
    for (mut transform, mut light) in &mut sun {
        transform.look_to(-direction, Vec3::Y);
        light.illuminance = SUN_ILLUMINANCE * (elevation / 0.38).clamp(0.0, 1.0);
        light.color = dusk.mix(&Color::WHITE, day);
    }
    let stars = (-elevation / 0.25).clamp(0.0, 1.0);
    if let Some(mut material) = materials.get_mut(&assets.starlight) {
        material.base_color = sky.mix(&Color::srgb(0.80, 0.88, 1.0), stars);
    }
    for (body, mut transform, mut visibility) in &mut bodies {
        let visible = match body {
            SkyBody::Disc => {
                transform.translation = eye.translation + direction * SKY_RADIUS;
                elevation > -0.022
            }
            SkyBody::Stars => {
                transform.translation = eye.translation;
                stars > 0.0
            }
        };
        *visibility = if visible && !hidden {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
}

/// The light the sky casts on everything a camera sees, from every direction.
#[derive(Resource)]
struct SkyLightMap(EnvironmentMapLight);

/// How bright the camera's daylight is, as a share of full daylight under the open sky: its sky
/// light's eased intensity over [`SKY_LIGHT_INTENSITY`], and at least 0.05. What lights itself,
/// such as the clouds, dims with it.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct SkyLight(pub f32);

impl Default for SkyLight {
    fn default() -> Self {
        Self(1.0)
    }
}

fn make_sky_light(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let cubemap = images.add(sky_light_cubemap());
    commands.insert_resource(SkyLightMap(EnvironmentMapLight {
        diffuse_map: cubemap.clone(),
        specular_map: cubemap,
        intensity: SKY_LIGHT_INTENSITY,
        ..default()
    }));
}

/// The sky light seen from each way a face can point: one texel on each side of a cube, in
/// [`SKY_LIGHT`] at the share of its brightness that side gets.
fn sky_light_cubemap() -> Image {
    // wgpu's order for the sides of a cube.
    let sides = [
        SKY_LIGHT_X,    // +x
        SKY_LIGHT_X,    // −x
        SKY_LIGHT_UP,   // +y
        SKY_LIGHT_DOWN, // −y
        SKY_LIGHT_Z,    // +z
        SKY_LIGHT_Z,    // −z
    ];
    let sky = SKY_LIGHT.to_linear();
    let texels = sides
        .into_iter()
        .flat_map(|share| {
            [sky.red * share, sky.green * share, sky.blue * share, 1.0]
                .map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8)
        })
        .collect();
    Image {
        texture_view_descriptor: Some(TextureViewDescriptor {
            dimension: Some(TextureViewDimension::Cube),
            ..default()
        }),
        ..Image::new(
            Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 6,
            },
            TextureDimension::D2,
            texels,
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::RENDER_WORLD,
        )
    }
}

/// Gives every 3D camera the sky light, and a lamp, once it is spawned.
fn light_cameras_with_the_sky(
    mut commands: Commands,
    sky: Res<SkyLightMap>,
    cameras: Query<Entity, (With<Camera3d>, Without<EnvironmentMapLight>)>,
) {
    for camera in &cameras {
        commands
            .entity(camera)
            .insert((sky.0.clone(), Daylight::FULL))
            .with_child((
                Lamp,
                PointLight {
                    color: LAMP_COLOR,
                    // Off in full daylight.
                    intensity: 0.0,
                    range: LAMP_RANGE,
                    // It hangs by the eyes, so the shadows it would cast hide behind what casts
                    // them.
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_translation(LAMP_OFFSET),
            ));
    }
}

/// A light by a camera's eyes, which lights the way where the sky doesn't. The sky light alone
/// shows a cave's near and far faces alike; the lamp shows the near ones brighter, so a drop
/// stands out from the floor before it.
#[derive(Component)]
struct Lamp;

/// How much daylight reaches a camera, from 0 where no sky shows to 1 under open sky.
#[derive(Component, Clone, Copy, Debug)]
struct Daylight {
    /// Eased towards `target`, as eyes adjust.
    level: f32,
    /// What the sky the camera last saw lets in.
    target: f32,
    /// When to look for the sky again, in seconds since startup.
    next_check: f32,
}

impl Daylight {
    const FULL: Self = Self {
        level: 1.0,
        target: 1.0,
        next_check: 0.0,
    };
}

/// Dims each camera's sky light, and brings up its lamp, as less of the sky shows from it, and
/// keeps [`SkyLight`] in step.
fn follow_daylight(
    (time, clock, report): (Res<Time>, Res<DaylightClock>, Res<SimReport>),
    view: Res<WorldView>,
    elements: Res<Elements>,
    mut cameras: Query<(
        &GlobalTransform,
        &mut Daylight,
        &mut EnvironmentMapLight,
        &Children,
    )>,
    mut lamps: Query<&mut PointLight, With<Lamp>>,
    mut light: ResMut<SkyLight>,
) {
    let day = daylight_strength(sun_direction(clock.local_tick(report.tick)).y);
    let open_intensity = 140.0 + (SKY_LIGHT_INTENSITY - 140.0) * day;
    let now = time.elapsed_secs();
    let ease = 1.0 - (-DAYLIGHT_RATE * time.delta_secs()).exp();
    let is_solid = |cell: IVec3| {
        view.cell(CellPos::new(cell.x, cell.y, cell.z))
            .is_some_and(|cell| elements.0.get(cell.element).phase == Phase::Solid)
    };
    for (transform, mut daylight, mut sky, children) in &mut cameras {
        if now >= daylight.next_check {
            daylight.target = daylight_from(sky_seen(transform.translation(), is_solid));
            daylight.next_check = now + SKY_CHECK_INTERVAL;
        }
        daylight.level += (daylight.target - daylight.level) * ease;
        let level = daylight.level;
        sky.intensity =
            ENCLOSED_SKY_LIGHT_INTENSITY + (open_intensity - ENCLOSED_SKY_LIGHT_INTENSITY) * level;
        light.set_if_neq(SkyLight((sky.intensity / SKY_LIGHT_INTENSITY).max(0.05)));
        for &child in children {
            if let Ok(mut lamp) = lamps.get_mut(child) {
                lamp.intensity = LAMP_INTENSITY * (1.0 - level);
            }
        }
    }
}

/// The share of the sky seen from `eye`: of the rays cast up from it along [`sky_directions`],
/// those that meet no Cell `is_solid` holds for within [`SKY_REACH`].
fn sky_seen(eye: Vec3, is_solid: impl Fn(IVec3) -> bool) -> f32 {
    let directions = sky_directions();
    let open = directions
        .iter()
        .filter(|&&direction| raycast(eye, direction, SKY_REACH, &is_solid).is_none())
        .count();
    open as f32 / directions.len() as f32
}

/// The ways [`sky_seen`] looks for the sky: straight up, and six each at 60° and 35° above the
/// horizon, at 0°, 60°, … 300° around from +x.
fn sky_directions() -> [Vec3; 13] {
    std::array::from_fn(|i| {
        if i == 0 {
            return Vec3::Y;
        }
        let elevation = [60.0_f32, 35.0][(i - 1) / 6].to_radians();
        let azimuth = ((i - 1) % 6) as f32 * 60.0_f32.to_radians();
        Vec3::new(
            elevation.cos() * azimuth.cos(),
            elevation.sin(),
            elevation.cos() * azimuth.sin(),
        )
    })
}

/// How much daylight seeing `seen` of the sky lets in: all of it from [`OPEN_SKY`] up, easing
/// down to none with no sky at all.
fn daylight_from(seen: f32) -> f32 {
    let t = (seen / OPEN_SKY).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sunlight_changes_from_noon_to_midnight_at_a_stopped_tick() {
        let mut app = App::new();
        app.init_resource::<SimReport>()
            .init_resource::<DaylightClock>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_systems(Startup, make_celestial_assets)
            .add_systems(Update, update_sky);
        app.world_mut().spawn((
            Player(crate::player::movement::Body::standing_at(Vec3::ZERO)),
            Camera::default(),
            Transform::default(),
        ));
        let sun = app
            .world_mut()
            .spawn((Sun, DirectionalLight::default(), Transform::default()))
            .id();
        for (local, lux) in [(3000, 2500.), (0, 0.)] {
            app.world_mut()
                .resource_mut::<DaylightClock>()
                .set_local_tick(0, local);
            app.update();
            assert_eq!(
                app.world()
                    .get::<DirectionalLight>(sun)
                    .unwrap()
                    .illuminance,
                lux
            );
            assert_eq!(app.world().resource::<SimReport>().tick, 0);
        }
    }

    /// The eyes in the middle of the Cell at the origin.
    const EYE: Vec3 = Vec3::new(0.5, 0.5, 0.5);

    #[test]
    fn in_the_open_the_whole_sky_shows() {
        assert_eq!(sky_seen(EYE, |_| false), 1.0);
    }

    #[test]
    fn sealed_in_no_sky_shows() {
        // Every Cell is solid but the one the eyes are in.
        assert_eq!(sky_seen(EYE, |cell| cell != IVec3::ZERO), 0.0);
        assert_eq!(daylight_from(0.0), 0.0);
    }

    #[test]
    fn a_low_roof_hides_the_whole_sky() {
        // Everything from 4 Cells up is solid.
        assert_eq!(sky_seen(EYE, |cell| cell.y >= 4), 0.0);
    }

    #[test]
    fn a_roof_out_of_reach_counts_as_sky() {
        // Everything from 60 Cells up is solid. Straight up, the rays reach y = 48.5 at most.
        assert_eq!(sky_seen(EYE, |cell| cell.y >= 60), 1.0);
    }

    #[test]
    fn a_wall_on_one_side_hides_the_sky_there_but_leaves_full_daylight() {
        // Everything from x = 3 on is solid. Of the 13 rays, the 3 in each ring that lean
        // towards +x (at 0°, 60° and 300° around) meet it; straight up and the other 6 don't.
        let seen = sky_seen(EYE, |cell| cell.x >= 3);
        assert_eq!(seen, 7.0 / 13.0);
        // Beside a cliff, under an overhang: still daylight.
        assert_eq!(daylight_from(seen), 1.0);
    }
}

#[cfg(test)]
mod solar_tests {
    use super::*;

    #[test]
    fn sunrise_is_on_the_eastern_horizon_and_midnight_wrap_is_continuous() {
        // At 06:00 the sun rises due east. A Tick either side moves it through the horizon.
        assert!(sun_direction(1500).distance(Vec3::X) < 0.0001);
        assert!(sun_direction(1499).y < 0.0 && sun_direction(1501).y > 0.0);
        // One Tick subtends 2π/6000 radians, including across midnight.
        assert!(sun_direction(5999).distance(sun_direction(0)) < 0.0011);
    }
}
