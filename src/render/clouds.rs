//! Every gas but the Atmosphere's is drawn as a soft, billowing cloud (step 50).
//!
//! Each Chunk within reach of the camera that holds a visible gas gets a volume: a 32 m box with
//! a 3D texture of its gas, one texel per Cell plus one Cell around it ([`cloud_texels`]), built
//! off the main thread whenever the Chunk or a neighbour changes. Its [`CloudMaterial`] marches
//! the camera's ray through the box (`assets/shaders/clouds.wesl`), sampling the texture smoothly
//! between Cells and breaking it up with slowly churning noise, and stops at the scene, which it
//! reads from the depth prepass. The box draws its back faces and is never depth-tested, so it
//! works from inside too.
//!
//! Gas is seen to move (step 51, ADR 0007). Each volume holds its Chunk's texture from a Tick ago
//! as well as now, and its density blends from one to the other over a Tick's real time, with the
//! same glide as liquid surfaces ([`super::glide_from_now`]); `glide 0` turns the blend off. A
//! volume lasts while either snapshot holds visible gas, so the last of a Chunk's gas fades out
//! before its volume goes. And a third texture holds which way the gas drifts ([`drift_texels`]),
//! from fuller Cells toward emptier ones, which carries the billows along.
//!
//! A faint cloud, one whose gas is at most [`FAINT_OPACITY`] opaque per metre now and a Tick ago
//! (step 54), would hide at most about a tenth of what lies behind it, so its billows can't be
//! seen. It is marched in long steps without billows or drift ([`march_for`]). With the shipped
//! table only traces are faint: at most about 7 g of Oxygen in a Cell, or 1 g of Carbon Dioxide.
//!
//! Two gases are never drawn. The gas of the eye Cell ([`EyeFluid`]) is view fog instead (step
//! 52), and when it changes every volume is rebuilt without it. The Atmosphere's gas
//! ([`AtmosphereLook`]) is nobody's cloud, whoever's eyes look at it (step 55): it fills every
//! volume within reach, and seen from inside it is a haze ([`super::view_fog`]), with a strength
//! of the Atmosphere's own rather than its tint. Drawing it cost far over the frame budget
//! whenever the eyes were in another gas, for a cloud too faint to see. On a Planet whose
//! Atmosphere is something else, a pocket of Oxygen is drawn like any other gas.
//! Clouds reach [`FluidEffects::cloud_distance`] from the camera, or less while the view fog
//! hides what lies beyond ([`reach_through_fog`]), and fade over the last [`CLOUD_FADE_M`] of it.
//! They dim with the camera's daylight ([`SkyLight`]), and an Overlay hides them
//! ([`NormalLook`]).
//!
//! On a Planet whose x and z wrap, each volume is kept by its Chunk's canonical address and drawn
//! at the copy nearest the focus, as Chunk meshes are ([`drawn_at`]).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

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
use super::view_fog::{FogLook, fog_for};
use super::{AtmosphereLook, FluidEffects, drawn_at, glide_from_now, take_nearest};
use crate::overlay::NormalLook;
use crate::session::{Session, SessionSystems};
use crate::sim_bridge::{Elements, SimFocus, SimReport};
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

/// How far the clouds' reach must move before every volume takes it up, in metres: the eye's gas
/// changes Mass every Tick, which moves the reach through its view fog a little, and each change
/// uploads every volume's material again.
const REACH_STEP: f32 = 0.5;

/// The share of what lies beyond that the view fog leaves where clouds stop.
const FOG_LEAVES: f32 = 0.02;

/// The nearest clouds stop, however thick the view fog: as far as they fade over.
const NEAREST_REACH_M: f32 = CLOUD_FADE_M;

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

/// How each gas is drawn as cloud, and which Elements carry gas, by [`ElementId::index`].
#[derive(Clone, Debug, PartialEq)]
pub struct CloudLooks {
    /// `None` for every Element that isn't drawn as cloud: the Atmosphere's gas, and every other
    /// Element that isn't a gas with a tint.
    looks: Vec<Option<CloudLook>>,
    /// Whether gas can flow into and out of a Cell of the Element: a gas or Vacuum, but not a
    /// solid or a liquid.
    open: Vec<bool>,
}

impl CloudLooks {
    /// How each Element of `elements` is drawn as cloud. The Atmosphere's gas, `atmosphere`, is
    /// never drawn, nor is a gas with tint 0.
    pub fn new(elements: &ElementTable, atmosphere: Option<ElementId>) -> Self {
        let looks = elements
            .iter()
            .map(|(id, element)| {
                (
                    // The Atmosphere's gas is never drawn as cloud (step 55).
                    Some(id) != atmosphere
                        && element.phase == Phase::Gas
                        && element.tint > 0.0
                )
                    .then(|| CloudLook {
                        rgb: element.color.map(unit_to_byte),
                        tint: element.tint,
                        atmosphere_grams: element.full_cell_grams(),
                    })
            })
            .collect();
        let open = elements
            .iter()
            .map(|(_, element)| matches!(element.phase, Phase::Gas | Phase::Vacuum))
            .collect();
        Self { looks, open }
    }

    /// How `cell` is drawn, if it is a gas with a tint other than the `hidden` one and the
    /// Atmosphere's.
    fn look(&self, cell: Cell, hidden: Option<ElementId>) -> Option<CloudLook> {
        if Some(cell.element) == hidden {
            return None;
        }
        self.looks
            .get(usize::from(cell.element.index()))
            .copied()
            .flatten()
    }

    /// The texel `cell` is drawn as: its gas's colour, and the cube root of its opacity per
    /// metre. `None` for a Cell that isn't drawn: anything but a gas with a tint, the `hidden`
    /// gas, and the Atmosphere's.
    fn texel(&self, cell: Cell, hidden: Option<ElementId>) -> Option<[u8; 4]> {
        let look = self.look(cell, hidden)?;
        let opacity = opacity_at(cell.mass_grams, look.tint, look.atmosphere_grams);
        let alpha = unit_to_byte(opacity.cbrt());
        let [r, g, b] = look.rgb;
        (alpha > 0).then_some([r, g, b, alpha])
    }

    /// The grams of gas in `cell`, which are its pressure (`CONTEXT.md`, Mass): 0 for Vacuum.
    /// `None` for a solid or a liquid, which takes no gas.
    fn gas_grams(&self, cell: Cell) -> Option<u32> {
        let open = self.open.get(usize::from(cell.element.index())).copied();
        open.unwrap_or(false).then_some(cell.mass_grams)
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
/// Vacuum, solids, liquids, a gas with tint 0, the `hidden` gas, the Atmosphere's gas, and Cells
/// in an unloaded neighbour are transparent (A = 0). A transparent texel takes the mean RGB of its
/// visible face neighbours, if it has any, so that filtering between the two doesn't darken a
/// cloud's edge.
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

/// The most opaque a faint cloud's gas may be, per metre. Along the longest path through a
/// volume, its diagonal of 32√3 ≈ 55.4 m, that hides at most 1 − 0.998^55.4 ≈ 10.5%: too
/// little for billows to show.
pub const FAINT_OPACITY: f32 = 0.002;

/// Whether every texel of each of `textures` is at most [`FAINT_OPACITY`] opaque. A holds the
/// cube root of the opacity, so this holds for A ≤ 32: (32 / 255)³ ≈ 0.00198, and (33 / 255)³ ≈
/// 0.00217.
pub fn is_faint(textures: &[&[u8]]) -> bool {
    // The largest A whose cube is at most FAINT_OPACITY: ⌊∛0.002 × 255⌋ = ⌊32.13⌋ = 32.
    let most = (FAINT_OPACITY.cbrt() * 255.0).floor() as u8;
    textures
        .iter()
        .all(|texels| texels.chunks_exact(4).all(|texel| texel[3] <= most))
}

/// Metres between a cloud's samples along the ray.
pub const STEP_M: f32 = 0.5;

/// Metres between a faint cloud's samples: at most 0.2% per metre, a step this long hides at most
/// 1 − 0.998⁴ ≈ 0.8%.
pub const FAINT_STEP_M: f32 = 4.0;

/// [`CloudMaterial::march`] for a cloud that is `faint`, or not: a faint one marches in
/// [`FAINT_STEP_M`] steps without billows or drift.
pub fn march_for(faint: bool) -> Vec4 {
    if faint {
        Vec4::new(FAINT_STEP_M, 0.0, 0.0, 0.0)
    } else {
        Vec4::new(STEP_M, 1.0, 0.0, 0.0)
    }
}

/// The fastest gas drifts, in m/s, and the most a drift texel holds along each axis.
pub const MAX_DRIFT: f32 = 1.5;

/// How fast gas drifts for each atmosphere of its own gas of difference between the Cells
/// either side of it, halved, in m/s.
const DRIFT_PER_ATMOSPHERE: f32 = 3.0;

/// A drift texel for still gas, and for every Cell that isn't drawn.
const STILL: [u8; 4] = [128, 128, 128, 0];

/// A drift along one axis, from −[`MAX_DRIFT`] to [`MAX_DRIFT`] m/s, as a byte from 0 to 255.
/// 0 m/s is 127.5, rounded to 128.
fn drift_byte(speed: f32) -> u8 {
    unit_to_byte(speed / MAX_DRIFT * 0.5 + 0.5)
}

/// Which way, and how fast in m/s, visible gas drifts in each texel: down the gradient of
/// pressure, which for a gas is its Mass, with Vacuum at 0 and no flow into or out of solids and
/// liquids. RGBA8 like the density texels, each axis mapped from −1.5..1.5 m/s to 0..255, A
/// unused.
///
/// Along each axis, a Cell drifts by the central difference of Mass either side of it, read in
/// atmospheres of the Cell's own gas (Density × 1 m³): (p(−1) − p(+1)) / 2, times
/// [`DRIFT_PER_ATMOSPHERE`]. Reading a neighbour of another gas by its grams too, as the
/// simulation does when one gas pushes into another, keeps a settled boundary between two gases
/// still. A solid or liquid neighbour, or one in an unloaded Chunk, takes the Cell's own Mass,
/// so gas never drifts into it. The drift is at most [`MAX_DRIFT`] fast. Every Cell that isn't
/// drawn, the `hidden` gas included, is still.
pub fn drift_texels(
    neighbourhood: &ChunkNeighbourhood,
    looks: &CloudLooks,
    hidden: Option<ElementId>,
) -> Vec<u8> {
    let mut texels = STILL.repeat(CLOUD_TEXELS.pow(3));
    let offset = |texel: usize| texel as i32 - 1;
    for k in 0..CLOUD_TEXELS {
        for j in 0..CLOUD_TEXELS {
            for i in 0..CLOUD_TEXELS {
                let at = [offset(i), offset(j), offset(k)];
                let Some(cell) = neighbourhood.cell(at) else {
                    continue;
                };
                // Only visible gas drifts.
                let (Some(look), Some(_)) = (looks.look(cell, hidden), looks.texel(cell, hidden))
                else {
                    continue;
                };
                let own = cell.mass_grams;
                // Every neighbour's grams, in this Cell's atmospheres.
                let atmospheres_at = |at: [i32; 3]| {
                    let grams = neighbourhood
                        .cell(at)
                        .and_then(|cell| looks.gas_grams(cell))
                        .unwrap_or(own);
                    grams as f32 / look.atmosphere_grams as f32
                };
                let mut drift = Vec3::ZERO;
                for axis in 0..3 {
                    let (mut below, mut above) = (at, at);
                    below[axis] -= 1;
                    above[axis] += 1;
                    drift[axis] = (atmospheres_at(below) - atmospheres_at(above))
                        * 0.5
                        * DRIFT_PER_ATMOSPHERE;
                }
                let [x, y, z] = drift.clamp_length_max(MAX_DRIFT).to_array().map(drift_byte);
                let at = texel_index(i, j, k);
                texels[at..at + 3].copy_from_slice(&[x, y, z]);
            }
        }
    }
    texels
}

/// A cloud's texels a Tick ago.
#[derive(Debug, PartialEq)]
pub enum Before {
    /// The Chunk and every neighbour are the same snapshots as now, so the texels now serve for
    /// both, and nothing blends.
    Same,
    /// [`cloud_texels`] a Tick ago: `None` if the Chunk held no visible gas then, so it is all
    /// transparent.
    Texels(Option<Vec<u8>>),
}

/// What building one Chunk's cloud makes, from its snapshots now and a Tick ago.
#[derive(Debug, PartialEq)]
pub struct CloudBuild {
    /// [`cloud_texels`] now: `None` if the Chunk holds no visible gas now, as when the last of it
    /// has just left, so it is all transparent and the volume fades out.
    pub now: Option<Vec<u8>>,
    pub before: Before,
    /// [`drift_texels`] now: `None` with `now`, when nothing drifts, and for a faint cloud,
    /// which is drawn without drift.
    pub drift: Option<Vec<u8>>,
    /// Whether every texel now and a Tick ago is faint ([`is_faint`]), so the cloud is marched
    /// cheaply ([`march_for`]).
    pub faint: bool,
}

/// Builds a Chunk's cloud from its neighbourhood `now` and a Tick `before`, leaving out the
/// `hidden` gas. `None` if neither holds visible gas, so the Chunk needs no volume. A faint cloud
/// gets no drift.
pub fn build_cloud(
    now: &ChunkNeighbourhood,
    before: &ChunkNeighbourhood,
    looks: &CloudLooks,
    hidden: Option<ElementId>,
) -> Option<CloudBuild> {
    let texels = cloud_texels(now, looks, hidden);
    let before = if now.same_snapshots(before) {
        Before::Same
    } else {
        Before::Texels(cloud_texels(before, looks, hidden))
    };
    if texels.is_none() && matches!(before, Before::Same | Before::Texels(None)) {
        return None;
    }
    // The cloud blends from a Tick ago to now, so both snapshots must be faint.
    let before_texels = match &before {
        Before::Same => None,
        Before::Texels(texels) => texels.as_deref(),
    };
    let sides: Vec<&[u8]> = texels.as_deref().into_iter().chain(before_texels).collect();
    let faint = is_faint(&sides);
    let drift = (texels.is_some() && !faint).then(|| drift_texels(now, looks, hidden));
    Some(CloudBuild {
        now: texels,
        before,
        drift,
        faint,
    })
}

/// How far clouds reach while the eyes see through `fog`: no further than `distance`, nor than the
/// fog leaves [`FOG_LEAVES`] of what lies beyond, −ln 0.02 ÷ its density, and never less than
/// 16 m. Without fog, `distance`.
pub fn reach_through_fog(distance: f32, fog: Option<FogLook>) -> f32 {
    let Some(fog) = fog.filter(|fog| fog.density > 0.0) else {
        return distance;
    };
    let through_fog = -FOG_LEAVES.ln() / fog.density;
    distance.min(through_fog.max(NEAREST_REACH_M))
}

/// How far clouds reach now: [`reach_through_fog`] of the eye's fluid while the view fogs, and
/// [`FluidEffects::cloud_distance`] otherwise.
fn cloud_reach(
    effects: &FluidEffects,
    eye: EyeFluid,
    elements: &ElementTable,
    atmosphere: &AtmosphereLook,
) -> f32 {
    let fog = effects
        .fog
        .then(|| fog_for(eye.0, elements, atmosphere))
        .flatten();
    reach_through_fog(effects.cloud_distance, fog)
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

/// A cloud or drift texture as an image: linear between texels, and clamped at the edges.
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
/// `density`, blended from `previous` over the glide, with its billows carried along by `drift`.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct CloudMaterial {
    /// The Chunk's [`cloud_texels`] now.
    #[texture(0, dimension = "3d")]
    #[sampler(1)]
    pub density: Handle<Image>,
    /// x: light, 0–1; y: draw distance, m; z: fade, m (16); w: unused.
    #[uniform(2)]
    pub params: Vec4,
    /// The Chunk's [`cloud_texels`] a Tick ago: the same image as `density` when nothing changed.
    #[texture(3, dimension = "3d")]
    #[sampler(4)]
    pub previous: Handle<Image>,
    /// The Chunk's [`drift_texels`].
    #[texture(5, dimension = "3d")]
    #[sampler(6)]
    pub drift: Handle<Image>,
    /// x: glide start (`Time::elapsed_secs_wrapped`), y: glide seconds, 0 for none.
    #[uniform(7)]
    pub glide: Vec4,
    /// x: metres between samples, [`STEP_M`] or [`FAINT_STEP_M`]; y: 1 to billow and drift, 0
    /// for a faint cloud; z, w unused.
    #[uniform(8)]
    pub march: Vec4,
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

/// Draws every gas but the Atmosphere's and the eye Cell's as cloud, near the camera, while a
/// World is open. Needs the session, the sim bridge, [`AtmosphereLook`] and the player's camera.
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
                    use_cloud_looks.run_if(
                        resource_exists_and_changed::<Elements>
                            .or_else(resource_changed::<AtmosphereLook>),
                    ),
                    follow_reach,
                    start_building,
                    finish_building,
                    end_fades,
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
    tasks: HashMap<ChunkPos, Task<Option<CloudBuild>>>,
    /// The entity drawing each Chunk's cloud, and its material. A Chunk without visible gas now
    /// or a Tick ago has none.
    entities: HashMap<ChunkPos, (Entity, Handle<CloudMaterial>)>,
    /// Volumes whose Chunk holds no visible gas now, fading out what it held a Tick ago, and
    /// when their fade ends (`Time::elapsed`). Nothing rebuilds them once it has, so they stop
    /// being drawn then.
    fading: HashMap<ChunkPos, Duration>,
    /// A texture of nothing: the side of a volume without visible gas.
    clear: Handle<Image>,
    /// A texture of gas that doesn't drift.
    still: Handle<Image>,
    /// What every volume's material holds as [`CloudMaterial::params`].
    params: Vec4,
    /// How far clouds reach, in metres, as [`cloud_reach`] last moved it by more than
    /// [`REACH_STEP`].
    reach_m: f32,
}

impl CloudVolumes {
    /// Stops drawing and building the cloud of the Chunk at `pos`.
    fn stop_drawing(&mut self, pos: ChunkPos, commands: &mut Commands) {
        self.stale.remove(&pos);
        self.tasks.remove(&pos);
        self.fading.remove(&pos);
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
    (mut meshes, mut images): (ResMut<Assets<Mesh>>, ResMut<Assets<Image>>),
    (elements, atmosphere, effects, sky): (
        Res<Elements>,
        Res<AtmosphereLook>,
        Res<FluidEffects>,
        Res<SkyLight>,
    ),
) {
    let size = CHUNK_SIZE as f32;
    let texels = CLOUD_TEXELS.pow(3);
    commands.insert_resource(CloudVolumes {
        mesh: meshes.add(Cuboid::new(size, size, size)),
        looks: Arc::new(CloudLooks::new(
            &elements,
            atmosphere.gas_id(&elements),
        )),
        hidden: None,
        reach: HashSet::new(),
        stale: HashSet::new(),
        tasks: HashMap::new(),
        entities: HashMap::new(),
        fading: HashMap::new(),
        clear: images.add(cloud_image(vec![0; texels * 4])),
        still: images.add(cloud_image(STILL.repeat(texels))),
        params: cloud_params(sky.0, effects.cloud_distance),
        reach_m: effects.cloud_distance,
    });
}

/// [`CloudMaterial::params`] for a camera whose daylight is `light`, drawing clouds out to
/// `distance`.
fn cloud_params(light: f32, distance: f32) -> Vec4 {
    Vec4::new(light, distance, CLOUD_FADE_M, 0.0)
}

/// Takes up a changed Element table or Atmosphere: every cloud within reach is rebuilt in its
/// colours, unless it would be drawn the same as before.
fn use_cloud_looks(
    (elements, atmosphere): (Res<Elements>, Res<AtmosphereLook>),
    mut volumes: ResMut<CloudVolumes>,
) {
    let looks = CloudLooks::new(&elements, atmosphere.gas_id(&elements));
    if *volumes.looks != looks {
        volumes.looks = Arc::new(looks);
        volumes.rebuild_all();
    }
}

/// Follows the Chunks within reach of the camera ([`cloud_reach`]). Stops drawing those that left
/// reach or the view, and marks stale those that came into reach, and every one within reach that
/// changed or has a neighbour that changed, since its texture holds a Cell of each neighbour
/// around it. When the eye Cell's gas changes, every cloud within reach is rebuilt without it.
/// While clouds are off, nothing is drawn or built.
fn follow_reach(
    mut commands: Commands,
    camera: Single<&GlobalTransform, With<Camera3d>>,
    (view, effects, eye): (Res<WorldView>, Res<FluidEffects>, Res<EyeFluid>),
    (elements, atmosphere): (Res<Elements>, Res<AtmosphereLook>),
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
        volumes.fading.clear();
        return;
    }
    let reach_m = cloud_reach(&effects, *eye, &elements, &atmosphere);
    // The draw distance itself is taken up exactly; the fog's reach once it has moved enough.
    if (reach_m - volumes.reach_m).abs() > REACH_STEP || reach_m == effects.cloud_distance {
        volumes.reach_m = reach_m;
    }
    let reach = chunks_in_reach(
        camera.translation(),
        volumes.reach_m,
        view.bounds(),
        |pos| view.chunk(pos).is_some(),
    );
    let left: Vec<ChunkPos> = volumes.reach.difference(&reach).copied().collect();
    for pos in left {
        volumes.stop_drawing(pos, &mut commands);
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
/// [`BUILDS_PER_FRAME`], from each Chunk's neighbourhood now and a Tick ago. While gliding is
/// off nothing blends, so the Tick before isn't built.
fn start_building(
    (view, focus, effects): (Res<WorldView>, Res<SimFocus>, Res<FluidEffects>),
    mut volumes: ResMut<CloudVolumes>,
) {
    let pool = AsyncComputeTaskPool::get();
    let volumes = &mut *volumes;
    for pos in take_nearest(&mut volumes.stale, focus.0, view.bounds(), BUILDS_PER_FRAME) {
        // The view finds neighbours across a seam by any of their addresses. Each Chunk in the
        // view has a previous snapshot, if only the one it has now.
        let Some(now) = ChunkNeighbourhood::gather(pos, |pos| view.chunk(pos).cloned()) else {
            continue;
        };
        let before = effects
            .glide
            .then(|| ChunkNeighbourhood::gather(pos, |pos| view.previous_chunk(pos).cloned()))
            .flatten()
            .unwrap_or_else(|| now.clone());
        let looks = Arc::clone(&volumes.looks);
        let hidden = volumes.hidden;
        let task = pool.spawn(async move { build_cloud(&now, &before, &looks, hidden) });
        // This cancels any building of the Chunk's cloud already under way, which is out of date.
        volumes.tasks.insert(pos, task);
    }
}

/// The textures of a finished build, as [`CloudMaterial`]'s `density`, `previous` and `drift`.
/// A side without visible gas is `clear`, and gas with no drift `still`; a Tick ago is the same
/// image as now when nothing changed.
fn build_textures(
    build: CloudBuild,
    images: &mut Assets<Image>,
    clear: &Handle<Image>,
    still: &Handle<Image>,
) -> [Handle<Image>; 3] {
    let mut image = |texels: Option<Vec<u8>>, none: &Handle<Image>| {
        texels.map_or_else(|| none.clone(), |texels| images.add(cloud_image(texels)))
    };
    let density = image(build.now, clear);
    let previous = match build.before {
        Before::Same => density.clone(),
        Before::Texels(texels) => image(texels, clear),
    };
    let drift = image(build.drift, still);
    [density, previous, drift]
}

/// Draws each cloud whose building has finished, at its copy nearest the focus: a Chunk with
/// visible gas now or a Tick ago gets a volume, or its volume new textures, and one without stops
/// being drawn. Each starts to blend from a Tick ago to now, and one whose Chunk holds no visible
/// gas now fades out until [`end_fades`] takes it away.
fn finish_building(
    mut commands: Commands,
    mut volumes: ResMut<CloudVolumes>,
    (mut images, mut materials): (ResMut<Assets<Image>>, ResMut<Assets<CloudMaterial>>),
    (view, focus): (Res<WorldView>, Res<SimFocus>),
    (time, report, effects): (Res<Time>, Res<SimReport>, Res<FluidEffects>),
) {
    // The blend starts as the textures are put in place: the shader reads the same clock.
    let glide = glide_from_now(&time, &report, &effects);
    let fade_ends = time.elapsed() + Duration::from_secs_f32(glide.y);
    let CloudVolumes {
        mesh,
        tasks,
        entities,
        fading,
        clear,
        still,
        params,
        ..
    } = &mut *volumes;
    tasks.retain(|&pos, task| {
        let Some(build) = check_ready(task) else {
            return true;
        };
        let Some(build) = build else {
            fading.remove(&pos);
            if let Some((entity, _)) = entities.remove(&pos) {
                commands.entity(entity).despawn();
            }
            return false;
        };
        if build.now.is_none() {
            fading.insert(pos, fade_ends);
        } else {
            fading.remove(&pos);
        }
        let march = march_for(build.faint);
        let [density, previous, drift] = build_textures(build, &mut images, clear, still);
        if let Some((_, material)) = entities.get(&pos) {
            // New textures, rather than ones changed in place, so the material takes them up.
            if let Some(mut material) = materials.get_mut(material) {
                material.density = density;
                material.previous = previous;
                material.drift = drift;
                material.glide = glide;
                material.march = march;
            }
            return false;
        }
        let material = materials.add(CloudMaterial {
            density,
            params: *params,
            previous,
            drift,
            glide,
            march,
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
        false
    });
}

/// Stops drawing each volume whose fade out has ended: its Chunk held no visible gas when it was
/// last built, and it has finished blending away what it held a Tick before.
fn end_fades(mut commands: Commands, time: Res<Time>, mut volumes: ResMut<CloudVolumes>) {
    let now = time.elapsed();
    let CloudVolumes {
        fading, entities, ..
    } = &mut *volumes;
    fading.retain(|pos, ends| {
        if *ends > now {
            return true;
        }
        if let Some((entity, _)) = entities.remove(pos) {
            commands.entity(entity).despawn();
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

/// Passes the camera's daylight and the clouds' reach to every volume, only when the light has
/// moved by more than [`LIGHT_STEP`] or the reach has changed, so that materials aren't uploaded
/// again every frame. The reach is [`follow_reach`]'s, so the fade ends where the volumes do.
fn set_cloud_params(
    sky: Res<SkyLight>,
    mut volumes: ResMut<CloudVolumes>,
    mut materials: ResMut<Assets<CloudMaterial>>,
) {
    let params = cloud_params(sky.0, volumes.reach_m);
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
    use sim::Element;

    use super::*;
    use crate::render::test_support::{World, elements, origin_neighbourhood, world_with_mass};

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
        let looks = CloudLooks::new(&elements(), None);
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
        let looks = CloudLooks::new(&elements(), None);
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
        let looks = CloudLooks::new(&elements(), None);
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
        let looks = CloudLooks::new(&elements(), None);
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

    /// The drift of texel `(i, j, k)` in m/s: the inverse of the byte mapping, −1.5..1.5 m/s
    /// from 0..255.
    fn drift(texels: &[u8], at: [usize; 3]) -> Vec3 {
        let [x, y, z, _] = texel(texels, at);
        Vec3::new(x.into(), y.into(), z.into()) / 255.0 * 3.0 - 1.5
    }

    /// Asserts that each axis of `actual` is within 0.02 m/s of `expected`: one byte step is
    /// 3 m/s ÷ 255 ≈ 0.012 m/s.
    fn assert_drift(actual: Vec3, expected: Vec3) {
        assert!(
            (actual - expected).abs().max_element() <= 0.02,
            "{actual} ≠ {expected}"
        );
    }

    #[test]
    fn gas_drifts_from_a_fuller_cell_toward_an_emptier_one() {
        let looks = CloudLooks::new(&elements(), None);
        // Steam at 2 and 1 atmospheres (600 g each), then Vacuum at x = 5, along y = z = 5.
        // Each Steam Cell has the same Mass above and below it, so y is level.
        let mut cells = Vec::new();
        for (x, grams) in [(3, 1_200), (4, 600)] {
            for y in 4..=6 {
                cells.push((CellPos::new(x, y, 5), "Steam", grams));
            }
        }
        let world = world_with_mass(&cells);

        let texels = drift_texels(&origin_neighbourhood(&world), &looks, None);

        assert_eq!(texels.len(), 34 * 34 * 34 * 4);
        // The middle Cell, (4, 5, 5): (2 − 0) ÷ 2 × 3 m/s = 3 m/s along +x, clamped to 1.5. Its
        // z neighbours are both Vacuum, and its y neighbours both hold 1 atmosphere.
        assert_drift(drift(&texels, [5, 6, 6]), Vec3::new(1.5, 0.0, 0.0));
    }

    #[test]
    fn level_gas_does_not_drift() {
        let looks = CloudLooks::new(&elements(), None);
        let mut cells = Vec::new();
        for x in 4..=6 {
            for y in 4..=6 {
                for z in 4..=6 {
                    // One atmosphere of Oxygen.
                    cells.push((CellPos::new(x, y, z), "Oxygen", 1_430));
                }
            }
        }
        let world = world_with_mass(&cells);

        let texels = drift_texels(&origin_neighbourhood(&world), &looks, None);

        assert_drift(drift(&texels, [6, 6, 6]), Vec3::ZERO);
    }

    #[test]
    fn gas_beside_a_wall_never_drifts_into_it() {
        let looks = CloudLooks::new(&elements(), None);
        let steam = CellPos::new(5, 5, 5);
        let world = world_with_mass(&[
            (CellPos::new(4, 5, 5), "Granite", 2_700_000),
            (steam, "Steam", 600),
        ]);

        let texels = drift_texels(&origin_neighbourhood(&world), &looks, None);

        // The Granite takes the Steam's own 1 atmosphere, and the Vacuum beyond is 0:
        // (1 − 0) ÷ 2 × 3 = 1.5 m/s along +x, away from the wall.
        assert_drift(drift(&texels, [6, 6, 6]), Vec3::new(1.5, 0.0, 0.0));

        // With Steam at 1 atmosphere beyond instead: (1 − 1) ÷ 2 × 3 = 0, never toward the wall.
        let world = world_with_mass(&[
            (CellPos::new(4, 5, 5), "Granite", 2_700_000),
            (steam, "Steam", 600),
            (CellPos::new(6, 5, 5), "Steam", 600),
        ]);
        let texels = drift_texels(&origin_neighbourhood(&world), &looks, None);
        assert_drift(drift(&texels, [6, 6, 6]), Vec3::ZERO);

        // Water is closed to gas too.
        let world = world_with_mass(&[
            (CellPos::new(4, 5, 5), "Water", 1_000_000),
            (steam, "Steam", 600),
        ]);
        let texels = drift_texels(&origin_neighbourhood(&world), &looks, None);
        assert_drift(drift(&texels, [6, 6, 6]), Vec3::new(1.5, 0.0, 0.0));
    }

    #[test]
    fn gas_drifts_into_another_gas_by_the_grams_either_side() {
        let looks = CloudLooks::new(&elements(), None);
        // Steam with Steam behind it along −x and Oxygen ahead along +x, holding equal grams:
        // the simulation moves nothing between them, so a settled boundary like this is still.
        let steam = CellPos::new(5, 5, 5);
        let world = world_with_mass(&[
            (CellPos::new(4, 5, 5), "Steam", 1_430),
            (steam, "Steam", 1_430),
            (CellPos::new(6, 5, 5), "Oxygen", 1_430),
        ]);

        let texels = drift_texels(&origin_neighbourhood(&world), &looks, None);

        // Both neighbours read in the Steam's own atmospheres, 600 g: (1430 − 1430) ÷ 600 = 0.
        // In each gas's own atmospheres, 2.38 against 1, it would stream into the Oxygen.
        assert_drift(drift(&texels, [6, 6, 6]), Vec3::ZERO);

        // With more grams behind it, it drifts into the Oxygen by the difference in grams.
        let world = world_with_mass(&[
            (CellPos::new(4, 5, 5), "Steam", 700),
            (steam, "Steam", 700),
            (CellPos::new(6, 5, 5), "Oxygen", 600),
        ]);
        let texels = drift_texels(&origin_neighbourhood(&world), &looks, None);
        // (700 − 600) ÷ 600 ÷ 2 × 3 = 0.25 m/s along +x.
        assert_drift(drift(&texels, [6, 6, 6]), Vec3::new(0.25, 0.0, 0.0));
    }

    #[test]
    fn gas_beside_an_unloaded_chunk_drifts_as_beside_a_wall() {
        let looks = CloudLooks::new(&elements(), None);
        // Steam at 1 atmosphere in the Chunk's last Cell along x, with Vacuum before it. The +x
        // neighbour isn't loaded.
        let world = world_with_mass(&[(CellPos::new(31, 5, 5), "Steam", 600)]);

        let texels = drift_texels(&origin_neighbourhood(&world), &looks, None);

        // The unknown Cell takes the Steam's own pressure: (0 − 1) ÷ 2 × 3 = −1.5 m/s along x.
        assert_drift(drift(&texels, [32, 6, 6]), Vec3::new(-1.5, 0.0, 0.0));
    }

    #[test]
    fn hidden_and_non_gas_cells_have_no_drift() {
        let looks = CloudLooks::new(&elements(), None);
        let world = world_with_mass(&[
            // Oxygen at 2 then 1 atmospheres, beside Vacuum.
            (CellPos::new(5, 5, 5), "Oxygen", 2_860),
            (CellPos::new(6, 5, 5), "Oxygen", 1_430),
            // Steam at 2 then 1 atmospheres, beside Vacuum, under Granite and over Water.
            (CellPos::new(9, 5, 5), "Steam", 1_200),
            (CellPos::new(10, 5, 5), "Steam", 600),
            (CellPos::new(10, 6, 5), "Granite", 2_700_000),
            (CellPos::new(10, 4, 5), "Water", 1_000_000),
        ]);
        let chunk = origin_neighbourhood(&world);

        // Shown, both gases drift.
        let texels = drift_texels(&chunk, &looks, None);
        assert!(drift(&texels, [7, 6, 6]).x > 0.5);
        assert!(drift(&texels, [11, 6, 6]).x > 0.5);

        let texels = drift_texels(&chunk, &looks, Some(id("Oxygen")));
        // The hidden Oxygen.
        assert_drift(drift(&texels, [6, 6, 6]), Vec3::ZERO);
        assert_drift(drift(&texels, [7, 6, 6]), Vec3::ZERO);
        // The Vacuum the Steam drifts into, the Granite above it and the Water below.
        assert_drift(drift(&texels, [12, 6, 6]), Vec3::ZERO);
        assert_drift(drift(&texels, [11, 7, 6]), Vec3::ZERO);
        assert_drift(drift(&texels, [11, 5, 6]), Vec3::ZERO);
        // A Cell of the unloaded −x neighbour, in the padding.
        assert_drift(drift(&texels, [0, 6, 6]), Vec3::ZERO);
        // The Steam still drifts.
        assert!(drift(&texels, [11, 6, 6]).x > 0.5);
    }

    #[test]
    fn a_still_chunk_builds_one_texture_for_both_snapshots() {
        let looks = CloudLooks::new(&elements(), None);
        let world = world_with_mass(&[
            (CellPos::new(3, 4, 5), "Steam", 600),
            (CellPos::new(32, 4, 5), "Steam", 600),
        ]);
        // `previous_chunk` gives the current snapshot of the Chunk and of every neighbour.
        let now = origin_neighbourhood(&world);
        let before = origin_neighbourhood(&world);

        let build = build_cloud(&now, &before, &looks, None).unwrap();

        // One buffer serves for both: the same texels the Tick before would have built.
        assert_eq!(build.before, Before::Same);
        assert_eq!(build.now, cloud_texels(&before, &looks, None));

        // A neighbour sent again, with the same Cells, is a snapshot of its own: both are built,
        // and equal.
        let resent: World = world
            .iter()
            .map(|(&pos, cells)| (pos, Arc::from(cells.to_vec())))
            .collect();
        let build = build_cloud(&now, &origin_neighbourhood(&resent), &looks, None).unwrap();
        assert_eq!(build.before, Before::Texels(build.now.clone()));
    }

    #[test]
    fn a_new_puff_blends_in_from_transparent() {
        let looks = CloudLooks::new(&elements(), None);
        let puff = CellPos::new(3, 4, 5);
        let elsewhere = (CellPos::new(20, 20, 20), "Steam", 600);
        let before = world_with_mass(&[elsewhere]);
        let now = world_with_mass(&[elsewhere, (puff, "Steam", 600)]);

        let build = build_cloud(
            &origin_neighbourhood(&now),
            &origin_neighbourhood(&before),
            &looks,
            None,
        )
        .unwrap();

        let Before::Texels(Some(before_texels)) = &build.before else {
            panic!("the Chunk held visible gas a Tick ago: {:?}", build.before);
        };
        assert_eq!(texel(before_texels, [4, 5, 6])[3], 0);
        assert!(texel(build.now.as_ref().unwrap(), [4, 5, 6])[3] > 0);

        // A Chunk that held no visible gas at all is all transparent a Tick ago.
        let empty = world_with_mass(&[]);
        let build = build_cloud(
            &origin_neighbourhood(&now),
            &origin_neighbourhood(&empty),
            &looks,
            None,
        )
        .unwrap();
        assert_eq!(build.before, Before::Texels(None));
        assert!(build.drift.is_some());
    }

    #[test]
    fn the_atmospheres_gas_is_not_drawn_as_cloud() {
        let elements = elements();
        let oxygen = elements.id_of("Oxygen").expect("Oxygen");
        let looks = CloudLooks::new(&elements, Some(oxygen));

        let all_oxygen = filled_with(&elements, "Oxygen", 1_430, &[]);
        assert_eq!(
            cloud_texels(&origin_neighbourhood(&all_oxygen), &looks, None),
            None
        );

        let with_steam = filled_with(
            &elements,
            "Oxygen",
            1_430,
            &[(CellPos::new(3, 4, 5), "Steam", 600)],
        );
        let texels = cloud_texels(&origin_neighbourhood(&with_steam), &looks, None).unwrap();
        // Steam at one atmosphere: 0.25 × √0.5 ≈ 0.1768, ∛0.1768 × 255 ≈ 143.1. Within 1 for f32
        // roots.
        let a = texel(&texels, [4, 5, 6])[3];
        assert!(a.abs_diff(143) <= 1, "{a}");
        // The Atmosphere's Oxygen beside the Steam is transparent and takes Steam's colour,
        // 0.95 × 255 = 242.25.
        assert_eq!(texel(&texels, [5, 5, 6]), [242, 242, 242, 0]);
    }

    #[test]
    fn without_an_atmosphere_every_gas_is_drawn() {
        let elements = elements();
        let looks = CloudLooks::new(&elements, None);
        let world = filled_with(&elements, "Oxygen", 1_430, &[]);

        let texels = cloud_texels(&origin_neighbourhood(&world), &looks, None).unwrap();

        // Oxygen's tint is 0.04: at one atmosphere, 0.04 × √0.5 ≈ 0.02828 opaque per metre, and
        // ∛0.02828 × 255 ≈ 77.7. Within 1 for the f32 roots.
        let a = texel(&texels, [4, 5, 6])[3];
        assert!(a.abs_diff(78) <= 1, "{a}");
    }

    #[test]
    fn a_volume_lasts_while_either_snapshot_holds_visible_gas() {
        let looks = CloudLooks::new(&elements(), None);
        let gas = world_with_mass(&[(CellPos::new(3, 4, 5), "Steam", 600)]);
        let empty = world_with_mass(&[]);

        // The last of the gas has just left: the volume fades out, with nothing drifting.
        let build = build_cloud(
            &origin_neighbourhood(&empty),
            &origin_neighbourhood(&gas),
            &looks,
            None,
        )
        .unwrap();
        assert_eq!(build.now, None);
        assert!(matches!(build.before, Before::Texels(Some(_))));
        assert_eq!(build.drift, None);

        // Neither snapshot holds visible gas: no volume.
        let none = build_cloud(
            &origin_neighbourhood(&empty),
            &origin_neighbourhood(&empty),
            &looks,
            None,
        );
        assert_eq!(none, None);
        // Nor when the only gas is hidden.
        let hidden = build_cloud(
            &origin_neighbourhood(&gas),
            &origin_neighbourhood(&gas),
            &looks,
            Some(id("Steam")),
        );
        assert_eq!(hidden, None);
    }

    /// The origin Chunk filled with `name` at `mass_grams` in every Cell, with `extra` Cells over
    /// it, using `elements`. Its neighbours aren't loaded, so the padding is transparent.
    fn filled_with(
        elements: &ElementTable,
        name: &str,
        mass_grams: u32,
        extra: &[(CellPos, &str, u32)],
    ) -> World {
        let cell = |name, mass_grams| Cell {
            element: elements.id_of(name).expect("a test Element"),
            mass_grams,
            temperature_k: 293.15,
        };
        let mut cells = vec![cell(name, mass_grams); CHUNK_SIZE.pow(3)];
        for &(pos, name, mass_grams) in extra {
            let (chunk, index) = crate::world::locate(pos);
            assert_eq!(chunk, ChunkPos::new(0, 0, 0));
            cells[index] = cell(name, mass_grams);
        }
        HashMap::from([(ChunkPos::new(0, 0, 0), Arc::from(cells))])
    }

    /// The test Elements plus a gas faint at every Mass, for the faint-cloud tests.
    fn elements_with_thin_gas() -> ElementTable {
        let mut elements = elements();
        elements.add(
            Element::new("Thin Gas")
                .phase(Phase::Gas)
                .color([0.75, 0.85, 1.0])
                .density(1.43)
                .tint(0.001),
        );
        elements
    }

    #[test]
    fn a_gas_at_tint_0_001_is_faint_at_any_mass() {
        let elements = elements_with_thin_gas();
        let looks = CloudLooks::new(&elements, None);
        // One atmosphere: 0.001 × √0.5 ≈ 0.000707 per metre, so A = round(∛0.000707 × 255) =
        // round(22.7) = 23. Two atmospheres: 0.001, and ∛0.001 × 255 = 25.5, so A is 25 or 26.
        // Both are at most 32.
        for grams in [1_430, 2_860] {
            let world = filled_with(&elements, "Thin Gas", grams, &[]);
            let texels = cloud_texels(&origin_neighbourhood(&world), &looks, None).unwrap();
            assert!(is_faint(&[&texels]), "Thin Gas at {grams} g");
        }
    }

    #[test]
    fn a_texel_is_faint_up_to_a_of_32() {
        // (32 / 255)³ ≈ 0.00198 is at most 0.002 per metre, and (33 / 255)³ ≈ 0.00217 is over.
        assert!(is_faint(&[&[200, 200, 200, 32], &[0, 0, 0, 0]]));
        assert!(!is_faint(&[&[200, 200, 200, 32], &[0, 0, 0, 33]]));
        // No texture at all, as for a side without visible gas, leaves nothing to fail.
        assert!(is_faint(&[]));
    }

    #[test]
    fn one_cell_of_steam_makes_a_cloud_not_faint() {
        let elements = elements_with_thin_gas();
        let looks = CloudLooks::new(&elements, None);
        let world = filled_with(
            &elements,
            "Thin Gas",
            1_430,
            &[(CellPos::new(3, 4, 5), "Steam", 600)],
        );

        let texels = cloud_texels(&origin_neighbourhood(&world), &looks, None).unwrap();

        // That texel's A is about 143, as in `a_steam_texel_holds_its_colour_…`: far above 32.
        assert!(texel(&texels, [4, 5, 6])[3] > 32);
        assert!(!is_faint(&[&texels]));
    }

    #[test]
    fn a_cloud_is_faint_only_when_both_snapshots_are() {
        let elements = elements_with_thin_gas();
        let looks = CloudLooks::new(&elements, None);
        let thin = filled_with(&elements, "Thin Gas", 1_430, &[]);
        let steamy = filled_with(
            &elements,
            "Thin Gas",
            1_430,
            &[(CellPos::new(3, 4, 5), "Steam", 600)],
        );
        let build = |now: &World, before: &World| {
            build_cloud(
                &origin_neighbourhood(now),
                &origin_neighbourhood(before),
                &looks,
                None,
            )
            .unwrap()
        };

        // Thin Gas now and a Tick ago: faint, and nothing drifts.
        let still = build(&thin, &thin);
        assert!(still.faint);
        assert_eq!(still.drift, None);

        // Thin Gas now, but Steam a Tick ago: the cloud still blends from the Steam.
        assert!(!build(&thin, &steamy).faint);

        // Steam now.
        let steam = build(&steamy, &thin);
        assert!(!steam.faint);
        assert!(steam.drift.is_some());
    }

    #[test]
    fn a_faint_cloud_marches_in_long_steps_without_billows() {
        assert_eq!(march_for(true), Vec4::new(4.0, 0.0, 0.0, 0.0));
        assert_eq!(march_for(false), Vec4::new(0.5, 1.0, 0.0, 0.0));
    }

    #[test]
    fn clouds_reach_only_as_far_as_the_view_fog_lets_show() {
        let mut elements = elements();
        elements.add(
            Element::new("Carbon Dioxide")
                .phase(Phase::Gas)
                .color([0.1, 0.1, 0.1])
                .density(1.98)
                .tint(0.12),
        );
        let oxygen_atmosphere = AtmosphereLook {
            gas: Some("Oxygen".into()),
            haze: 0.001,
        };
        let fog = |name: &str, grams| {
            let id = elements.id_of(name).expect("a test Element");
            fog_for(Some((id, grams)), &elements, &oxygen_atmosphere)
        };

        // One atmosphere of CO₂: opacity 0.12 × √0.5 ≈ 0.08485, density −ln(1 − 0.08485) ≈
        // 0.08867, so the reach is −ln 0.02 ÷ 0.08867 = 3.9120 ÷ 0.08867 ≈ 44.1 m. Within 0.05 m
        // for the f32 logarithms.
        let reach = reach_through_fog(64.0, fog("Carbon Dioxide", 1_980));
        assert!((reach - 44.1).abs() <= 0.05, "{reach}");

        // Oxygen is the Atmosphere, with a haze of 0.001: one atmosphere leaves 2% at about
        // 5,500 m, so the draw distance holds.
        assert_eq!(reach_through_fog(64.0, fog("Oxygen", 1_430)), 64.0);
        // Where Oxygen isn't the Atmosphere, its fog is its tint's: density ≈ 0.02869 leaves 2% at
        // 3.9120 ÷ 0.02869 ≈ 136 m. Beyond the 64 m clouds reach, but short of 192 m.
        let oxygen = elements.id_of("Oxygen").expect("a test Element");
        let tinted = fog_for(Some((oxygen, 1_430)), &elements, &AtmosphereLook { gas: None, haze: 0.0 });
        assert_eq!(reach_through_fog(64.0, tinted), 64.0);
        let reach = reach_through_fog(192.0, tinted);
        assert!((reach - 136.3).abs() <= 0.05, "{reach}");
        assert_eq!(reach_through_fog(64.0, None), 64.0);

        // Steam at two atmospheres, density −ln 0.75 ≈ 0.2877: 3.9120 ÷ 0.2877 ≈ 13.6 m, clamped
        // to 16 m.
        assert_eq!(reach_through_fog(64.0, fog("Steam", 1_200)), 16.0);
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
