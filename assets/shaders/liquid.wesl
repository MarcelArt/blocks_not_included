// Liquid surfaces glide from the height they had a Tick ago to their height now (ADR 0007).
//
// Both entry points are `bevy_pbr`'s own mesh vertex shaders for the forward pass and the
// prepass (render/mesh.wesl and prepass/prepass.wesl), less morph targets and skinning, which a
// Chunk's mesh never has. Each changes the y of a vertex's local position before it is taken into
// world space, and the forward pass keeps side faces' texture in step. The prepass draws Magma's
// depth and its shadows, so they glide with it.

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
@else
import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    mesh_view_bindings::globals,
};

import bevy_pbr::render::{
    mesh_functions,
    view_transformations::position_world_to_clip,
};
import bevy_render::globals::Globals;

// The prepass binds the same globals as the forward pass, but at binding 1 of its view group,
// and `bevy_pbr` declares no variable for them there.
@if(PREPASS_PIPELINE)
@group(0) @binding(1) var<uniform> globals: Globals;

struct LiquidSurface {
    // x: `globals.time` when this Chunk's mesh was put in place; y: seconds to glide over, 0 for
    // none.
    glide: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100)
var<uniform> liquid_surface: LiquidSurface;

// How many rows liquids.png has, and the first of the flat-colour row: see `LiquidTile::uv` in
// src/render/fluids.rs.
const ATLAS_ROWS: f32 = 5.0;
const FLAT_ROW: f32 = 4.0;

// The height to draw a vertex at: from where it stood a Tick ago to where it stands now, over
// the glide. If `globals.time` wraps, once an hour, past the glide's start, it shows where the
// surface stood a Tick ago for at most one frame.
fn glided_y(previous_y: f32, y: f32) -> f32 {
    let glide = liquid_surface.glide;
    let progress = select(1.0, clamp((globals.time - glide.x) / glide.y, 0.0, 1.0), glide.y > 0.0);
    return mix(previous_y, y, progress);
}

@if(PREPASS_PIPELINE)
@vertex
fn vertex(vertex_in: Vertex, @location(8) previous_y: f32) -> VertexOutput {
    var out: VertexOutput;
    var vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    vertex.position.y = glided_y(previous_y, vertex.position.y);

    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    out.world_position = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
    out.position = position_world_to_clip(out.world_position.xyz);
@if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0); // Clamp depth to avoid clipping
}

@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;

@if(NORMAL_PREPASS_OR_DEFERRED_PREPASS) {
@if(VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex_in.instance_index);
@if(VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(world_from_local, vertex.tangent, vertex_in.instance_index);
}

@if(VERTEX_COLORS)
    out.color = vertex.color;

    // Motion vectors see only the Chunk's own motion: the glide is taken to stand still between
    // frames.
@if(MOTION_VECTOR_PREPASS) {
    let previous_world_from_local = mesh_functions::get_previous_world_from_local(vertex_in.instance_index);
    out.previous_world_position = mesh_functions::mesh_position_local_to_world(previous_world_from_local, vec4<f32>(vertex.position, 1.0));
}

@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(vertex_in.instance_index, world_from_local[3]);

    return out;
}

@else
@vertex
fn vertex(vertex_in: Vertex, @location(8) previous_y: f32) -> VertexOutput {
    var out: VertexOutput;
    var vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let y = glided_y(previous_y, vertex.position.y);
    // A side face's texture stays put on its Cell as the face glides, one atlas row per metre up
    // from the Cell's floor, rather than stretching the part it shows now over the face. The
    // flat-colour row has no texture to keep.
@if(VERTEX_UVS_A && VERTEX_NORMALS) {
    if vertex.normal.y == 0.0 && vertex.uv.y * ATLAS_ROWS < FLAT_ROW {
        vertex.uv.y += (y - vertex.position.y) / ATLAS_ROWS;
    }
}
    vertex.position.y = y;

    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
@if(VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex_in.instance_index);
    out.world_position = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
    out.position = position_world_to_clip(out.world_position.xyz);

@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;
@if(VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(world_from_local, vertex.tangent, vertex_in.instance_index);
@if(VERTEX_COLORS)
    out.color = vertex.color;
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(vertex_in.instance_index, world_from_local[3]);

    return out;
}
