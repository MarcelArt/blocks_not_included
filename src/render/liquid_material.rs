//! The material liquid surfaces are drawn with: `StandardMaterial`, lit and textured as before,
//! with a vertex shader that glides each surface between Tick snapshots (ADR 0007) and a
//! fragment shader that shades each top triangle and drifts its texture downhill.
//!
//! Every liquid vertex carries its height a Tick ago in [`ATTRIBUTE_PREVIOUS_Y`]. Each drawn
//! Chunk has a material of its own, whose [`LiquidSurface::glide`] says when its mesh was put in
//! place and over how long to glide.

use bevy::mesh::{MeshVertexAttribute, MeshVertexBufferLayoutRef};
use bevy::pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError, VertexFormat,
};
use bevy::shader::ShaderRef;

/// The height, in the mesh's own space, that each vertex of a liquid face had one Tick ago.
pub const ATTRIBUTE_PREVIOUS_Y: MeshVertexAttribute =
    MeshVertexAttribute::new("Liquid_PreviousY", 988_540_917, VertexFormat::Float32);

/// Where the shaders read [`ATTRIBUTE_PREVIOUS_Y`]. `bevy_pbr` takes locations 0 to 7, in both
/// the forward pass and the prepass.
const PREVIOUS_Y_LOCATION: u32 = 8;

const SHADER: &str = "shaders/liquid.wesl";

pub type LiquidMaterial = ExtendedMaterial<StandardMaterial, LiquidSurface>;

#[derive(Asset, AsBindGroup, Reflect, Clone, Debug, Default)]
pub struct LiquidSurface {
    /// x: `Time::elapsed_secs_wrapped` when this Chunk's mesh was put in place; y: seconds to
    /// glide over, 0 for none.
    #[uniform(100)]
    pub glide: Vec4,
}

impl MaterialExtension for LiquidSurface {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    // Glowing liquids are opaque: their depth prepass and shadow pass must glide with them.
    fn prepass_vertex_shader() -> ShaderRef {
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
        let previous_y = layout
            .0
            .get_layout(&[ATTRIBUTE_PREVIOUS_Y.at_shader_location(PREVIOUS_Y_LOCATION)])?;
        descriptor.vertex.buffers[0]
            .attributes
            .extend(previous_y.attributes);
        Ok(())
    }
}
