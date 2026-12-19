// Liquid surfaces glide from the height they had a Tick ago to their height now (ADR 0007).
//
// Both entry points are `bevy_pbr`'s own mesh vertex shaders for the forward pass and the
// prepass (render/mesh.wesl and prepass/prepass.wesl), less morph targets and skinning, which a
// Chunk's mesh never has. Each changes the y of a vertex's local position before it is taken into
// world space, and the forward pass keeps side faces' texture in step. The prepass draws the
// depth and shadows of opaque, glowing liquids such as Magma, so they glide with them.

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
@else
import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex},
    mesh_view_bindings::globals,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    pbr_types,
};

@if(!PREPASS_PIPELINE && VISIBILITY_RANGE_DITHER)
import bevy_pbr::render::pbr_functions::visibility_range_dither;

@if(!PREPASS_PIPELINE && MATERIAL_OIT_ENABLED)
import bevy_core_pipeline::oit::draw::oit_draw;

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

// StandardMaterial's forward shading, with the actual gliding triangle's normal and UVs.
@if(!PREPASS_PIPELINE)
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var shifted = in;
@if(VERTEX_NORMALS) {
    // The fan shares five vertices, so recover each triangle's own normal from its positions.
    let face = cross(dpdx(in.world_position.xyz), dpdy(in.world_position.xyz));
    if in.world_normal.y > 0.0 {
        let outward = select(-face, face, dot(face, in.world_normal) > 0.0);
        shifted.world_normal = normalize(outward);
    }
}
@if(VERTEX_UVS_A && VERTEX_UVS_B) {
    let row = in.uv.y * ATLAS_ROWS;
    if row < FLAT_ROW && any(in.uv_b != vec2<f32>(0.0)) {
        let base = floor(row / 2.0) * 2.0;
        // Sample upstream so the pattern moves downhill. The sampler repeats u and each
        // artwork row repeats within its own pair of atlas rows along v.
        let offset = in.uv_b * globals.time;
        let v = fract(row - base - offset.y);
        shifted.uv = vec2(in.uv.x - offset.x, (base + v) / ATLAS_ROWS);
    }
}
@if(VISIBILITY_RANGE_DITHER)
    visibility_range_dither(in.position, in.visibility_range_dither);

    var pbr_input = pbr_input_from_standard_material(shifted, is_front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags, pbr_input.material.alpha_cutoff, pbr_input.material.base_color
    );

    var out: FragmentOutput;
    if (pbr_input.material.flags & pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        out.color = apply_pbr_lighting(pbr_input);
    } else {
        out.color = pbr_input.material.base_color;
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);

@if(MATERIAL_OIT_ENABLED) {
    let alpha_mode = pbr_input.material.flags & pbr_types::STANDARD_MATERIAL_FLAGS_ALPHA_MODE_RESERVED_BITS;
    if alpha_mode == pbr_types::STANDARD_MATERIAL_FLAGS_ALPHA_MODE_BLEND {
        oit_draw(in.position, vec4(out.color.rgb * out.color.a, out.color.a));
        discard;
    }
    if alpha_mode == pbr_types::STANDARD_MATERIAL_FLAGS_ALPHA_MODE_PREMULTIPLIED
        || alpha_mode == pbr_types::STANDARD_MATERIAL_FLAGS_ALPHA_MODE_ADD {
        oit_draw(in.position, out.color);
        discard;
    }
}
    return out;
}
