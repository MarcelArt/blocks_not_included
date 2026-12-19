//! Drawing the world: every Chunk in [`WorldView`] has its solid Cells drawn as textured
//! cubes, its resting liquids as filled volumes and its Falling liquids as rain, remeshed off the
//! main thread whenever they change. A Chunk where a solid Cell was placed, dug or fell is
//! remeshed at once instead, so it is drawn in the frame the player starts or stops colliding
//! with it. Swirls churn where liquid spills over an edge and where it lands ([`swirls`]). Gases
//! near the camera are drawn as clouds ([`clouds`]), and the view is fogged in the fluid the eyes
//! are in ([`view_fog`]). [`ScenePlugin`] adds the sky and the sun.
//!
//! All of it lasts as long as the World: closing it despawns every Chunk's meshes and drops the
//! meshing under way, so none of it is drawn in the next World.
//!
//! On a Planet whose x and z wrap, each Chunk is meshed once, by its canonical address, with its
//! neighbours across a seam found by theirs, and drawn at its copy nearest the focus
//! ([`drawn_at`]): as the player crosses a seam, the Chunks ahead are drawn on past it, and those
//! behind follow them round, so the world stays whole about the player.

mod clouds;
mod eye;
mod fluids;
mod liquid_material;
mod mesher;
mod rain;
mod reach;
mod scene;
mod swirls;
mod view_fog;
#[cfg(test)]
pub(crate) mod test_support;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy::camera::primitives::{Aabb, MeshAabb};
use bevy::camera::visibility::NoAutoAabb;
use bevy::ecs::schedule::ScheduleConfigs;
use bevy::ecs::system::ScheduleSystem;
use bevy::math::Vec3A;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::tasks::futures::check_ready;
use bevy::tasks::{AsyncComputeTaskPool, ComputeTaskPool, Task};
use sim::{Bounds, CellPos, ChunkPos, ElementId, ElementTable, Phase};

use crate::session::{Session, SessionSystems};
use crate::sim_bridge::{Elements, SimFocus, SimReport, distance_squared};
use crate::world::WorldView;
use fluids::{FluidLooks, mesh_fluids};
use liquid_material::{LiquidMaterial, LiquidSurface};
use mesher::neighbours;
pub(crate) use mesher::{ChunkGeometry, ChunkNeighbourhood, Faces, face_neighbours, mesh_greedy};
use mesher::{SolidColors, mesh_solids};
use rain::{RainMaterial, RainStreaks, WIDEST_STREAK_M};
use reach::{Around, Reach, reach};
pub use clouds::{CloudPlugin, CloudVolume};
pub use eye::{EyeFluid, eye_fluid};
pub use scene::{ScenePlugin, SkyLight};
use swirls::{SwirlSite, Swirls, draw_swirls, fade_swirls, set_up_swirls, swirl_sites};
pub(crate) use view_fog::distance_fog;
use view_fog::ViewFogPlugin;

/// How many Chunks may start meshing each frame. Render distance fills in about 6 s, at some 200
/// Chunks a second, and each arrival also sends its loaded neighbours back to be remeshed: on
/// this laptop meshing kept up with loading at 144 frames per second, when that was up to six of
/// them. At 60 it would need about 13 a frame. Below that, meshing lags behind loading until
/// loading ends.
const MESHING_STARTS_PER_FRAME: usize = 16;

/// How many Chunks whose solid Cells changed may be meshed each frame, at once, before the frame
/// goes on. A Cell placed or dug where eight Chunks meet changes all eight. Each takes about
/// 2.5 ms on one thread of the compute pool; any more wait for the next frame.
const SOLID_CHANGES_PER_FRAME: usize = 8;

/// Draws the solid and liquid Cells of every Chunk in [`WorldView`], and the gases near the
/// camera as clouds ([`CloudPlugin`]), and keeps them up to date, while a World is open. Needs the
/// session, the sim bridge and the player's camera.
pub struct ChunkMeshPlugin;

/// Which fluid effects are drawn, for A/B checks from the console. All on by default.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct FluidEffects {
    /// Whether liquid surfaces glide from one Tick's height to the next, rather than jump.
    pub glide: bool,
    /// Whether Falling liquid is drawn as rain, rather than as boxes like liquid at rest.
    pub rain: bool,
    /// Whether resting liquid surfaces meet at shared corner heights.
    pub slopes: bool,
    /// Whether swirls churn where liquid spills over an edge and where it lands.
    pub swirls: bool,
    /// Whether gases are drawn as clouds.
    pub clouds: bool,
    /// How far from the camera clouds are drawn, in metres: from 16 to 192. They fade over the
    /// last [`clouds::CLOUD_FADE_M`].
    pub cloud_distance: f32,
    /// Whether the view fogs in the fluid the eyes are in ([`view_fog`]).
    pub fog: bool,
}

impl FluidEffects {
    /// Every effect on, and clouds drawn out to 64 m.
    pub const DEFAULT: Self = Self {
        glide: true,
        rain: true,
        slopes: true,
        swirls: true,
        clouds: true,
        cloud_distance: 64.0,
        fog: true,
    };
}

impl Default for FluidEffects {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// The haze of the Oxygen Atmosphere: Oxygen's tint from step 53 to step 54, at which its view
/// fog outdoors is a light haze rather than a fog bank.
const OXYGEN_HAZE: f32 = 0.001;

/// How the World's Atmosphere is drawn. Its gas is never drawn as cloud. Seen from inside it,
/// it is a haze, in place of the view fog its tint would give.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct AtmosphereLook {
    /// The name of the Atmosphere's gas. `None`, or a name the Element table lacks, draws
    /// every gas as cloud, as before step 55.
    pub gas: Option<String>,
    /// The view fog's opacity per metre at two atmospheres while the eyes are in the
    /// Atmosphere's gas, by the same rule as `Element::tint`.
    pub haze: f32,
}

impl Default for AtmosphereLook {
    /// Every World so far has an Oxygen Atmosphere ([`worldgen::ATMOSPHERE_GAS`]). The
    /// multi-planetary step will insert each Planet's own.
    fn default() -> Self {
        Self {
            gas: Some(worldgen::ATMOSPHERE_GAS.into()),
            haze: OXYGEN_HAZE,
        }
    }
}

impl AtmosphereLook {
    /// The Atmosphere's gas in `elements`: `None` without an Atmosphere, or when the table lacks
    /// its gas. Resolved each time it is needed, so a hot-reloaded table or a changed
    /// `AtmosphereLook` is always taken up.
    fn gas_id(&self, elements: &ElementTable) -> Option<ElementId> {
        self.gas.as_deref().and_then(|gas| elements.id_of(gas))
    }
}

/// How brightly molten liquids glow, at their surface and as rain. Every one glows Magma's
/// orange: a `StandardMaterial`'s emissive isn't per vertex.
const MAGMA_EMISSIVE: LinearRgba = LinearRgba::rgb(4.0, 0.65, 0.025);

impl Plugin for ChunkMeshPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            MaterialPlugin::<LiquidMaterial>::default(),
            MaterialPlugin::<RainMaterial>::default(),
            CloudPlugin,
            ViewFogPlugin,
        ))
        .init_resource::<FluidEffects>()
        .init_resource::<AtmosphereLook>()
            .add_systems(
                OnEnter(Session::Open),
                (set_up_chunk_meshes, set_up_swirls).in_set(SessionSystems::Build),
            )
            // Meshing under way is dropped, which cancels it. The entities go by `DespawnOnExit`.
            .add_systems(OnExit(Session::Open), |mut commands: Commands| {
                commands.remove_resource::<ChunkMeshes>();
                commands.remove_resource::<Swirls>();
            })
            .add_systems(
                Update,
                (
                    use_element_colors.run_if(resource_exists_and_changed::<Elements>),
                    use_fluid_effects.run_if(resource_changed::<FluidEffects>),
                    chunk_meshing(),
                    follow_focus_round_the_planet.run_if(resource_exists_and_changed::<SimFocus>),
                    fade_swirls,
                    draw_swirls,
                )
                    .chain()
                    .run_if(in_state(Session::Open)),
            );
    }
}

/// Keeps each Chunk's meshes up to date with the view, in order.
fn chunk_meshing() -> ScheduleConfigs<ScheduleSystem> {
    (
        follow_world_view,
        mesh_solid_changes,
        start_meshing,
        finish_meshing,
    )
        .chain()
}

/// Where the Chunk at `pos` is drawn while the focus is at `focus`: the origin of its copy nearest
/// the focus's Chunk ([`Bounds::nearest`]), in a world reaching as far as `bounds` say. Without a
/// wrap, that is just its origin.
pub(crate) fn drawn_at(bounds: Bounds, pos: ChunkPos, focus: CellPos) -> Vec3 {
    let origin = bounds.nearest(pos, ChunkPos::of(focus)).origin();
    IVec3::new(origin.x, origin.y, origin.z).as_vec3()
}

/// Which of a Chunk's meshes an entity draws. Each has a material of its own: one shared by
/// every Chunk for Solid, Rain and Magma Rain, and one for each Chunk for Liquid and Magma, whose
/// surfaces glide on that Chunk's clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChunkLayer {
    /// Opaque, textured cubes.
    Solid,
    /// Translucent volumes, whose tops show how full each Cell is.
    Liquid,
    /// Opaque molten rock and metal, every liquid that glows, with a textured emissive surface.
    Magma,
    /// Translucent streaks down Falling liquid, every liquid that doesn't glow.
    Rain,
    /// Glowing streaks down Falling molten rock and metal.
    MagmaRain,
}

impl ChunkLayer {
    const ALL: [ChunkLayer; 5] = [
        ChunkLayer::Solid,
        ChunkLayer::Liquid,
        ChunkLayer::Magma,
        ChunkLayer::Rain,
        ChunkLayer::MagmaRain,
    ];

    fn index(self) -> usize {
        self as usize
    }
}

/// The entity drawing one layer of the Chunk at `pos`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChunkMesh {
    pub pos: ChunkPos,
    pub layer: ChunkLayer,
}

/// A Chunk's new meshes, by [`ChunkLayer`]: `None` for a layer with nothing to draw.
type LayerMeshes = [Option<Mesh>; ChunkLayer::ALL.len()];

/// What meshing a Chunk makes: its meshes, where the lights of its glowing liquids go, relative
/// to its origin, and its swirls' sites.
type Meshed = (LayerMeshes, Vec<Vec3>, Vec<SwirlSite>);

/// What is drawn of each Chunk, and what is being meshed.
#[derive(Resource)]
struct ChunkMeshes {
    /// The Solid layer's material, shared by every Chunk: white, so the vertex colours show.
    solid: Handle<StandardMaterial>,
    /// What each Chunk's own Liquid and Magma materials are made from: white too.
    liquid: StandardMaterial,
    magma: StandardMaterial,
    /// The Rain and Magma Rain layers' materials, shared by every Chunk.
    rain: Handle<RainMaterial>,
    magma_rain: Handle<RainMaterial>,
    colors: Arc<SolidColors>,
    looks: Arc<FluidLooks>,
    /// Each Element's Phase, by [`ElementId::index`], which says which Chunks a change reaches.
    phases: Vec<Phase>,
    /// Chunks in the view whose meshes are out of date because a Cell they draw or read became
    /// solid or stopped being solid: a Cell placed, dug, or fallen. They are meshed at once,
    /// ahead of [`stale`](Self::stale), so what is drawn keeps up with what the player collides
    /// with.
    solid_changes: HashSet<ChunkPos>,
    /// Chunks in the view whose meshes are out of date and not yet being remade.
    stale: HashSet<ChunkPos>,
    /// Meshing under way. Dropping a task cancels it.
    tasks: HashMap<ChunkPos, Task<Meshed>>,
    /// Meshing finished this frame, still to be drawn.
    ready: Vec<(ChunkPos, Meshed)>,
    /// The entities drawing each Chunk, by [`ChunkLayer`]. A layer with nothing to draw has none.
    entities: HashMap<ChunkPos, [Option<Entity>; ChunkLayer::ALL.len()]>,
}

fn set_up_chunk_meshes(
    mut commands: Commands,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut rain_materials: ResMut<Assets<RainMaterial>>,
    assets: Res<AssetServer>,
    (elements, effects): (Res<Elements>, Res<FluidEffects>),
) {
    let atlas = |path: &'static str| {
        assets
            .load_builder()
            .with_settings(|settings: &mut bevy::image::ImageLoaderSettings| {
                use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
                settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                    address_mode_u: ImageAddressMode::Repeat,
                    ..ImageSamplerDescriptor::nearest()
                });
            })
            .load(path)
    };
    let solid = StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(atlas("textures/solids.png")),
        // Rock and soil: matte, with no highlights.
        perceptual_roughness: 1.0,
        reflectance: 0.1,
        ..default()
    };
    // Liquid faces show from both sides, so a surface stays visible from beneath it.
    // Translucent faces don't write depth, so overlapping ones all show.
    let liquid = StandardMaterial {
        base_color_texture: Some(atlas("textures/liquids.png")),
        base_color: Color::WHITE,
        alpha_mode: AlphaMode::Blend,
        // A smooth surface that catches the sun.
        perceptual_roughness: 0.2,
        reflectance: 0.3,
        double_sided: true,
        cull_mode: None,
        ..default()
    };
    let magma = StandardMaterial {
        base_color_texture: liquid.base_color_texture.clone(),
        emissive_texture: liquid.base_color_texture.clone(),
        emissive: MAGMA_EMISSIVE,
        double_sided: true,
        cull_mode: None,
        ..default()
    };
    // Rain's four density bands sit side by side, and each repeats from top to bottom.
    let streaks: Handle<Image> = assets
        .load_builder()
        .with_settings(|settings: &mut bevy::image::ImageLoaderSettings| {
            use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
            settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: ImageAddressMode::ClampToEdge,
                address_mode_v: ImageAddressMode::Repeat,
                ..ImageSamplerDescriptor::nearest()
            });
        })
        .load("textures/rain.png");
    // Water's rain is lit like its surface, so it dims at night with everything else. Molten
    // rock's and metal's glows like their surfaces.
    let rain = StandardMaterial {
        base_color_texture: Some(streaks.clone()),
        ..liquid.clone()
    };
    let magma_rain = StandardMaterial {
        base_color_texture: Some(streaks.clone()),
        emissive_texture: Some(streaks),
        alpha_mode: AlphaMode::Blend,
        ..magma.clone()
    };
    let mut rain_material = |base: StandardMaterial| {
        rain_materials.add(RainMaterial {
            base,
            extension: RainStreaks::default(),
        })
    };
    commands.insert_resource(ChunkMeshes::new(
        [materials.add(solid)],
        [liquid, magma],
        [rain_material(rain), rain_material(magma_rain)],
        &elements,
        *effects,
    ));
}

impl ChunkMeshes {
    /// Nothing drawn yet, with the Solid layer's material, what the Liquid and Magma layers'
    /// are made from, and the Rain and Magma Rain layers'.
    fn new(
        [solid]: [Handle<StandardMaterial>; 1],
        [liquid, magma]: [StandardMaterial; 2],
        [rain, magma_rain]: [Handle<RainMaterial>; 2],
        elements: &ElementTable,
        effects: FluidEffects,
    ) -> Self {
        Self {
            solid,
            liquid,
            magma,
            rain,
            magma_rain,
            colors: Arc::new(SolidColors::new(elements)),
            looks: Arc::new(FluidLooks::new(elements, effects)),
            phases: phases(elements),
            solid_changes: HashSet::new(),
            stale: HashSet::new(),
            tasks: HashMap::new(),
            ready: Vec::new(),
            entities: HashMap::new(),
        }
    }
}

/// Each Element's Phase in `elements`, by [`ElementId::index`].
fn phases(elements: &ElementTable) -> Vec<Phase> {
    elements.iter().map(|(_, element)| element.phase).collect()
}

/// Takes up a changed Element table: every Chunk is remeshed in its colours.
fn use_element_colors(
    elements: Res<Elements>,
    effects: Res<FluidEffects>,
    view: Res<WorldView>,
    mut meshes: ResMut<ChunkMeshes>,
) {
    meshes.colors = Arc::new(SolidColors::new(&elements));
    meshes.looks = Arc::new(FluidLooks::new(&elements, *effects));
    meshes.phases = phases(&elements);
    meshes.stale.extend(view.chunks().map(|(pos, _)| pos));
}

/// Remeshes every Chunk when rain or slopes changes how liquid is drawn.
fn use_fluid_effects(
    elements: Res<Elements>,
    effects: Res<FluidEffects>,
    view: Res<WorldView>,
    mut meshes: ResMut<ChunkMeshes>,
) {
    if meshes.looks.matches_geometry(effects.as_ref()) {
        return;
    }
    meshes.looks = Arc::new(FluidLooks::new(&elements, *effects));
    meshes.tasks.clear();
    meshes.stale.extend(view.chunks().map(|(pos, _)| pos));
}

/// Stops drawing Chunks that left the view this frame, and fades out their swirls. Marks out of
/// date every Chunk in the view that a change this frame reaches ([`reach`]): a Chunk whose drawn
/// Cells changed, and each neighbour that reads one along their border, since the faces along a
/// Chunk's border depend on its face neighbours, and the shading of their corners on its edge and
/// corner neighbours too. Those reached by a solid Cell changing are meshed at once
/// ([`mesh_solid_changes`]), and the rest when their turn comes. A Chunk that entered the view
/// marks itself and every neighbour, and one that left every neighbour. On a Planet, a neighbour
/// across a seam is marked by its canonical address.
fn follow_world_view(
    mut commands: Commands,
    view: Res<WorldView>,
    mut meshes: ResMut<ChunkMeshes>,
    mut swirls: ResMut<Swirls>,
) {
    let meshes = &mut *meshes;
    for pos in view.removed() {
        swirls.fade_out(*pos);
        meshes.solid_changes.remove(pos);
        meshes.stale.remove(pos);
        meshes.tasks.remove(pos);
        for entity in meshes.entities.remove(pos).into_iter().flatten().flatten() {
            commands.entity(entity).despawn();
        }
    }
    let in_view = |pos: ChunkPos| {
        let pos = view.bounds().canonical_chunk(pos);
        view.chunk(pos).is_some().then_some(pos)
    };
    for &pos in view.changed() {
        let reach = match (view.frame_start(pos), view.chunk(pos)) {
            (Some(before), Some(now)) => reach(before, now, &meshes.phases),
            _ => Reach {
                drawn: Around::ALL,
                solid: Around::default(),
            },
        };
        for pos in reach.solid.chunks(pos).filter_map(in_view) {
            meshes.solid_changes.insert(pos);
        }
        for pos in reach.drawn.chunks(pos).filter_map(in_view) {
            if !meshes.solid_changes.contains(&pos) {
                meshes.stale.insert(pos);
            }
        }
    }
    for &pos in view.removed() {
        meshes
            .stale
            .extend(neighbours(pos).into_iter().filter_map(in_view));
    }
}

/// The Chunk at `pos` and its neighbours as the view holds them now, and as it held them a Tick
/// ago, for meshing. `None` if the Chunk isn't in the view.
fn neighbourhoods(
    view: &WorldView,
    pos: ChunkPos,
) -> Option<(ChunkNeighbourhood, ChunkNeighbourhood)> {
    // The view finds neighbours across a seam by any of their addresses. Each Chunk in the view
    // has a previous snapshot, if only the one it has now.
    Some((
        ChunkNeighbourhood::gather(pos, |pos| view.chunk(pos).cloned())?,
        ChunkNeighbourhood::gather(pos, |pos| view.previous_chunk(pos).cloned())?,
    ))
}

/// Meshes the Chunk `now` holds, with its liquid surfaces gliding from the heights they had
/// `before`.
fn mesh_chunk(
    now: &ChunkNeighbourhood,
    before: &ChunkNeighbourhood,
    colors: &SolidColors,
    looks: &FluidLooks,
) -> Meshed {
    let solid = mesh_solids(now, colors);
    let fluids = mesh_fluids(now, before, looks);
    let lights = magma_lights(&fluids.magma);
    let sites = swirl_sites(now, looks);
    let layers = [
        solid,
        fluids.liquid,
        fluids.magma,
        fluids.rain,
        fluids.magma_rain,
    ]
    .map(|geometry| (!geometry.is_empty()).then(|| geometry.into_mesh()));
    (layers, lights, sites)
}

/// Meshes the Chunks whose solid Cells changed nearest the focus, up to
/// [`SOLID_CHANGES_PER_FRAME`], at once, on the compute pool, ahead of every stale Chunk: a Cell
/// placed or dug is drawn in the frame the player starts colliding with it, or stops. Meshing of
/// them that was under way is out of date, and is cancelled.
///
/// Meshing on the async compute pool is no good for them: it is first come, first served, and
/// the Chunks that liquids keep changing hold it busy for a fifth of a second at a time.
fn mesh_solid_changes(view: Res<WorldView>, focus: Res<SimFocus>, mut meshes: ResMut<ChunkMeshes>) {
    let nearest = take_nearest(
        &mut meshes.solid_changes,
        focus.0,
        view.bounds(),
        SOLID_CHANGES_PER_FRAME,
    );
    if nearest.is_empty() {
        return;
    }
    let (colors, looks) = (&meshes.colors, &meshes.looks);
    let meshed = ComputeTaskPool::get().scope(|scope| {
        for pos in nearest {
            let Some((now, before)) = neighbourhoods(&view, pos) else {
                continue;
            };
            let (colors, looks) = (Arc::clone(colors), Arc::clone(looks));
            scope.spawn(async move { (pos, mesh_chunk(&now, &before, &colors, &looks)) });
        }
    });
    for (pos, _) in &meshed {
        meshes.stale.remove(pos);
        meshes.tasks.remove(pos);
    }
    meshes.ready.extend(meshed);
}

/// Starts meshing the stale Chunks nearest the focus on the async compute pool, up to
/// [`MESHING_STARTS_PER_FRAME`].
fn start_meshing(view: Res<WorldView>, focus: Res<SimFocus>, mut meshes: ResMut<ChunkMeshes>) {
    let pool = AsyncComputeTaskPool::get();
    let nearest = take_nearest(
        &mut meshes.stale,
        focus.0,
        view.bounds(),
        MESHING_STARTS_PER_FRAME,
    );
    for pos in nearest {
        let Some((now, before)) = neighbourhoods(&view, pos) else {
            continue;
        };
        let colors = Arc::clone(&meshes.colors);
        let looks = Arc::clone(&meshes.looks);
        let task = pool.spawn(async move { mesh_chunk(&now, &before, &colors, &looks) });
        // This cancels any meshing of the Chunk already under way, which is out of date.
        meshes.tasks.insert(pos, task);
    }
}

/// Place one light on an exposed face per eight-cell region. Sampling actual faces keeps
/// the source beside molten rock or metal even when the region contains two disconnected pools.
fn magma_lights(magma: &ChunkGeometry) -> Vec<Vec3> {
    let mut regions = HashSet::new();
    let mut lights = Vec::new();
    // The triangles of each face start at the same vertex, the centre for a top fan or a
    // corner for a quad.
    let (triangles, _) = magma.indices.as_chunks::<3>();
    for face in triangles.chunk_by(|a, b| a[0] == b[0]) {
        let first = face[0][0] as usize;
        let normal = Vec3::from(magma.normals[first]);
        let point = Vec3::from(magma.positions[first]);
        let center = if face.len() == 4 {
            point
        } else {
            (point + Vec3::from(magma.positions[face[0][2] as usize])) * 0.5
        };
        let region = ((center - normal * 0.001) / 8.0).floor().as_ivec3();
        if regions.insert(region) {
            lights.push(center + normal * 0.25);
        }
    }
    lights
}

/// Takes up to `count` Chunks out of `stale`: those nearest the Chunk of `focus`, by the copy of
/// each nearest it, in a world reaching as far as `bounds` say.
pub(crate) fn take_nearest(
    stale: &mut HashSet<ChunkPos>,
    focus: CellPos,
    bounds: Bounds,
    count: usize,
) -> Vec<ChunkPos> {
    if stale.len() <= count {
        return stale.drain().collect();
    }
    let centre = ChunkPos::of(focus);
    let mut nearest: Vec<ChunkPos> = stale.iter().copied().collect();
    nearest.select_nth_unstable_by_key(count, |&pos| {
        distance_squared(bounds.nearest(pos, centre), centre)
    });
    nearest.truncate(count);
    for pos in &nearest {
        stale.remove(pos);
    }
    nearest
}

/// How long a new mesh takes to glide to its surfaces' new heights: one Tick at the simulation's
/// `target_rate` in Ticks per second, kept between 0.05 s and 1 s; 0, no glide, while gliding is
/// off.
fn glide_seconds(glide: bool, target_rate: f64) -> f32 {
    if glide {
        (1.0 / target_rate).clamp(0.05, 1.0) as f32
    } else {
        0.0
    }
}

/// A glide starting now, as the liquid and cloud shaders read it: x, the time on their clock
/// (`globals.time`, which is `Time::elapsed_secs_wrapped`); y, [`glide_seconds`]; z and w unused.
/// Liquid surfaces glide from one Tick's height to the next over it, and clouds from one Tick's
/// density to the next.
fn glide_from_now(time: &Time, report: &SimReport, effects: &FluidEffects) -> Vec4 {
    Vec4::new(
        time.elapsed_secs_wrapped(),
        glide_seconds(effects.glide, report.target_rate),
        0.0,
        0.0,
    )
}

/// Draws each Chunk whose meshing has finished, at once or on the async compute pool, at its copy
/// nearest the focus: each layer with
/// faces gets a new mesh, and each without stops being drawn. Each new liquid mesh starts to
/// glide from the heights its surfaces had a Tick ago, and the Chunk's swirls take up its new
/// sites.
fn finish_meshing(
    mut commands: Commands,
    mut meshes: ResMut<ChunkMeshes>,
    (mut mesh_assets, mut liquid_materials): (ResMut<Assets<Mesh>>, ResMut<Assets<LiquidMaterial>>),
    gliding: Query<&MeshMaterial3d<LiquidMaterial>>,
    (view, focus): (Res<WorldView>, Res<SimFocus>),
    (time, report, effects): (Res<Time>, Res<SimReport>, Res<FluidEffects>),
    mut swirls: ResMut<Swirls>,
) {
    // The glide starts as the mesh is put in place: the shader reads the same clock.
    let glide = glide_from_now(&time, &report, &effects);
    let ChunkMeshes {
        solid,
        liquid,
        magma,
        rain,
        magma_rain,
        tasks,
        ready,
        entities,
        ..
    } = &mut *meshes;
    let mut finished = std::mem::take(ready);
    tasks.retain(|&pos, task| match check_ready(task) {
        Some(meshed) => {
            finished.push((pos, meshed));
            false
        }
        None => true,
    });
    for (pos, (layer_meshes, lights, sites)) in finished {
        swirls.apply(pos, &sites);
        let drawn = entities.entry(pos).or_default();
        for (layer, mesh) in ChunkLayer::ALL.into_iter().zip(layer_meshes) {
            let entity = &mut drawn[layer.index()];
            // The shader widens each streak beyond the line the mesh holds, so rain's bounds are
            // worked out here, while the mesh still has its positions.
            let bounds = match (layer, &mesh) {
                (ChunkLayer::Rain | ChunkLayer::MagmaRain, Some(mesh)) => rain_bounds(mesh),
                _ => None,
            };
            match (mesh, *entity) {
                (Some(mesh), Some(entity)) => {
                    let mut drawing = commands.entity(entity);
                    drawing.insert(Mesh3d(mesh_assets.add(mesh)));
                    if let Some(bounds) = bounds {
                        drawing.insert(bounds);
                    }
                    if let Ok(material) = gliding.get(entity)
                        && let Some(mut material) = liquid_materials.get_mut(&material.0)
                    {
                        material.extension.glide = glide;
                    }
                }
                (Some(mesh), None) => {
                    let mut spawned = commands.spawn((
                        ChunkMesh { pos, layer },
                        DespawnOnExit(Session::Open),
                        Mesh3d(mesh_assets.add(mesh)),
                        Transform::from_translation(drawn_at(view.bounds(), pos, focus.0)),
                    ));
                    if let Some(bounds) = bounds {
                        spawned.insert((bounds, NoAutoAabb));
                    }
                    let own_material = |base: &StandardMaterial| LiquidMaterial {
                        base: base.clone(),
                        extension: LiquidSurface { glide },
                    };
                    // Light passes through the translucent liquids and rain.
                    match layer {
                        ChunkLayer::Solid => {
                            spawned.insert(MeshMaterial3d(solid.clone()));
                        }
                        ChunkLayer::Liquid => {
                            let material = liquid_materials.add(own_material(liquid));
                            spawned.insert((MeshMaterial3d(material), NotShadowCaster));
                        }
                        ChunkLayer::Magma => {
                            let material = liquid_materials.add(own_material(magma));
                            spawned.insert(MeshMaterial3d(material));
                        }
                        ChunkLayer::Rain => {
                            spawned.insert((MeshMaterial3d(rain.clone()), NotShadowCaster));
                        }
                        ChunkLayer::MagmaRain => {
                            spawned.insert((MeshMaterial3d(magma_rain.clone()), NotShadowCaster));
                        }
                    }
                    *entity = Some(spawned.id());
                }
                (None, Some(old)) => {
                    commands.entity(old).despawn();
                    *entity = None;
                }
                (None, None) => {}
            }
        }
        if let Some(magma) = drawn[ChunkLayer::Magma.index()] {
            let mut surface = commands.entity(magma);
            surface.despawn_children();
            for offset in lights {
                surface.with_child((
                    PointLight {
                        color: Color::srgb(1.0, 0.48, 0.12),
                        intensity: 50_000.0,
                        range: 9.0,
                        ..default()
                    },
                    Transform::from_translation(offset),
                ));
            }
        }
        if drawn.iter().all(Option::is_none) {
            entities.remove(&pos);
        }
    }
}

/// The bounds of a rain mesh as drawn: its streaks' axes, and half the widest streak on either
/// side along x and z, however the streaks turn to face the camera. `None` for a mesh without
/// positions.
fn rain_bounds(mesh: &Mesh) -> Option<Aabb> {
    let mut bounds = mesh.get_aabb()?;
    let half = WIDEST_STREAK_M * 0.5;
    bounds.half_extents += Vec3A::new(half, 0.0, half);
    Some(bounds)
}

/// On a Planet, as the focus moves, draws each Chunk at its copy nearest the focus again.
///
/// Only Chunks about half the Planet away move to another copy. Render distance is narrower than
/// that, so the Chunks in view never jump: only one just left behind, still drawn for the few
/// frames until it leaves the view, may be drawn on the far side meanwhile.
fn follow_focus_round_the_planet(
    view: Res<WorldView>,
    focus: Res<SimFocus>,
    mut meshes: Query<(&ChunkMesh, &mut Transform)>,
) {
    if !view.bounds().is_wrapped() {
        return;
    }
    for (mesh, mut transform) in &mut meshes {
        let at = drawn_at(view.bounds(), mesh.pos, focus.0);
        if transform.translation != at {
            transform.translation = at;
        }
    }
}

#[cfg(test)]
mod tests {
    use sim::Bounds;

    use bevy::asset::AssetPlugin;

    use super::test_support::{elements, shaded_quads, world};
    use super::*;

    /// The prototype Planet's size: 16 Chunks of 32 Cells, 512 Cells around along x and z.
    const PLANET: Bounds = Bounds::wrapped(16, 16);

    /// An app running nothing but the Chunk meshing, over `view`, with the focus at the origin.
    /// Each frame's changes are cleared once it ends, as the sim bridge clears them as the next
    /// begins.
    fn meshing_app(view: WorldView) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<LiquidMaterial>()
            .insert_resource(view)
            .insert_resource(SimFocus(CellPos::new(0, 0, 0)))
            .init_resource::<SimReport>()
            .init_resource::<FluidEffects>()
            .insert_resource(Swirls::default())
            .insert_resource(ChunkMeshes::new(
                [Handle::default()],
                [StandardMaterial::default(), StandardMaterial::default()],
                [Handle::default(), Handle::default()],
                &elements(),
                FluidEffects::DEFAULT,
            ))
            .add_systems(Update, chunk_meshing())
            .add_systems(Last, |mut view: ResMut<WorldView>| view.clear_changes());
        app
    }

    /// How many vertices the Solid mesh of the Chunk at `pos` has: `None` if none is drawn.
    fn solid_vertices(app: &mut App, pos: ChunkPos) -> Option<usize> {
        let world = app.world_mut();
        let handle = world
            .query::<(&ChunkMesh, &Mesh3d)>()
            .iter(world)
            .find(|(mesh, _)| mesh.pos == pos && mesh.layer == ChunkLayer::Solid)
            .map(|(_, mesh)| mesh.0.clone())?;
        let meshes = world.resource::<Assets<Mesh>>();
        Some(meshes.get(&handle)?.count_vertices())
    }

    /// Keeps every thread of the async compute pool busy, as other Chunks' meshing does while a
    /// World is played, until what this returns is dropped.
    fn jam_async_compute_pool() -> impl Drop {
        let pool = AsyncComputeTaskPool::get();
        let (release, held) = crossbeam_channel::unbounded::<()>();
        let (started, waiting) = crossbeam_channel::unbounded();
        for _ in 0..pool.thread_num() {
            let (held, started) = (held.clone(), started.clone());
            pool.spawn(async move {
                let _ = started.send(());
                // Blocks this thread until `release` is dropped.
                let _ = held.recv();
            })
            .detach();
        }
        for _ in 0..pool.thread_num() {
            waiting
                .recv_timeout(std::time::Duration::from_secs(10))
                .expect("every thread of the pool takes a task");
        }
        release
    }

    #[test]
    fn a_dug_solid_cell_stops_being_drawn_in_the_frame_its_chunk_arrives() {
        // Two Cells of Granite apart in Chunk 0.
        let pos = ChunkPos::new(0, 0, 0);
        let mut view = WorldView::new(Bounds::INFINITE);
        let (kept, dug) = (CellPos::new(5, 5, 5), CellPos::new(20, 5, 5));
        for (pos, cells) in world(&[(kept, "Granite"), (dug, "Granite")]) {
            view.insert(pos, cells);
        }
        let mut app = meshing_app(view);
        // Its first meshing goes through the async compute pool: wait for it.
        let started = std::time::Instant::now();
        let both = loop {
            app.update();
            if let Some(vertices) = solid_vertices(&mut app, pos) {
                break vertices;
            }
            assert!(started.elapsed().as_secs() < 10, "Chunk 0 is never drawn");
            std::thread::sleep(std::time::Duration::from_millis(1));
        };

        // While the pool is busy, one of them is dug, and the Chunk arrives without it.
        let jam = jam_async_compute_pool();
        let one = world(&[(kept, "Granite")]).remove(&pos).unwrap();
        app.world_mut().resource_mut::<WorldView>().insert(pos, one);
        app.update();
        let drawn = solid_vertices(&mut app, pos);
        drop(jam);

        // One Cell's faces, where there were two Cells' that touched nowhere.
        assert_eq!(drawn, Some(both / 2));
    }

    #[test]
    fn a_chunk_beside_a_seam_is_meshed_against_its_neighbour_across_it() {
        // Granite at (0, 4, 7), the first Cell along x, and at (511, 4, 7), the last: neighbours
        // across the X seam, in Chunks 0 and 15.
        let mut view = WorldView::new(PLANET);
        let cells = [
            (CellPos::new(0, 4, 7), "Granite"),
            (CellPos::new(511, 4, 7), "Granite"),
        ];
        for (pos, cells) in world(&cells) {
            view.insert(pos, cells);
        }
        // Chunk 0's −x neighbour, Chunk −1, is found by its canonical address, 15.
        let chunk =
            ChunkNeighbourhood::gather(ChunkPos::new(0, 0, 0), |pos| view.chunk(pos).cloned())
                .expect("Chunk 0 is in the view");
        let solids = mesh_solids(&chunk, &SolidColors::new(&elements()));
        let normals: Vec<[f32; 3]> = shaded_quads(&solids)
            .into_iter()
            .map(|quad| quad.normal)
            .collect();
        // Five faces show; the one facing −x, against the Granite across the seam, doesn't.
        assert_eq!(normals.len(), 5, "{normals:?}");
        assert!(!normals.contains(&[-1.0, 0.0, 0.0]), "{normals:?}");

        // In a world without end, Chunk −1 is a Chunk of its own, which isn't in the view, so
        // the face shows.
        let mut endless = WorldView::new(Bounds::INFINITE);
        for (pos, cells) in world(&cells) {
            endless.insert(pos, cells);
        }
        let chunk =
            ChunkNeighbourhood::gather(ChunkPos::new(0, 0, 0), |pos| endless.chunk(pos).cloned())
                .expect("Chunk 0 is in the view");
        let solids = mesh_solids(&chunk, &SolidColors::new(&elements()));
        assert_eq!(shaded_quads(&solids).len(), 6);
    }

    #[test]
    fn each_chunk_is_drawn_at_its_copy_nearest_the_focus() {
        let near_corner = CellPos::new(5, 0, 5);
        // Chunk 15 lies just behind the X seam: drawn from x = −32, one Chunk before Chunk 0.
        assert_eq!(
            drawn_at(PLANET, ChunkPos::new(15, -1, 0), near_corner),
            Vec3::new(-32.0, -32.0, 0.0)
        );
        assert_eq!(
            drawn_at(PLANET, ChunkPos::new(15, 0, 15), near_corner),
            Vec3::new(-32.0, 0.0, -32.0)
        );
        // A lap along x, 512 + 5, Chunk 0 is drawn a lap along too, and Chunk 15 just before it.
        let lap = CellPos::new(517, 0, 5);
        assert_eq!(
            drawn_at(PLANET, ChunkPos::new(0, 0, 0), lap),
            Vec3::new(512.0, 0.0, 0.0)
        );
        assert_eq!(
            drawn_at(PLANET, ChunkPos::new(15, 0, 0), lap),
            Vec3::new(480.0, 0.0, 0.0)
        );
        // Without end, every Chunk is drawn at its own origin.
        assert_eq!(
            drawn_at(Bounds::INFINITE, ChunkPos::new(15, 0, 0), near_corner),
            Vec3::new(480.0, 0.0, 0.0)
        );
    }

    #[test]
    fn a_surface_glides_over_one_tick_at_the_target_rate() {
        // 5 Ticks per second, the default: 1 / 5 = 0.2 s.
        assert_eq!(glide_seconds(true, 5.0), 0.2);
        // `rate 1`: over 1 s.
        assert_eq!(glide_seconds(true, 1.0), 1.0);
        // A Tick of 10 s glides over no more than 1 s, and one of 0.01 s over no less than 0.05.
        assert_eq!(glide_seconds(true, 0.1), 1.0);
        assert_eq!(glide_seconds(true, 100.0), 0.05);
        assert_eq!(glide_seconds(false, 5.0), 0.0);
    }

    #[test]
    fn rain_bounds_hold_the_widest_streak_turned_any_way() {
        let mut geometry = ChunkGeometry::default();
        rain::push_rain(&mut geometry, [4, 5, 4], 1.0, [1.0; 4]);
        let axes: Vec<[f32; 3]> = geometry.positions.clone();

        let bounds = rain_bounds(&geometry.into_mesh()).expect("rain has positions");

        // Every streak reaches half its width, at most 0.45 m, from its axis across, and spans
        // its Cell from y = 5 to 6.
        let (min, max) = (bounds.min(), bounds.max());
        for [x, _, z] in axes {
            assert!(min.x <= x - 0.45 && max.x >= x + 0.45, "{bounds:?}");
            assert!(min.z <= z - 0.45 && max.z >= z + 0.45, "{bounds:?}");
        }
        assert_eq!((min.y, max.y), (5.0, 6.0));
    }

    #[test]
    fn the_stale_chunks_nearest_the_focus_go_first_counting_across_a_seam() {
        // From near the corner, Chunk 15 is one Chunk away across the X seam, and Chunk 3 three.
        let mut stale: HashSet<ChunkPos> = [ChunkPos::new(3, 0, 0), ChunkPos::new(15, 0, 0)]
            .into_iter()
            .collect();
        let nearest = take_nearest(&mut stale, CellPos::new(5, 0, 5), PLANET, 1);
        assert_eq!(nearest, [ChunkPos::new(15, 0, 0)]);
        assert_eq!(stale.len(), 1);
    }

    #[test]
    fn the_atmosphere_is_whose_gas_the_table_knows_how_to_find() {
        let elements = crate::render::test_support::elements();
        let oxygen = elements.id_of("Oxygen");
        // The default is the generated worlds' Atmosphere, with Oxygen's haze.
        let default = AtmosphereLook::default();
        assert_eq!(
            default,
            AtmosphereLook {
                gas: Some(worldgen::ATMOSPHERE_GAS.into()),
                haze: 0.001,
            }
        );
        assert_eq!(default.gas_id(&elements), oxygen);
        // A gas the table lacks is no Atmosphere, and neither is none at all: every gas is drawn.
        let unfound = AtmosphereLook {
            gas: Some("Carbon Dioxide".into()),
            haze: 0.001,
        };
        assert_eq!(unfound.gas_id(&elements), None);
        assert_eq!(default.gas_id(&ElementTable::new()), None);
        let none = AtmosphereLook {
            gas: None,
            haze: 0.001,
        };
        assert_eq!(none.gas_id(&elements), None);
    }
}
