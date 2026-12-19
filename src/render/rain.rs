//! Falling liquid drawn as rain: two streaks down each Falling Cell, which turn about the vertical
//! axis to face the camera, with a streak texture that scrolls down.
//!
//! The mesh holds each streak as a vertical line segment through its Cell: every vertex sits on
//! the streak's axis, at the Cell's floor or top. [`ATTRIBUTE_RAIN`] tells the vertex shader
//! (`assets/shaders/rain.wesl`) which side of the axis to move the vertex to, how wide the streak
//! is, where in its 2 m repeat the texture starts, and which density band of `rain.png` to show.
//! The shader works out the texture coordinates from it, and the streak's normal, which faces the
//! camera.
//!
//! Rain is the same in every Chunk, so one [`RainMaterial`] for Water-like liquids and one for
//! those that glow, molten rock and metal, serve them all.

use bevy::mesh::{MeshVertexAttribute, MeshVertexBufferLayoutRef};
use bevy::pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError, VertexFormat,
};
use bevy::shader::ShaderRef;

use super::mesher::ChunkGeometry;

/// Per streak vertex: `(side, width_m, scroll_phase_m, band)`. `side` is −1 or +1, the edge of the
/// streak the vertex moves to, left or right of its axis as seen from the camera. `width_m` is
/// the streak's width; `scroll_phase_m` offsets its texture along its 2 m repeat; `band` is the
/// density band of `rain.png`, 0 to 3.
pub const ATTRIBUTE_RAIN: MeshVertexAttribute =
    MeshVertexAttribute::new("Rain_Streak", 988_540_918, VertexFormat::Float32x4);

/// Where the shader reads [`ATTRIBUTE_RAIN`]. `bevy_pbr` takes locations 0 to 7.
const RAIN_LOCATION: u32 = 8;

const SHADER: &str = "shaders/rain.wesl";

/// The width of the wider streak down each Falling Cell.
pub const WIDEST_STREAK_M: f32 = 0.9;

/// The two streaks down each Falling Cell, as `(width_m, farthest the axis lies from the Cell's
/// centre along x and z)`: a wide one near the centre, and a narrower one that strays further.
/// Both stay within about 0.1 m of their Cell.
const STREAKS: [(f32, f32); 2] = [(WIDEST_STREAK_M, 0.1), (0.6, 0.2)];

/// How far along its repeat a streak's texture may start: rain.png repeats every 64 px at 32 px
/// per metre.
const REPEAT_M: f32 = 2.0;

/// How many density bands rain.png holds, side by side.
const BANDS: f32 = 4.0;

/// Adds rain for the Falling Cell at `pos`, relative to the Chunk: two streaks on axes offset by
/// a hash of `pos` (so they don't jitter between remeshes). `fraction` is Mass / Capacity, which
/// picks the density band; `color` is linear RGBA.
///
/// The axes and texture offsets depend on x and z alone, so the streaks of Falling Cells stacked
/// in one column line up into one stream.
pub fn push_rain(geometry: &mut ChunkGeometry, pos: [i32; 3], fraction: f32, color: [f32; 4]) {
    let [x, y, z] = pos;
    let band = (fraction * BANDS).floor().clamp(0.0, BANDS - 1.0);
    for (streak, (width_m, stray)) in (0u32..).zip(STREAKS) {
        let offset = |salt: u32| (unit(hash(x, z, streak * 3 + salt)) * 2.0 - 1.0) * stray;
        let axis_x = x as f32 + 0.5 + offset(0);
        let axis_z = z as f32 + 0.5 + offset(1);
        let phase = unit(hash(x, z, streak * 3 + 2)) * REPEAT_M;
        let first = u32::try_from(geometry.positions.len()).expect("fewer than 2³² vertices");
        // Seen from the camera: the floor's left and right ends, then the top's right and left,
        // counter-clockwise.
        for (rise, side) in [(0.0, -1.0), (0.0, 1.0), (1.0, 1.0), (1.0, -1.0)] {
            geometry
                .positions
                .push([axis_x, y as f32 + rise, axis_z]);
            // The shader turns each streak, and its normal, to face the camera, and works out its
            // texture coordinates. The mesh needs both for `StandardMaterial` to light it and
            // sample its texture.
            geometry.normals.push([0.0, 0.0, 1.0]);
            geometry.uvs.push([0.0, 0.0]);
            geometry.colors.push(color);
            geometry.rain.push([side, width_m, phase, band]);
        }
        geometry
            .indices
            .extend([0, 1, 2, 0, 2, 3].map(|corner| first + corner));
    }
}

/// A well-mixed hash of a column of Cells and a salt, so neighbouring columns differ.
fn hash(x: i32, z: i32, salt: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (z as u32).wrapping_mul(0x85EB_CA77)
        ^ salt.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    h
}

/// `h` as a number from 0 up to, not including, 1.
fn unit(h: u32) -> f32 {
    (h >> 8) as f32 / (1 << 24) as f32
}

pub type RainMaterial = ExtendedMaterial<StandardMaterial, RainStreaks>;

/// What rain adds to `StandardMaterial`: only its vertex shader. Streaks scroll on the global
/// clock and hold nothing of their own.
#[derive(Asset, AsBindGroup, Reflect, Clone, Debug, Default)]
pub struct RainStreaks {}

impl MaterialExtension for RainStreaks {
    // Rain is translucent and casts no shadow, so it is never drawn in a prepass.
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // The base pipeline has already laid out the attributes it reads from the mesh's one
        // interleaved buffer. Add ours to them.
        let rain = layout
            .0
            .get_layout(&[ATTRIBUTE_RAIN.at_shader_location(RAIN_LOCATION)])?;
        descriptor.vertex.buffers[0]
            .attributes
            .extend(rain.attributes);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::test_support::{Streak, streaks};

    const WHITE: [f32; 4] = [1.0; 4];

    fn rain_at(pos: [i32; 3], fraction: f32) -> Vec<Streak> {
        let mut geometry = ChunkGeometry::default();
        push_rain(&mut geometry, pos, fraction, WHITE);
        streaks(&geometry)
    }

    #[test]
    fn each_streak_is_a_vertical_line_through_its_cell_with_both_sides() {
        let streaks = rain_at([4, 5, 4], 1.0);

        assert_eq!(streaks.len(), 2);
        let mut widths: Vec<f32> = streaks.iter().map(|streak| streak.width_m).collect();
        widths.sort_by(f32::total_cmp);
        assert_eq!(widths, [0.6, 0.9]);
        for streak in &streaks {
            let [x, z] = streak.axis;
            // Within 0.2 m of the Cell's centre, (4.5, 4.5).
            assert!((4.3..=4.7).contains(&x) && (4.3..=4.7).contains(&z), "{streak:?}");
            assert_eq!(streak.span, [5.0, 6.0]);
            assert!((0.0..2.0).contains(&streak.scroll_phase_m), "{streak:?}");
        }
    }

    #[test]
    fn stacked_cells_line_up_into_one_stream_and_neighbouring_columns_differ() {
        let low = rain_at([4, 5, 4], 1.0);
        let high = rain_at([4, 6, 4], 1.0);
        for (low, high) in low.iter().zip(&high) {
            assert_eq!(low.axis, high.axis);
            assert_eq!(low.scroll_phase_m, high.scroll_phase_m);
            assert_eq!(low.span[1], high.span[0]);
        }
        let beside = rain_at([5, 5, 4], 1.0);
        let relative = |streaks: &[Streak], x: f32| streaks[0].axis[0] - x;
        assert_ne!(relative(&low, 4.0), relative(&beside, 5.0));
        assert_ne!(low[0].scroll_phase_m, beside[0].scroll_phase_m);
    }

    #[test]
    fn the_same_cell_always_gets_the_same_rain() {
        assert_eq!(rain_at([17, 3, 29], 0.5), rain_at([17, 3, 29], 0.5));
    }
}
