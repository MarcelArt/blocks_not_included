//! Drawing the globe (`docs/plans/28-seamless-planetary-flight.md`): a low-detail sphere, made by
//! projecting the ground's grid of Chunk columns onto it, so the globe and the ground agree on
//! where everything is. Each Chunk column is one patch, in a checker of two shades of Dirt, so the
//! globe shows how the ground's Chunks squeeze towards the poles. The patches either side of the X
//! seam are tinted red, and those either side of the Z seam, round the poles, blue. The two
//! landmarks ([`GLOBE_LANDMARKS`]) stand on it as bright columns, far taller than the landmarks
//! themselves, so they show from orbit.
//!
//! All of it, and the sun that lights it, is on [`ORBIT_LAYER`], round [`GLOBE_CENTRE`].
//!
//! Bevy prepares what draws a mesh the first time a camera sees it, which takes a moment. So
//! until the player first takes off, a copy of the globe and of each column, far too small to
//! see, stays just in front of the camera on the ground's layer ([`WarmUp`]): by the first
//! takeoff, everything that draws the globe is ready, and it shows at once.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use sim::CHUNK_SIZE;

use super::{GLOBE_CENTRE, GLOBE_LANDMARKS, Globe, ORBIT_LAYER, REFERENCE_Y};
use crate::render::{SUN_DIRECTION, SUN_ILLUMINANCE};
use crate::session::Session;

/// How many quads each Chunk column's patch is split into along x and along z.
const PATCH_QUADS: usize = 4;

/// The checker's two shades of Dirt.
const GROUND: [Color; 2] = [Color::srgb(0.45, 0.34, 0.22), Color::srgb(0.36, 0.42, 0.24)];

/// The tints of the patches either side of the X seam, and either side of the Z seam.
const X_SEAM_TINT: Color = Color::srgb(1.0, 0.45, 0.4);
const Z_SEAM_TINT: Color = Color::srgb(0.45, 0.6, 1.0);

/// Each landmark's column on the globe: its colour, matching its landmark's look on the ground.
const MARKER_COLORS: [Color; 2] = [
    // The Z seam pond: Water.
    Color::srgb(0.2, 0.65, 1.0),
    // The far-side pyramid: Granite, made bright.
    Color::srgb(1.0, 0.6, 0.25),
];

/// A landmark's column on the globe, in metres: 3 across and 14 tall, on a globe of about 81 m.
const MARKER_SIZE: Vec3 = Vec3::new(3.0, 14.0, 3.0);

/// The globe's mesh.
#[derive(Component)]
pub struct GlobeSurface;

/// A copy of the globe's surface or of a landmark's column, far too small to see, that keeps
/// just in front of the camera on the ground until the player first takes off.
#[derive(Component)]
pub struct WarmUp;

/// How much smaller than the globe a [`WarmUp`] copy is: its 81 m radius becomes 0.08 mm, a
/// small fraction of a pixel a metre from the camera.
pub(super) const WARM_UP_SCALE: f32 = 1e-6;

/// The column marking a landmark on the globe.
#[derive(Component, Clone, Copy, Debug)]
pub struct GlobeMarker {
    pub name: &'static str,
}

/// Spawns the globe, its landmarks and its sun, for as long as the World is open.
pub(super) fn spawn(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    globe: &Globe,
) {
    let layer = RenderLayers::layer(ORBIT_LAYER);
    let surface = (
        Mesh3d(meshes.add(surface_mesh(globe))),
        MeshMaterial3d(materials.add(StandardMaterial {
            // White, so the vertex colours show. Matte, like the ground.
            base_color: Color::WHITE,
            perceptual_roughness: 1.0,
            reflectance: 0.1,
            ..default()
        })),
    );
    warm_up(commands, surface.clone());
    commands.spawn((
        GlobeSurface,
        surface,
        Transform::from_translation(GLOBE_CENTRE),
        layer.clone(),
        (NotShadowCaster, NotShadowReceiver),
        DespawnOnExit(Session::Open),
    ));
    let marker = meshes.add(Cuboid::from_size(MARKER_SIZE));
    for (landmark, color) in GLOBE_LANDMARKS.into_iter().zip(MARKER_COLORS) {
        let pos = landmark.pos;
        // The middle of its Cell, on the globe's surface.
        let ground = Vec3::new(pos.x as f32 + 0.5, REFERENCE_Y, pos.z as f32 + 0.5);
        let at = globe.to_orbit(ground);
        let frame = globe.ground_frame(at, ground.x);
        let looks = (
            Mesh3d(marker.clone()),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: color,
                unlit: true,
                ..default()
            })),
        );
        warm_up(commands, looks.clone());
        commands.spawn((
            GlobeMarker {
                name: landmark.name,
            },
            looks,
            Transform::from_translation(
                GLOBE_CENTRE + at + frame * Vec3::Y * (MARKER_SIZE.y / 2.0),
            )
            .with_rotation(frame),
            layer.clone(),
            (NotShadowCaster, NotShadowReceiver),
            DespawnOnExit(Session::Open),
        ));
    }
    // The ground's sun lights only the ground's layer.
    commands.spawn((
        DirectionalLight {
            illuminance: SUN_ILLUMINANCE,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::default().looking_to(SUN_DIRECTION, Vec3::Y),
        layer,
        DespawnOnExit(Session::Open),
    ));
}

/// Spawns a [`WarmUp`] copy of the mesh and material in `looks`, on the ground's layer.
fn warm_up(commands: &mut Commands, looks: (Mesh3d, MeshMaterial3d<StandardMaterial>)) {
    commands.spawn((
        WarmUp,
        looks,
        Transform::from_scale(Vec3::splat(WARM_UP_SCALE)),
        (NotShadowCaster, NotShadowReceiver),
        DespawnOnExit(Session::Open),
    ));
}

/// The globe's surface, round its centre: one patch per Chunk column of the ground, each made of
/// [`PATCH_QUADS`] × [`PATCH_QUADS`] quads, whose corners are the ground's grid projected onto the
/// globe at [`REFERENCE_Y`]. Facing outward, with normals pointing away from the centre.
pub(super) fn surface_mesh(globe: &Globe) -> Mesh {
    let chunks = (globe.around() / CHUNK_SIZE as f32).as_uvec2();
    let quad = CHUNK_SIZE as f32 / PATCH_QUADS as f32;
    let side = PATCH_QUADS + 1;
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    for chunk_z in 0..chunks.y {
        for chunk_x in 0..chunks.x {
            let color = patch_color(chunk_x, chunk_z, chunks)
                .to_linear()
                .to_f32_array();
            let first = positions.len() as u32;
            for i_z in 0..side {
                for i_x in 0..side {
                    let ground = Vec3::new(
                        (chunk_x as usize * PATCH_QUADS + i_x) as f32 * quad,
                        REFERENCE_Y,
                        (chunk_z as usize * PATCH_QUADS + i_z) as f32 * quad,
                    );
                    // The patches' far edge along z, a lap of z on, is the south pole. The
                    // projection takes it for the same ground as z = 0, the north pole.
                    let at = if ground.z >= globe.around().y {
                        Vec3::NEG_Y * globe.radius()
                    } else {
                        globe.to_orbit(ground)
                    };
                    positions.push(at.to_array());
                    normals.push(at.normalize().to_array());
                    colors.push(color);
                }
            }
            // Counterclockwise seen from outside, as from above on the ground: +x is east, and
            // +z south.
            let corner = |i_x: usize, i_z: usize| first + (i_z * side + i_x) as u32;
            for i_z in 0..PATCH_QUADS {
                for i_x in 0..PATCH_QUADS {
                    let (a, b) = (corner(i_x, i_z), corner(i_x + 1, i_z));
                    let (c, d) = (corner(i_x, i_z + 1), corner(i_x + 1, i_z + 1));
                    indices.extend([a, c, d, a, d, b]);
                }
            }
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}

/// The colour of the patch for the Chunk column at `chunk_x`, `chunk_z`, of `chunks` along each
/// axis: the checker's, tinted beside a seam.
fn patch_color(chunk_x: u32, chunk_z: u32, chunks: UVec2) -> Color {
    let beside = |at: u32, of: u32| at == 0 || at + 1 == of;
    let base = GROUND[((chunk_x + chunk_z) % 2) as usize].to_linear();
    let tint = |color: LinearRgba, tint: Color| {
        let tint = tint.to_linear();
        LinearRgba::rgb(
            color.red * tint.red,
            color.green * tint.green,
            color.blue * tint.blue,
        )
    };
    let mut color = base;
    if beside(chunk_x, chunks.x) {
        color = tint(color, X_SEAM_TINT);
    }
    if beside(chunk_z, chunks.y) {
        color = tint(color, Z_SEAM_TINT);
    }
    color.into()
}

#[cfg(test)]
mod tests {
    use bevy::mesh::VertexAttributeValues;
    use worldgen::PrototypePlanet;

    use super::*;

    #[test]
    fn the_surface_lies_on_the_globe_and_faces_outward() {
        let globe = Globe::new(PrototypePlanet::BOUNDS, REFERENCE_Y).expect("it wraps");
        let mesh = surface_mesh(&globe);
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("positions");
        };
        // 16 × 16 patches, each 5 × 5 corners.
        assert_eq!(positions.len(), 16 * 16 * 25);
        for &p in positions {
            let length = Vec3::from_array(p).length();
            assert!((length - globe.radius()).abs() < 1e-3, "{p:?}");
        }
        let Some(Indices::U32(indices)) = mesh.indices() else {
            panic!("indices");
        };
        // Every triangle that isn't squeezed into a pole faces away from the centre.
        let mut facing = 0;
        for triangle in indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|i| Vec3::from_array(positions[triangle[i] as usize]));
            let normal = (b - a).cross(c - a);
            if normal.length() > 1e-6 {
                assert!(normal.dot(a + b + c) > 0.0, "{a} {b} {c}");
                facing += 1;
            }
        }
        // Of 16 × 16 × 16 quads, two triangles each, the poles' rows each squeeze one triangle of
        // every quad to a line.
        assert_eq!(facing, 16 * 16 * 16 * 2 - 2 * 16 * PATCH_QUADS);
    }
}
