//! Every gas drawn as a soft, billowing cloud (step 50).
//!
//! Each Chunk within reach of the camera that holds a visible gas gets a volume: a 32 m box with
//! a 3D texture of its gas, one texel per Cell plus one Cell around it ([`cloud_texels`]), built
//! off the main thread whenever the Chunk or a neighbour changes. Its [`CloudMaterial`] marches
//! the camera's ray through the box (`assets/shaders/clouds.wesl`), sampling the texture smoothly
//! between Cells and breaking it up with slowly churning noise, and stops at the scene, which it
//! reads from the depth prepass. The box draws its back faces and is never depth-tested, so it
//! works from inside too.
//!
//! The gas of the eye Cell ([`EyeFluid`]) is never drawn: step 52 turns it into view fog. When it
//! changes, every volume is rebuilt without it. Clouds reach [`FluidEffects::cloud_distance`] from
//! the camera and fade over the last [`CLOUD_FADE_M`] of it. They dim with the camera's daylight
//! ([`SkyLight`]), and an Overlay hides them ([`NormalLook`]).
//!
//! On a Planet whose x and z wrap, each volume is kept by its Chunk's canonical address and drawn
//! at the copy nearest the focus, as Chunk meshes are ([`drawn_at`]).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::NotShadowCaster;
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, CompareFunction, Extent3d, Face, RenderPipelineDescriptor,
    SpecializedMeshPipelineError, TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;
use bevy::tasks::futures::check_ready;
use bevy::tasks::{AsyncComputeTaskPool, Task};
use sim::{CHUNK_SIZE, Cell, CellPos, ChunkPos, ElementId, ElementTable, Phase};

use super::eye::{EyeFluid, track_eye_fluid};
use super::mesher::{ChunkNeighbourhood, neighbours};
use super::scene::SkyLight;
use super::{FluidEffects, drawn_at, take_nearest};
use crate::overlay::NormalLook;
use crate::session::{Session, SessionSystems};
use crate::sim_bridge::{Elements, SimFocus};
use crate::world::{WorldView, opacity_at};

/// The edge of a cloud texture: one Chunk and one Cell around it, so neighbouring volumes blend
/// across their borders.
pub const CLOUD_TEXELS: usize = CHUNK_SIZE + 2; // 34

/// How far before [`FluidEffects::cloud_distance`] clouds start to fade, in metres.
pub const CLOUD_FADE_M: f32 = 16.0;

/// How many Chunks may start building their cloud each frame, nearest the focus first.
const BUILDS_PER_FRAME: usize = 8;

/// How far the camera's daylight must move before every volume takes it up: each change uploads
/// every volume's material again.
const LIGHT_STEP: f32 = 0.02;

const SHADER: &str = "shaders/clouds.wesl";

/// How a gas is drawn as cloud.
#[derive(Clone, Copy, Debug, PartialEq)]
struct CloudLook {
    /// Linear RGB, 0–255.
    rgb: [u8; 3],
    /// Its opacity per metre at two atmospheres (`sim::Element::tint`).
    tint: f32,
    /// One atmosphere: Density × 1 m³, in grams.
    atmosphere_grams: u32,
}

/// How each gas is drawn as cloud, by [`ElementId::index`]: `None` for every Element that isn't a
/// gas with a tint, which is never drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct CloudLooks(Vec<Option<CloudLook>>);

impl CloudLooks {
    pub fn new(elements: &ElementTable) -> Self {
        let looks = elements
            .iter()
            .map(|(_, element)| {
                (element.phase == Phase::Gas && element.tint > 0.0).then(|| CloudLook {
                    rgb: element.color.map(unit_to_byte),
                    tint: element.tint,
                    atmosphere_grams: element.full_cell_grams(),
                })
            })
            .collect();
        Self(looks)
    }

    /// The texel `cell` is drawn as: its gas's colour, and the cube root of its opacity per
    /// metre. `None` for a Cell that isn't drawn: anything but a gas with a tint, and the
    /// `hidden` gas.
    fn texel(&self, cell: Cell, hidden: Option<ElementId>) -> Option<[u8; 4]> {
        if Some(cell.element) == hidden {
            return None;
        }
        let look = self.0.get(usize::from(cell.element.index())).copied().flatten()?;
        let opacity = opacity_at(cell.mass_grams, look.tint, look.atmosphere_grams);
        let alpha = unit_to_byte(opacity.cbrt());
        let [r, g, b] = look.rgb;
        (alpha > 0).then_some([r, g, b, alpha])
    }
}

/// `value`, from 0 to 1, as a byte from 0 to 255.
fn unit_to_byte(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Where texel `(i, j, k)` starts in a cloud texture's bytes.
fn texel_index(i: usize, j: usize, k: usize) -> usize {
    ((k * CLOUD_TEXELS + j) * CLOUD_TEXELS + i) * 4
}

/// The Chunk's visible gas as RGBA8 texels, x fastest, then y, then z: texel (i, j, k) is the
/// Cell at (i − 1, j − 1, k − 1) from the Chunk's origin. RGB is the gas's linear colour, and A
/// is the cube root of `gas_opacity`, so faint gases keep precision. `None` if the Chunk holds
/// no visible gas.
///
/// Vacuum, solids, liquids, a gas with tint 0, the `hidden` gas, and Cells in an unloaded
/// neighbour are transparent (A = 0). A transparent texel takes the mean RGB of its visible face
/// neighbours, if it has any, so that filtering between the two doesn't darken a cloud's edge.
pub fn cloud_texels(
    neighbourhood: &ChunkNeighbourhood,
    looks: &CloudLooks,
    hidden: Option<ElementId>,
) -> Option<Vec<u8>> {
    // Most Chunks hold no visible gas. Only the Chunk's own Cells count: one whose only visible
    // gas lies across its border is drawn by that neighbour's volume.
    if !neighbourhood
        .cells()
        .iter()
        .any(|&cell| looks.texel(cell, hidden).is_some())
    {
        return None;
    }
    let mut texels = vec![0; CLOUD_TEXELS.pow(3) * 4];
    let offset = |texel: usize| texel as i32 - 1;
    for k in 0..CLOUD_TEXELS {
        for j in 0..CLOUD_TEXELS {
            for i in 0..CLOUD_TEXELS {
                let cell = neighbourhood.cell([offset(i), offset(j), offset(k)]);
                if let Some(texel) = cell.and_then(|cell| looks.texel(cell, hidden)) {
                    let at = texel_index(i, j, k);
                    texels[at..at + 4].copy_from_slice(&texel);
                }
            }
        }
    }
    dilate_colours(&mut texels);
    Some(texels)
}

/// Gives each transparent texel the mean colour of its visible face neighbours. Only visible
/// texels are read, and only transparent ones written, so the order doesn't matter.
fn dilate_colours(texels: &mut [u8]) {
    const LAST: usize = CLOUD_TEXELS - 1;
    for k in 0..CLOUD_TEXELS {
        for j in 0..CLOUD_TEXELS {
            for i in 0..CLOUD_TEXELS {
                let at = texel_index(i, j, k);
                if texels[at + 3] > 0 {
                    continue;
                }
                let neighbours = [
                    (i > 0).then(|| texel_index(i - 1, j, k)),
                    (i < LAST).then(|| texel_index(i + 1, j, k)),
                    (j > 0).then(|| texel_index(i, j - 1, k)),
                    (j < LAST).then(|| texel_index(i, j + 1, k)),
                    (k > 0).then(|| texel_index(i, j, k - 1)),
                    (k < LAST).then(|| texel_index(i, j, k + 1)),
                ];
                let (mut sum, mut count) = ([0u32; 3], 0u32);
                for next in neighbours.into_iter().flatten() {
                    if texels[next + 3] > 0 {
                        for (total, &channel) in sum.iter_mut().zip(&texels[next..next + 3]) {
                            *total += u32::from(channel);
                        }
                        count += 1;
                    }
                }
                if count == 0 {
                    continue;
                }
                for (channel, total) in texels[at..at + 3].iter_mut().zip(sum) {
                    // A mean of bytes, rounded, is a byte.
                    *channel = ((total + count / 2) / count) as u8;
                }
            }
        }
    }
}

/// Whether the Chunk at `pos` lies within `distance` of `camera`: whether the nearest point of
/// its box is.
pub fn in_reach(camera: Vec3, pos: ChunkPos, distance: f32) -> bool {
    let origin = pos.origin();
    let min = IVec3::new(origin.x, origin.y, origin.z).as_vec3();
    let max = min + Vec3::splat(CHUNK_SIZE as f32);
    camera.clamp(min, max).distance(camera) <= distance
}

/// Every Chunk within `distance` of `camera` that `in_view` holds, by its canonical address in a
/// world reaching as far as `bounds` say.
fn chunks_in_reach(
    camera: Vec3,
    distance: f32,
    bounds: sim::Bounds,
    in_view: impl Fn(ChunkPos) -> bool,
) -> HashSet<ChunkPos> {
    let chunk_at = |at: Vec3| {
        let cell = at.floor().as_ivec3();
        ChunkPos::of(CellPos::new(cell.x, cell.y, cell.z))
    };
    let (low, high) = (chunk_at(camera - distance), chunk_at(camera + distance));
    let mut reach = HashSet::new();
    for x in low.x..=high.x {
        for y in low.y..=high.y {
            for z in low.z..=high.z {
                let pos = ChunkPos::new(x, y, z);
                if in_reach(camera, pos, distance) {
                    let pos = bounds.canonical_chunk(pos);
                    if in_view(pos) {
                        reach.insert(pos);
                    }
                }
            }
        }
    }
    reach
}

/// A cloud texture as an image: linear between texels, and clamped at the edges.
fn cloud_image(texels: Vec<u8>) -> Image {
    let size = CLOUD_TEXELS as u32;
    let mut image = Image::new(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: size,
        },
        TextureDimension::D3,
        texels,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

/// Draws one Chunk's gas as cloud: a box over the Chunk that marches the camera's ray through
/// `density`.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct CloudMaterial {
    /// The Chunk's [`cloud_texels`].
    #[texture(0, dimension = "3d")]
    #[sampler(1)]
    pub density: Handle<Image>,
    /// x: light, 0–1; y: draw distance, m; z: fade, m (16); w: unused.
    #[uniform(2)]
    pub params: Vec4,
}

impl Material for CloudMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // Draw the box's back faces, so it works from inside, and never depth-test them: the
        // shader stops each ray at the scene depth itself.
        descriptor.primitive.cull_mode = Some(Face::Front);
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            depth.depth_compare = Some(CompareFunction::Always);
            depth.depth_write_enabled = Some(false);
        }
        Ok(())
    }
}

/// The entity drawing the cloud of the Chunk at `pos`, by its canonical address.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CloudVolume {
    pub pos: ChunkPos,
}

/// Draws every gas but the eye Cell's as cloud, near the camera, while a World is open. Needs the
/// session, the sim bridge and the player's camera.
pub struct CloudPlugin;

impl Plugin for CloudPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<CloudMaterial>::default())
            .init_resource::<EyeFluid>()
            .init_resource::<SkyLight>()
            .add_systems(
                OnEnter(Session::Open),
                set_up_clouds.in_set(SessionSystems::Build),
            )
            // Building under way is dropped, which cancels it. The entities go by
            // `DespawnOnExit`.
            .add_systems(
                OnExit(Session::Open),
                |mut commands: Commands, mut eye: ResMut<EyeFluid>| {
                    commands.remove_resource::<CloudVolumes>();
                    eye.set_if_neq(EyeFluid::default());
                },
            )
            .add_systems(
                Update,
                (
                    track_eye_fluid.after(crate::player::PlayerSystems),
                    use_cloud_looks.run_if(resource_exists_and_changed::<Elements>),
                    follow_reach,
                    start_building,
                    finish_building,
                    follow_focus.run_if(resource_exists_and_changed::<SimFocus>),
                    set_cloud_params,
                )
                    .chain()
                    .run_if(in_state(Session::Open)),
            );
    }
}

/// What is drawn of each Chunk's gas, and what is being built.
#[derive(Resource)]
struct CloudVolumes {
    /// The box every volume draws: one Chunk across, centred on its origin.
    mesh: Handle<Mesh>,
    looks: Arc<CloudLooks>,
    /// The gas left out of every volume: the eye Cell's.
    hidden: Option<ElementId>,
    /// The Chunks within reach and in the view, by canonical address, as of this frame.
    reach: HashSet<ChunkPos>,
    /// Chunks within reach whose clouds are out of date and not yet being rebuilt.
    stale: HashSet<ChunkPos>,
    /// Building under way. Dropping a task cancels it.
    tasks: HashMap<ChunkPos, Task<Option<Vec<u8>>>>,
    /// The entity drawing each Chunk's cloud, and its material. A Chunk without visible gas has
    /// none.
    entities: HashMap<ChunkPos, (Entity, Handle<CloudMaterial>)>,
    /// What every volume's material holds as [`CloudMaterial::params`].
    params: Vec4,
}

impl CloudVolumes {
    /// Stops drawing and building the cloud of the Chunk at `pos`.
    fn stop_drawing(&mut self, pos: ChunkPos, commands: &mut Commands) {
        self.stale.remove(&pos);
        self.tasks.remove(&pos);
        if let Some((entity, _)) = self.entities.remove(&pos) {
            commands.entity(entity).despawn();
        }
    }

    /// Rebuilds every cloud within reach, dropping the building under way.
    fn rebuild_all(&mut self) {
        self.tasks.clear();
        self.stale.extend(self.reach.iter().copied());
    }
}

fn set_up_clouds(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    (elements, effects, sky): (Res<Elements>, Res<FluidEffects>, Res<SkyLight>),
) {
    let size = CHUNK_SIZE as f32;
    commands.insert_resource(CloudVolumes {
        mesh: meshes.add(Cuboid::new(size, size, size)),
        looks: Arc::new(CloudLooks::new(&elements)),
        hidden: None,
        reach: HashSet::new(),
        stale: HashSet::new(),
        tasks: HashMap::new(),
        entities: HashMap::new(),
        params: cloud_params(sky.0, effects.cloud_distance),
    });
}

/// [`CloudMaterial::params`] for a camera whose daylight is `light`, drawing clouds out to
/// `distance`.
fn cloud_params(light: f32, distance: f32) -> Vec4 {
    Vec4::new(light, distance, CLOUD_FADE_M, 0.0)
}

/// Takes up a changed Element table: every cloud within reach is rebuilt in its colours.
fn use_cloud_looks(elements: Res<Elements>, mut volumes: ResMut<CloudVolumes>) {
    let looks = CloudLooks::new(&elements);
    if *volumes.looks != looks {
        volumes.looks = Arc::new(looks);
        volumes.rebuild_all();
    }
}

/// Follows the Chunks within reach of the camera. Stops drawing those that left reach or the
/// view, and marks stale those that came into reach, and every one within reach that changed or
/// has a neighbour that changed, since its texture holds a Cell of each neighbour around it. When
/// the eye Cell's gas changes, every cloud within reach is rebuilt without it. While clouds are
/// off, nothing is drawn or built.
fn follow_reach(
    mut commands: Commands,
    camera: Single<&GlobalTransform, With<Camera3d>>,
    (view, effects, eye): (Res<WorldView>, Res<FluidEffects>, Res<EyeFluid>),
    mut volumes: ResMut<CloudVolumes>,
) {
    let volumes = &mut *volumes;
    if !effects.clouds {
        for pos in volumes.entities.keys().copied().collect::<Vec<_>>() {
            volumes.stop_drawing(pos, &mut commands);
        }
        volumes.reach.clear();
        volumes.stale.clear();
        volumes.tasks.clear();
        return;
    }
    let reach = chunks_in_reach(
        camera.translation(),
        effects.cloud_distance,
        view.bounds(),
        |pos| view.chunk(pos).is_some(),
    );
    for &pos in volumes.reach.difference(&reach) {
        volumes.stale.remove(&pos);
        volumes.tasks.remove(&pos);
        if let Some((entity, _)) = volumes.entities.remove(&pos) {
            commands.entity(entity).despawn();
        }
    }
    volumes
        .stale
        .extend(reach.difference(&volumes.reach).copied());
    volumes.reach = reach;
    let hidden = eye.element();
    if hidden != volumes.hidden {
        volumes.hidden = hidden;
        volumes.rebuild_all();
    }
    for &pos in view.changed() {
        for pos in std::iter::once(pos).chain(neighbours(pos)) {
            let pos = view.bounds().canonical_chunk(pos);
            if volumes.reach.contains(&pos) {
                volumes.stale.insert(pos);
            }
        }
    }
}

/// Starts building the stale clouds nearest the focus on the async compute pool, up to
/// [`BUILDS_PER_FRAME`].
fn start_building(view: Res<WorldView>, focus: Res<SimFocus>, mut volumes: ResMut<CloudVolumes>) {
    let pool = AsyncComputeTaskPool::get();
    let volumes = &mut *volumes;
    for pos in take_nearest(&mut volumes.stale, focus.0, view.bounds(), BUILDS_PER_FRAME) {
        // The view finds neighbours across a seam by any of their addresses.
        let Some(neighbourhood) = ChunkNeighbourhood::gather(pos, |pos| view.chunk(pos).cloned())
        else {
            continue;
        };
        let looks = Arc::clone(&volumes.looks);
        let hidden = volumes.hidden;
        let task = pool.spawn(async move { cloud_texels(&neighbourhood, &looks, hidden) });
        // This cancels any building of the Chunk's cloud already under way, which is out of date.
        volumes.tasks.insert(pos, task);
    }
}

/// Draws each cloud whose building has finished, at its copy nearest the focus: a Chunk with
/// visible gas gets a volume, or its volume a new texture, and one without stops being drawn.
fn finish_building(
    mut commands: Commands,
    mut volumes: ResMut<CloudVolumes>,
    (mut images, mut materials): (ResMut<Assets<Image>>, ResMut<Assets<CloudMaterial>>),
    (view, focus): (Res<WorldView>, Res<SimFocus>),
) {
    let CloudVolumes {
        mesh,
        tasks,
        entities,
        params,
        ..
    } = &mut *volumes;
    tasks.retain(|&pos, task| {
        let Some(texels) = check_ready(task) else {
            return true;
        };
        match (texels, entities.get(&pos)) {
            (Some(texels), Some((_, material))) => {
                // A new texture, rather than one changed in place, so the material takes it up.
                if let Some(mut material) = materials.get_mut(material) {
                    material.density = images.add(cloud_image(texels));
                }
            }
            (Some(texels), None) => {
                let material = materials.add(CloudMaterial {
                    density: images.add(cloud_image(texels)),
                    params: *params,
                });
                let entity = commands
                    .spawn((
                        CloudVolume { pos },
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(material.clone()),
                        Transform::from_translation(volume_centre(&view, pos, &focus)),
                        NotShadowCaster,
                        NormalLook,
                        DespawnOnExit(Session::Open),
                    ))
                    .id();
                entities.insert(pos, (entity, material));
            }
            (None, Some(&(entity, _))) => {
                commands.entity(entity).despawn();
                entities.remove(&pos);
            }
            (None, None) => {}
        }
        false
    });
}

/// Where the volume of the Chunk at `pos` is centred while the focus is at `focus`.
fn volume_centre(view: &WorldView, pos: ChunkPos, focus: &SimFocus) -> Vec3 {
    drawn_at(view.bounds(), pos, focus.0) + Vec3::splat(CHUNK_SIZE as f32 * 0.5)
}

/// On a Planet, as the focus moves, draws each volume at its copy nearest the focus again, as
/// Chunk meshes are.
fn follow_focus(
    view: Res<WorldView>,
    focus: Res<SimFocus>,
    mut volumes: Query<(&CloudVolume, &mut Transform)>,
) {
    if !view.bounds().is_wrapped() {
        return;
    }
    for (volume, mut transform) in &mut volumes {
        let at = volume_centre(&view, volume.pos, &focus);
        if transform.translation != at {
            transform.translation = at;
        }
    }
}

/// Passes the camera's daylight and the draw distance to every volume, only when the light has
/// moved by more than [`LIGHT_STEP`] or the distance has changed, so that materials aren't
/// uploaded again every frame.
fn set_cloud_params(
    sky: Res<SkyLight>,
    effects: Res<FluidEffects>,
    mut volumes: ResMut<CloudVolumes>,
    mut materials: ResMut<Assets<CloudMaterial>>,
) {
    let params = cloud_params(sky.0, effects.cloud_distance);
    let old = volumes.params;
    if (params.x - old.x).abs() <= LIGHT_STEP && params.y == old.y {
        return;
    }
    volumes.params = params;
    for (_, material) in volumes.entities.values() {
        if let Some(mut material) = materials.get_mut(material) {
            material.params = params;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::test_support::{elements, origin_neighbourhood, world_with_mass};

    /// The four bytes of texel `(i, j, k)`.
    fn texel(texels: &[u8], [i, j, k]: [usize; 3]) -> [u8; 4] {
        let at = texel_index(i, j, k);
        texels[at..at + 4].try_into().unwrap()
    }

    fn id(name: &str) -> ElementId {
        elements().id_of(name).expect("a test Element")
    }

    #[test]
    fn a_chunk_without_visible_gas_has_no_cloud() {
        let looks = CloudLooks::new(&elements());
        let world = world_with_mass(&[
            (CellPos::new(3, 4, 5), "Granite", 2_700_000),
            (CellPos::new(4, 4, 5), "Water", 1_000_000),
        ]);
        assert_eq!(cloud_texels(&origin_neighbourhood(&world), &looks, None), None);

        // Its only gas is the eye Cell's.
        let world = world_with_mass(&[
            (CellPos::new(3, 4, 5), "Oxygen", 1_430),
            (CellPos::new(4, 4, 5), "Granite", 2_700_000),
        ]);
        let chunk = origin_neighbourhood(&world);
        assert!(cloud_texels(&chunk, &looks, None).is_some());
        assert_eq!(cloud_texels(&chunk, &looks, Some(id("Oxygen"))), None);

        // Its only visible gas lies across its border, in the padding.
        let world = world_with_mass(&[(CellPos::new(32, 4, 5), "Steam", 600)]);
        assert_eq!(cloud_texels(&origin_neighbourhood(&world), &looks, None), None);
    }

    #[test]
    fn a_steam_texel_holds_its_colour_and_the_cube_root_of_its_opacity() {
        let looks = CloudLooks::new(&elements());
        let world = world_with_mass(&[(CellPos::new(3, 4, 5), "Steam", 600)]);

        let texels = cloud_texels(&origin_neighbourhood(&world), &looks, None).unwrap();

        assert_eq!(texels.len(), 34 * 34 * 34 * 4);
        let [r, g, b, a] = texel(&texels, [4, 5, 6]);
        // 0.95 × 255 = 242.25.
        assert_eq!([r, g, b], [242; 3]);
        // One atmosphere: 0.25 × √0.5 ≈ 0.1768, and ∛0.1768 ≈ 0.5613; × 255 ≈ 143.1. Within 1
        // for the f32 roots.
        assert!(a.abs_diff(143) <= 1, "{a}");
    }

    #[test]
    fn hidden_and_solid_cells_are_transparent_and_take_a_neighbours_colour() {
        let looks = CloudLooks::new(&elements());
        let world = world_with_mass(&[
            (CellPos::new(3, 4, 5), "Steam", 600),
            (CellPos::new(4, 4, 5), "Oxygen", 1_430),
            (CellPos::new(20, 20, 20), "Granite", 2_700_000),
        ]);

        let texels =
            cloud_texels(&origin_neighbourhood(&world), &looks, Some(id("Oxygen"))).unwrap();

        // The hidden Oxygen beside the Steam takes its colour, but stays transparent.
        assert_eq!(texel(&texels, [5, 5, 6]), [242, 242, 242, 0]);
        // Granite with no visible neighbour.
        assert_eq!(texel(&texels, [21, 21, 21]), [0; 4]);
        // Vacuum two Cells from the Steam.
        assert_eq!(texel(&texels, [4, 5, 8]), [0; 4]);
    }

    #[test]
    fn the_padding_holds_the_neighbour_chunks_cells() {
        let looks = CloudLooks::new(&elements());
        let world = world_with_mass(&[
            (CellPos::new(3, 4, 5), "Steam", 600),
            (CellPos::new(32, 4, 5), "Steam", 600),
            (CellPos::new(-1, 4, 5), "Steam", 600),
        ]);
        // The −x neighbour holds Steam beside the border, but isn't loaded.
        let origin = ChunkPos::new(0, 0, 0);
        let unloaded = ChunkPos::new(-1, 0, 0);
        let chunk = ChunkNeighbourhood::gather(origin, |pos| {
            (pos != unloaded).then(|| world.get(&pos).cloned()).flatten()
        })
        .unwrap();

        let texels = cloud_texels(&chunk, &looks, None).unwrap();

        // (32, 4, 5) is the +x neighbour's first Cell: texel (33, 5, 6).
        let [_, _, _, a] = texel(&texels, [33, 5, 6]);
        assert!(a.abs_diff(143) <= 1, "{a}");
        // The −x padding is transparent throughout.
        for k in 0..CLOUD_TEXELS {
            for j in 0..CLOUD_TEXELS {
                assert_eq!(texel(&texels, [0, j, k])[3], 0, "texel (0, {j}, {k})");
            }
        }
        // With it loaded, its Steam fills texel (0, 5, 6).
        let loaded = ChunkNeighbourhood::gather(origin, |pos| world.get(&pos).cloned()).unwrap();
        let texels = cloud_texels(&loaded, &looks, None).unwrap();
        assert!(texel(&texels, [0, 5, 6])[3] > 0);
    }

    #[test]
    fn only_chunks_within_reach_get_a_volume() {
        let camera = Vec3::splat(16.0);
        // Chunk 2's box starts at x = 64: its nearest point is 64 − 16 = 48 m away.
        assert!(in_reach(camera, ChunkPos::new(2, 0, 0), 64.0));
        // Chunk 3's starts at 96: 80 m away.
        assert!(!in_reach(camera, ChunkPos::new(3, 0, 0), 64.0));
        // The camera's own Chunk is 0 m away.
        assert!(in_reach(camera, ChunkPos::new(0, 0, 0), 16.0));
        // Below: Chunk (0, −2, 0) reaches up to y = −32, 48 m below.
        assert!(in_reach(camera, ChunkPos::new(0, -2, 0), 64.0));
        assert!(!in_reach(camera, ChunkPos::new(0, -2, 0), 32.0));
    }
}
