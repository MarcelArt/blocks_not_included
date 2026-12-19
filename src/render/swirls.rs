//! Swirls of churning liquid where it moves between resting and Falling: at each lip, where a
//! resting liquid Cell pours sideways into a Falling Cell of the same liquid, and at each
//! landing, where a Falling Cell of the same liquid stands on a resting one.
//!
//! [`swirl_sites`] finds a Chunk's sites as it is meshed, so they change exactly when its meshes
//! do. [`Swirls`] keeps each site's swirl from one meshing to the next, fading it in when its site
//! appears and out when it goes. Each frame, `draw_swirls` builds one mesh of camera-facing
//! quads from the swirls nearest the camera, and a second for those that glow, as molten rock's
//! and metal's do.

use std::collections::HashMap;

use bevy::prelude::*;
use sim::{Cell, ChunkPos};

use super::fluids::FluidLooks;
use super::mesher::{ChunkGeometry, ChunkNeighbourhood, chunk_local};
use super::{FluidEffects, drawn_at};
use crate::sim_bridge::SimFocus;
use crate::world::{WorldView, liquid_fill};

/// Where liquid moves between resting and Falling.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SwirlKind {
    /// Liquid pours sideways over the edge of a resting Cell, `toward` its Falling neighbour,
    /// one step along x or along z, as `[x, z]`.
    Lip { toward: [i32; 2] },
    /// A stream lands on a resting Cell from the Falling Cell above it.
    Landing,
}

/// Where a swirl shows, and how.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwirlSite {
    pub kind: SwirlKind,
    /// The resting Cell, relative to the Chunk's origin.
    pub cell: [i32; 3],
    /// Where the swirl's centre sits, relative to the Chunk's origin.
    pub at: Vec3,
    /// The Falling Cell's Mass / Capacity, 0–1.
    pub strength: f32,
    /// The liquid's colour, linear RGBA.
    pub color: [f32; 4],
    /// Whether the liquid glows, as molten rock and metal do.
    pub glows: bool,
}

/// Every lip and landing of this Chunk's resting liquid Cells, in the order of their Cells, and
/// for each Cell its lips, in the order of [`AROUND`], before its landing.
///
/// Only the Chunk's own Cells make sites, so a site at a border belongs to exactly one Chunk,
/// though the Falling Cell may be across it. A Cell over an unknown Cell, in a Chunk that isn't
/// loaded, counts as resting.
pub fn swirl_sites(neighbourhood: &ChunkNeighbourhood, looks: &FluidLooks) -> Vec<SwirlSite> {
    let mut sites = Vec::new();
    let cell_at = |pos: [i32; 3]| neighbourhood.cell(pos);
    let below = |[x, y, z]: [i32; 3]| [x, y - 1, z];
    for (index, &cell) in neighbourhood.cells().iter().enumerate() {
        let Some(liquid) = looks.liquid(cell.element) else {
            continue;
        };
        let pos = chunk_local(index).map(|c| c as i32);
        if looks.is_falling(cell, cell_at(below(pos))) {
            continue;
        }
        // The Cell at `pos`, if it holds this liquid and is Falling.
        let falling = |pos: [i32; 3]| -> Option<Cell> {
            cell_at(pos).filter(|&other| {
                other.element == cell.element && looks.is_falling(other, cell_at(below(pos)))
            })
        };
        let [x, y, z] = pos;
        let above = [x, y + 1, z];
        // Only the same liquid at rest above fills this Cell to its top, as the liquid's mesh has
        // it.
        let covered = cell_at(above).is_some_and(|other| other.element == cell.element)
            && falling(above).is_none();
        let surface = y as f32 + liquid_fill(cell.mass_grams, liquid.capacity_grams, covered);
        let centre = Vec3::new(x as f32 + 0.5, surface, z as f32 + 0.5);
        let site = |kind, at, falling: Cell| SwirlSite {
            kind,
            cell: pos,
            at,
            strength: (falling.mass_grams as f32 / liquid.capacity_grams).clamp(0.0, 1.0),
            color: liquid.color,
            glows: liquid.glows,
        };
        for toward in AROUND {
            let [dx, dz] = toward;
            if let Some(beside) = falling([x + dx, y, z + dz]) {
                // The middle of the side the two Cells share.
                let at = centre + Vec3::new(dx as f32, 0.0, dz as f32) * 0.5;
                sites.push(site(SwirlKind::Lip { toward }, at, beside));
            }
        }
        if let Some(stream) = falling(above) {
            sites.push(site(SwirlKind::Landing, centre, stream));
        }
    }
    sites
}

/// The four sides of a Cell, as steps along x and z.
const AROUND: [[i32; 2]; 4] = [[1, 0], [-1, 0], [0, 1], [0, -1]];

/// How long a swirl takes to fade fully in or out.
const FADE_SECONDS: f32 = 0.3;

/// The most swirls drawn at once: those nearest the camera.
const MOST_DRAWN: usize = 256;

/// Each live swirl, by the Chunk and Cell it belongs to and its kind, which says which way it
/// faces.
#[derive(Resource, Default)]
pub struct Swirls {
    live: HashMap<SwirlKey, Swirl>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct SwirlKey {
    chunk: ChunkPos,
    cell: [i32; 3],
    kind: SwirlKind,
}

/// A swirl and how far it has faded in.
#[derive(Clone, Copy, Debug)]
struct Swirl {
    site: SwirlSite,
    chunk: ChunkPos,
    /// How far it has faded in, 0–1.
    alpha: f32,
    /// What `alpha` moves towards: 1 while its site is there, 0 once it has gone.
    target: f32,
    /// Where in its loop its animation starts, 0–1.
    phase: f32,
    /// Whether its animation is drawn mirrored.
    mirrored: bool,
}

impl Swirls {
    /// Takes up `sites`, all the sites of the Chunk at `chunk` as it was just meshed. A new site's
    /// swirl starts to fade in, one seen before takes the site's new place and strength, and one
    /// whose site has gone starts to fade out.
    pub fn apply(&mut self, chunk: ChunkPos, sites: &[SwirlSite]) {
        self.fade_out(chunk);
        for &site in sites {
            let key = SwirlKey {
                chunk,
                cell: site.cell,
                kind: site.kind,
            };
            let swirl = self.live.entry(key).or_insert_with(|| {
                let hash = hash(key);
                Swirl {
                    site,
                    chunk,
                    alpha: 0.0,
                    target: 1.0,
                    phase: unit(hash),
                    mirrored: hash & 1 == 1,
                }
            });
            swirl.site = site;
            swirl.target = 1.0;
        }
    }

    /// Fades out every swirl of the Chunk at `chunk`, which has left the view.
    pub fn fade_out(&mut self, chunk: ChunkPos) {
        for swirl in self.live.values_mut().filter(|swirl| swirl.chunk == chunk) {
            swirl.target = 0.0;
        }
    }

    /// Moves each swirl `seconds` further through its fade, and drops those that have faded out.
    pub fn advance(&mut self, seconds: f32) {
        let step = seconds / FADE_SECONDS;
        self.live.retain(|_, swirl| {
            swirl.alpha = if swirl.alpha < swirl.target {
                (swirl.alpha + step).min(swirl.target)
            } else {
                (swirl.alpha - step).max(swirl.target)
            };
            swirl.alpha > 0.0 || swirl.target > 0.0
        });
    }

    /// Where each swirl that shows is drawn, with the swirl: at most `count` of them, those nearest
    /// `camera`, the farthest first, so that they blend over one another in order. `origin` says
    /// where each Chunk is drawn.
    fn nearest(
        &self,
        camera: Vec3,
        origin: impl Fn(ChunkPos) -> Vec3,
        count: usize,
    ) -> Vec<(Vec3, &Swirl)> {
        let mut shown: Vec<(f32, Vec3, &Swirl)> = self
            .live
            .values()
            .filter(|swirl| swirl.alpha > 0.0)
            .map(|swirl| {
                let at = origin(swirl.chunk) + swirl.site.at;
                (at.distance_squared(camera), at, swirl)
            })
            .collect();
        if shown.len() > count {
            shown.select_nth_unstable_by(count, |a, b| a.0.total_cmp(&b.0));
            shown.truncate(count);
        }
        shown.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        shown
            .into_iter()
            .map(|(_, at, swirl)| (at, swirl))
            .collect()
    }
}

/// The entity drawing every swirl that shows, or, with `glows`, every one that glows.
#[derive(Component, Debug)]
pub struct SwirlMesh {
    glows: bool,
    /// Its mesh, rebuilt every frame. The entity has no [`Mesh3d`] while it has nothing to draw:
    /// Bevy warns about a mesh without vertices.
    mesh: Handle<Mesh>,
}

/// The texture: eight frames of 32 × 32 px in one horizontal strip.
const TEXTURE: &str = "textures/swirl.png";

/// How many frames each swirl loops through, and how fast.
const FRAMES: f64 = 8.0;
const FRAMES_PER_SECOND: f64 = 12.0;

/// Moves swirls to the back of Bevy's order for drawing translucent meshes, so they blend over
/// the liquid and rain they sit in. Bevy sorts translucent meshes by the middle of their bounds,
/// and that of the swirls' mesh lies wherever the swirls' middle is, often beyond the liquid
/// around them. As a depth bias it also shifts their depth by about 10⁻⁴ of their distance, too
/// little to see.
const DRAWN_AFTER_TRANSLUCENT: f32 = 1_000.0;

/// Starts a World's swirls: none live, and the two entities that draw them, which an Overlay
/// hides.
pub(super) fn set_up_swirls(
    mut commands: Commands,
    meshes: Res<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    assets: Res<AssetServer>,
) {
    let texture: Handle<Image> = assets
        .load_builder()
        .with_settings(|settings: &mut bevy::image::ImageLoaderSettings| {
            settings.sampler = bevy::image::ImageSampler::nearest();
        })
        .load(TEXTURE);
    // In the liquid's colour, whatever the light: a swirl is foam on the surface.
    let churning = StandardMaterial {
        base_color_texture: Some(texture.clone()),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        depth_bias: DRAWN_AFTER_TRANSLUCENT,
        ..default()
    };
    // Lit, as glowing rain is: an unlit material shows no emissive light.
    let glowing = StandardMaterial {
        base_color_texture: Some(texture.clone()),
        emissive_texture: Some(texture),
        emissive: super::MAGMA_EMISSIVE,
        alpha_mode: AlphaMode::Blend,
        depth_bias: DRAWN_AFTER_TRANSLUCENT,
        ..default()
    };
    commands.insert_resource(Swirls::default());
    for (glows, material) in [(false, churning), (true, glowing)] {
        commands.spawn((
            SwirlMesh {
                glows,
                mesh: meshes.reserve_handle(),
            },
            crate::overlay::NormalLook,
            MeshMaterial3d(materials.add(material)),
            Transform::default(),
            Visibility::default(),
            bevy::light::NotShadowCaster,
            // Swirls are drawn about the camera, and their mesh changes every frame.
            bevy::camera::visibility::NoFrustumCulling,
            DespawnOnExit(crate::session::Session::Open),
        ));
    }
}

/// Moves every swirl through its fade by the frame's time, whether or not swirls are drawn, so
/// that turning them back on doesn't make them all pop in.
pub(super) fn fade_swirls(time: Res<Time>, mut swirls: ResMut<Swirls>) {
    swirls.advance(time.delta_secs());
}

/// Draws the swirls nearest the camera, at most [`MOST_DRAWN`], each where its Chunk is drawn:
/// one mesh for those that glow, and one for the rest. Draws nothing while
/// [`FluidEffects::swirls`] is off.
///
/// A mesh with nothing to draw loses its `Mesh3d`, since Bevy warns about a mesh without
/// vertices. Bevy then forgets the entity's material too, and takes it up again only when the
/// material changes, so the material is set again whenever the `Mesh3d` comes back.
pub(super) fn draw_swirls(
    mut commands: Commands,
    (time, effects, swirls): (Res<Time>, Res<FluidEffects>, Res<Swirls>),
    camera: Single<&GlobalTransform, With<Camera3d>>,
    (view, focus): (Res<WorldView>, Res<SimFocus>),
    mut meshes: ResMut<Assets<Mesh>>,
    drawing: Query<(
        Entity,
        &SwirlMesh,
        &MeshMaterial3d<StandardMaterial>,
        Has<Mesh3d>,
    )>,
) {
    let mut layers = [ChunkGeometry::default(), ChunkGeometry::default()];
    if effects.swirls {
        let facing = Facing {
            right: camera.right().as_vec3(),
            up: camera.up().as_vec3(),
            back: camera.back().as_vec3(),
        };
        let origin = |chunk| drawn_at(view.bounds(), chunk, focus.0);
        let clock = time.elapsed_secs_f64();
        for (at, swirl) in swirls.nearest(camera.translation(), origin, MOST_DRAWN) {
            push_swirl(
                &mut layers[usize::from(swirl.site.glows)],
                at,
                swirl,
                facing,
                clock,
            );
        }
    }
    for (entity, drawing, material, shown) in &drawing {
        let geometry = std::mem::take(&mut layers[usize::from(drawing.glows)]);
        if geometry.is_empty() {
            if shown {
                commands.entity(entity).remove::<Mesh3d>();
            }
            continue;
        }
        meshes
            .insert(&drawing.mesh, geometry.into_mesh())
            .expect("the swirl mesh's handle keeps its place in the mesh assets");
        if !shown {
            commands
                .entity(entity)
                .insert((Mesh3d(drawing.mesh.clone()), material.clone()));
        }
    }
}

/// Which way the camera looks: its right, up and back, as unit vectors in the world.
#[derive(Clone, Copy, Debug)]
struct Facing {
    right: Vec3,
    up: Vec3,
    back: Vec3,
}

/// Adds `swirl` drawn at `at` as a quad facing the camera, which `facing` says the way of,
/// showing the frame of its animation for `clock`, the time in seconds.
fn push_swirl(
    geometry: &mut ChunkGeometry,
    at: Vec3,
    swirl: &Swirl,
    Facing { right, up, back }: Facing,
    clock: f64,
) {
    let strength = swirl.site.strength;
    let half = (0.5 + 0.7 * strength) * 0.5;
    let [r, g, b, _] = swirl.site.color;
    let color = [r, g, b, swirl.alpha * (0.35 + 0.65 * strength)];
    let frame = (clock * FRAMES_PER_SECOND + f64::from(swirl.phase) * FRAMES)
        .floor()
        .rem_euclid(FRAMES);
    let (mut left_u, mut right_u) = ((frame / FRAMES) as f32, ((frame + 1.0) / FRAMES) as f32);
    if swirl.mirrored {
        std::mem::swap(&mut left_u, &mut right_u);
    }
    let first = u32::try_from(geometry.positions.len()).expect("fewer than 2³² vertices");
    // Counter-clockwise seen from the camera: the bottom's left and right corners, then the
    // top's right and left. The texture's rows run down from v = 0.
    for (across, rise, u, v) in [
        (-1.0, -1.0, left_u, 1.0),
        (1.0, -1.0, right_u, 1.0),
        (1.0, 1.0, right_u, 0.0),
        (-1.0, 1.0, left_u, 0.0),
    ] {
        geometry
            .positions
            .push((at + (right * across + up * rise) * half).to_array());
        geometry.normals.push(back.to_array());
        geometry.uvs.push([u, v]);
        geometry.colors.push(color);
    }
    geometry
        .indices
        .extend([0, 1, 2, 0, 2, 3].map(|corner| first + corner));
}

/// A well-mixed hash of a swirl's Chunk, Cell and kind, so neighbouring swirls differ.
fn hash(key: SwirlKey) -> u32 {
    let SwirlKey { chunk, cell, kind } = key;
    let kind = match kind {
        SwirlKind::Lip { toward: [x, z] } => [1, x, z],
        SwirlKind::Landing => [2, 0, 0],
    };
    let mut h: u32 = 0x811C_9DC5;
    for value in [chunk.x, chunk.y, chunk.z]
        .into_iter()
        .chain(cell)
        .chain(kind)
    {
        h = (h ^ value as u32).wrapping_mul(0x0100_0193);
        h ^= h >> 15;
        h = h.wrapping_mul(0x2C1B_3C6D);
        h ^= h >> 12;
    }
    h
}

/// `h` as a number from 0 up to, not including, 1, from its upper 24 bits.
fn unit(h: u32) -> f32 {
    (h >> 8) as f32 / (1 << 24) as f32
}

#[cfg(test)]
mod tests {
    use sim::CellPos;

    use super::*;
    use crate::render::test_support::{
        World, elements, origin_neighbourhood, triangles_of, world_with_mass,
    };

    /// Water's colour at `LIQUID_ALPHA`.
    const WATER: [f32; 4] = [0.15, 0.35, 0.8, 0.6];
    /// Magma's colour: it is drawn opaque.
    const MAGMA: [f32; 4] = [1.0, 0.35, 0.05, 1.0];
    /// Molten Copper's colour: it glows, so it is drawn opaque as Magma is.
    const MOLTEN_COPPER: [f32; 4] = [1.0, 0.45, 0.2, 1.0];

    fn sites(world: &World) -> Vec<SwirlSite> {
        swirl_sites(
            &origin_neighbourhood(world),
            &FluidLooks::new(&elements(), FluidEffects::default()),
        )
    }

    fn assert_near(actual: Vec3, expected: Vec3) {
        // Heights such as 0.6 aren't exact in `f32`.
        assert!(
            actual.abs_diff_eq(expected, 1e-5),
            "{actual} isn't {expected}"
        );
    }

    #[test]
    fn water_pouring_over_an_edge_makes_a_lip_at_the_edge_cells_surface() {
        let world = world_with_mass(&[
            (CellPos::new(4, 4, 4), "Granite", 1_000),
            (CellPos::new(4, 5, 4), "Water", 600_000),
            (CellPos::new(5, 5, 4), "Water", 200_000),
        ]);
        let sites = sites(&world);
        assert_eq!(sites.len(), 1, "{sites:?}");
        let lip = sites[0];
        assert_eq!(lip.kind, SwirlKind::Lip { toward: [1, 0] });
        assert_eq!(lip.cell, [4, 5, 4]);
        // The side shared with (5, 5, 4), at x = 5, halfway along z, at 600,000 / 1,000,000 of
        // the Cell's height above its floor at y = 5.
        assert_near(lip.at, Vec3::new(5.0, 5.6, 4.5));
        // 200,000 / 1,000,000.
        assert_eq!(lip.strength, 0.2);
        assert_eq!((lip.color, lip.glows), (WATER, false));
    }

    #[test]
    fn a_stream_landing_on_ground_makes_a_landing_at_the_resting_cells_surface() {
        let world = world_with_mass(&[
            (CellPos::new(4, 0, 4), "Granite", 1_000),
            (CellPos::new(4, 1, 4), "Water", 300_000),
            (CellPos::new(4, 2, 4), "Water", 500_000),
        ]);
        let sites = sites(&world);
        assert_eq!(sites.len(), 1, "{sites:?}");
        let landing = sites[0];
        assert_eq!(landing.kind, SwirlKind::Landing);
        assert_eq!(landing.cell, [4, 1, 4]);
        // The Cell's centre, at 0.3 of its height: the stream above is Falling, so it doesn't
        // fill the Cell to the top.
        assert_near(landing.at, Vec3::new(4.5, 1.3, 4.5));
        assert_eq!(landing.strength, 0.5);
    }

    #[test]
    fn a_stream_landing_on_a_full_pool_lands_on_its_resting_top_cell() {
        let world = world_with_mass(&[
            (CellPos::new(4, 0, 4), "Granite", 1_000),
            (CellPos::new(4, 1, 4), "Water", 1_000_000),
            (CellPos::new(4, 2, 4), "Water", 300_000),
            (CellPos::new(4, 3, 4), "Water", 500_000),
        ]);
        let sites = sites(&world);
        // (4, 2, 4) can't fall into the full Cell below, so it rests, and (4, 3, 4) falls onto it.
        // The full Cell has resting Water above it, and makes no site.
        assert_eq!(sites.len(), 1, "{sites:?}");
        let landing = sites[0];
        assert_eq!(
            (landing.kind, landing.cell),
            (SwirlKind::Landing, [4, 2, 4])
        );
        assert_near(landing.at, Vec3::new(4.5, 2.3, 4.5));
        assert_eq!(landing.strength, 0.5);
    }

    #[test]
    fn a_level_pool_and_a_lone_falling_cell_make_no_swirls() {
        let mut pool = Vec::new();
        for x in 3..7 {
            for z in 3..7 {
                pool.push((CellPos::new(x, 0, z), "Granite", 1_000));
                pool.push((CellPos::new(x, 1, z), "Water", 700_000));
            }
        }
        assert_eq!(sites(&world_with_mass(&pool)), []);

        let lone = world_with_mass(&[(CellPos::new(4, 5, 4), "Water", 500_000)]);
        assert_eq!(sites(&lone), []);
    }

    #[test]
    fn magma_sites_glow_and_take_magma_colour() {
        let world = world_with_mass(&[
            (CellPos::new(4, 4, 4), "Granite", 1_000),
            (CellPos::new(4, 5, 4), "Magma", 1_300_000),
            (CellPos::new(4, 5, 3), "Magma", 2_600_000),
            (CellPos::new(4, 6, 4), "Magma", 520_000),
        ]);
        let sites = sites(&world);
        // A lip toward the Falling Cell at (4, 5, 3), then the landing from (4, 6, 4).
        let kinds: Vec<_> = sites.iter().map(|site| site.kind).collect();
        assert_eq!(
            kinds,
            [SwirlKind::Lip { toward: [0, -1] }, SwirlKind::Landing]
        );
        for site in &sites {
            assert_eq!((site.color, site.glows), (MAGMA, true));
        }
        // 2,600,000 / 2,600,000, and 520,000 / 2,600,000.
        assert_eq!(sites[0].strength, 1.0);
        assert_eq!(sites[1].strength, 0.2);
        // Half full: 1,300,000 / 2,600,000.
        assert_near(sites[0].at, Vec3::new(4.5, 5.5, 4.0));

        // Molten Copper spilling over an edge glows too, in its own colour.
        let world = world_with_mass(&[
            (CellPos::new(4, 4, 4), "Granite", 1_000),
            (CellPos::new(4, 5, 4), "Molten Copper", 4_000_000),
            (CellPos::new(5, 5, 4), "Molten Copper", 800_000),
        ]);
        let spill = self::sites(&world);
        assert_eq!(spill.len(), 1, "{spill:?}");
        assert_eq!(spill[0].kind, SwirlKind::Lip { toward: [1, 0] });
        assert_eq!((spill[0].color, spill[0].glows), (MOLTEN_COPPER, true));
        // 800,000 / 8,000,000.
        assert_eq!(spill[0].strength, 0.1);
    }

    #[test]
    fn sites_of_a_cell_are_listed_lips_first_then_its_landing() {
        // Water at rest on Granite with Falling Water on three sides and above.
        let world = world_with_mass(&[
            (CellPos::new(4, 4, 4), "Granite", 1_000),
            (CellPos::new(4, 5, 4), "Water", 400_000),
            (CellPos::new(3, 5, 4), "Water", 100_000),
            (CellPos::new(5, 5, 4), "Water", 100_000),
            (CellPos::new(4, 5, 5), "Water", 100_000),
            (CellPos::new(4, 6, 4), "Water", 100_000),
        ]);
        let kinds: Vec<_> = sites(&world).iter().map(|site| site.kind).collect();
        assert_eq!(
            kinds,
            [
                SwirlKind::Lip { toward: [1, 0] },
                SwirlKind::Lip { toward: [-1, 0] },
                SwirlKind::Lip { toward: [0, 1] },
                SwirlKind::Landing,
            ]
        );
    }

    #[test]
    fn a_site_whose_falling_cell_is_across_the_border_belongs_to_the_resting_cells_chunk() {
        // The resting Cell is the last along x in Chunk 0, and Water falls beside it in Chunk 1.
        let world = world_with_mass(&[
            (CellPos::new(31, 4, 4), "Granite", 1_000),
            (CellPos::new(31, 5, 4), "Water", 600_000),
            (CellPos::new(32, 5, 4), "Water", 200_000),
        ]);
        let sites = sites(&world);
        assert_eq!(sites.len(), 1, "{sites:?}");
        assert_near(sites[0].at, Vec3::new(32.0, 5.6, 4.5));
        // From Chunk 1, the Falling Cell is its own, and the resting one isn't.
        let next = ChunkPos::new(1, 0, 0);
        let neighbourhood =
            ChunkNeighbourhood::gather(next, |pos| world.get(&pos).cloned()).expect("Chunk 1");
        let looks = FluidLooks::new(&elements(), FluidEffects::default());
        assert_eq!(swirl_sites(&neighbourhood, &looks), []);
    }

    /// A site in Chunk 0 at its Cell's centre.
    fn site_at(cell: [i32; 3], strength: f32) -> SwirlSite {
        SwirlSite {
            kind: SwirlKind::Landing,
            cell,
            at: Vec3::from_array(cell.map(|c| c as f32)) + 0.5,
            strength,
            color: WATER,
            glows: false,
        }
    }

    const ORIGIN: ChunkPos = ChunkPos::new(0, 0, 0);

    fn only(swirls: &Swirls) -> Swirl {
        assert_eq!(swirls.live.len(), 1);
        *swirls.live.values().next().unwrap()
    }

    #[test]
    fn a_new_site_fades_in_and_a_vanished_one_fades_out_over_0_3_s() {
        let mut swirls = Swirls::default();
        swirls.apply(ORIGIN, &[site_at([4, 1, 4], 0.5)]);
        assert_eq!(only(&swirls).alpha, 0.0);

        swirls.advance(0.15);
        // 0.15 / 0.3, within rounding.
        assert!((only(&swirls).alpha - 0.5).abs() < 1e-6);
        swirls.advance(0.15);
        assert_eq!(only(&swirls).alpha, 1.0);
        swirls.advance(1.0);
        assert_eq!(only(&swirls).alpha, 1.0);

        swirls.apply(ORIGIN, &[]);
        swirls.advance(0.15);
        assert!((only(&swirls).alpha - 0.5).abs() < 1e-6);
        swirls.advance(0.15);
        assert!(swirls.live.is_empty());
    }

    #[test]
    fn a_site_seen_again_keeps_its_phase() {
        let mut swirls = Swirls::default();
        swirls.apply(ORIGIN, &[site_at([4, 1, 4], 0.5)]);
        swirls.advance(0.15);
        let before = only(&swirls);

        let mut moved = site_at([4, 1, 4], 0.9);
        moved.at.y = 1.8;
        swirls.apply(ORIGIN, &[moved]);
        let after = only(&swirls);

        assert_eq!(
            (after.phase, after.mirrored, after.alpha, after.target),
            (before.phase, before.mirrored, before.alpha, 1.0)
        );
        assert_eq!(after.site, moved);
    }

    #[test]
    fn a_chunk_leaving_the_view_fades_its_swirls_out_and_leaves_others_be() {
        let mut swirls = Swirls::default();
        let next = ChunkPos::new(1, 0, 0);
        swirls.apply(ORIGIN, &[site_at([4, 1, 4], 0.5)]);
        swirls.apply(next, &[site_at([4, 1, 4], 0.5)]);
        swirls.advance(0.3);

        swirls.fade_out(ORIGIN);
        swirls.advance(0.3);

        assert_eq!(only(&swirls).chunk, next);
    }

    #[test]
    fn neighbouring_swirls_start_on_different_frames() {
        let mut swirls = Swirls::default();
        let sites: Vec<_> = (0..8).map(|x| site_at([x, 1, 4], 0.5)).collect();
        swirls.apply(ORIGIN, &sites);
        let mut phases: Vec<f32> = swirls.live.values().map(|swirl| swirl.phase).collect();
        assert!(phases.iter().all(|phase| (0.0..1.0).contains(phase)));
        phases.sort_by(f32::total_cmp);
        phases.dedup();
        assert_eq!(phases.len(), 8);
        let mirrored = swirls.live.values().filter(|swirl| swirl.mirrored).count();
        assert!((1..8).contains(&mirrored), "{mirrored} of 8 are mirrored");
    }

    #[test]
    fn only_the_256_nearest_swirls_are_drawn() {
        let mut swirls = Swirls::default();
        // 300 swirls, one per Chunk along x, each at x = 32 × i + 4.5.
        for i in 0..300 {
            swirls.apply(ChunkPos::new(i, 0, 0), &[site_at([4, 1, 4], 0.5)]);
        }
        swirls.advance(0.3);
        let origin = |chunk: ChunkPos| Vec3::new(chunk.x as f32 * 32.0, 0.0, 0.0);

        // From beyond the far end, the last 256 are nearest.
        let camera = Vec3::new(10_000.0, 0.0, 0.0);
        let drawn = swirls.nearest(camera, origin, MOST_DRAWN);

        assert_eq!(drawn.len(), 256);
        let mut chunks: Vec<i32> = drawn.iter().map(|(_, swirl)| swirl.chunk.x).collect();
        // Farthest first.
        assert!(chunks.is_sorted());
        chunks.sort();
        assert_eq!(chunks, (44..300).collect::<Vec<_>>());
        let (at, swirl) = drawn[0];
        assert_eq!(swirl.chunk.x, 44);
        assert_eq!(at, Vec3::new(44.0 * 32.0 + 4.5, 1.5, 4.5));
    }

    #[test]
    fn a_swirl_is_a_quad_facing_the_camera_sized_and_faded_by_strength() {
        let mut swirls = Swirls::default();
        swirls.apply(ORIGIN, &[site_at([4, 1, 4], 0.5)]);
        swirls.advance(0.15);
        let mut swirl = only(&swirls);
        swirl.phase = 0.0;
        swirl.mirrored = false;
        // A camera looking along −z.
        let facing = Facing {
            right: Vec3::X,
            up: Vec3::Y,
            back: Vec3::Z,
        };
        let mut geometry = ChunkGeometry::default();
        // 0.25 s at 12 frames a second: frame 3.
        push_swirl(
            &mut geometry,
            Vec3::new(1.0, 2.0, 3.0),
            &swirl,
            facing,
            0.25,
        );

        let triangles = triangles_of(&geometry);
        assert_eq!(triangles.len(), 2);
        assert!(
            triangles
                .iter()
                .all(|triangle| triangle.winding == [0.0, 0.0, 1.0])
        );
        // 0.5 + 0.7 × 0.5 = 0.85 m across, about (1, 2, 3).
        let expected = [
            [0.575, 1.575, 3.0],
            [1.425, 1.575, 3.0],
            [1.425, 2.425, 3.0],
            [0.575, 2.425, 3.0],
        ];
        for (actual, expected) in geometry.positions.iter().zip(expected) {
            assert_near(Vec3::from_array(*actual), Vec3::from_array(expected));
        }
        assert_eq!(
            geometry.uvs,
            [[0.375, 1.0], [0.5, 1.0], [0.5, 0.0], [0.375, 0.0]]
        );
        for [r, g, b, a] in &geometry.colors {
            assert_eq!([*r, *g, *b], [0.15, 0.35, 0.8]);
            // Half faded in, at 0.35 + 0.65 × 0.5 = 0.675.
            assert!((a - 0.3375).abs() < 1e-6, "{a}");
        }

        // Mirrored, and half a loop on: frame 3 + 8 × 0.5 = 7, the last, flipped across u.
        swirl.mirrored = true;
        swirl.phase = 0.5;
        let mut geometry = ChunkGeometry::default();
        push_swirl(&mut geometry, Vec3::ZERO, &swirl, facing, 0.25);
        assert_eq!(
            geometry.uvs,
            [[1.0, 1.0], [0.875, 1.0], [0.875, 0.0], [1.0, 0.0]]
        );
    }

    #[test]
    fn swirls_faded_all_the_way_out_are_not_drawn() {
        let mut swirls = Swirls::default();
        swirls.apply(ORIGIN, &[site_at([4, 1, 4], 0.5)]);
        assert_eq!(
            swirls.nearest(Vec3::ZERO, |_| Vec3::ZERO, MOST_DRAWN).len(),
            0
        );
        swirls.advance(0.1);
        assert_eq!(
            swirls.nearest(Vec3::ZERO, |_| Vec3::ZERO, MOST_DRAWN).len(),
            1
        );
    }

    #[test]
    fn a_swirl_mesh_drawn_again_after_drawing_nothing_takes_up_its_material_again() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<FluidEffects>()
            .init_resource::<Swirls>()
            .init_resource::<WorldView>()
            .insert_resource(SimFocus(CellPos::new(0, 0, 0)))
            .init_resource::<Assets<Mesh>>()
            .add_systems(Update, draw_swirls);
        app.world_mut()
            .spawn((Camera3d::default(), GlobalTransform::default()));
        let mesh = app
            .world_mut()
            .resource_mut::<Assets<Mesh>>()
            .reserve_handle();
        let drawing = app
            .world_mut()
            .spawn((
                SwirlMesh { glows: false, mesh },
                MeshMaterial3d::<StandardMaterial>::default(),
            ))
            .id();
        let mut swirls = app.world_mut().resource_mut::<Swirls>();
        swirls.apply(ORIGIN, &[site_at([4, 1, 4], 0.5)]);
        swirls.advance(FADE_SECONDS);
        let drawn = |app: &App| app.world().entity(drawing).contains::<Mesh3d>();
        let material_set = |app: &App| {
            app.world()
                .entity(drawing)
                .get_ref::<MeshMaterial3d<StandardMaterial>>()
                .expect("the swirl mesh keeps its material")
                .last_changed()
        };

        app.update();
        assert!(drawn(&app));
        let first = material_set(&app);

        app.world_mut().resource_mut::<FluidEffects>().swirls = false;
        app.update();
        assert!(!drawn(&app));

        // Bevy forgets the material of an entity whose `Mesh3d` goes, and only takes it up again
        // when the material itself changes: the swirls would come back unseen.
        app.world_mut().resource_mut::<FluidEffects>().swirls = true;
        app.update();
        assert!(drawn(&app));
        assert!(
            material_set(&app).is_newer_than(first, app.world().read_change_tick()),
            "the material is set again with the mesh"
        );
    }
}
