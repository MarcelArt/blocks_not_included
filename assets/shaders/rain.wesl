// Falling liquid drawn as rain (step 47).
//
// The mesh holds each streak as a vertical line through its Cell. This vertex shader widens it
// into a quad turned about the vertical axis to face the camera, and scrolls the streak texture
// down it. It is `bevy_pbr`'s own forward vertex shader (render/mesh.wesl), less morph targets
// and skinning, which a Chunk's mesh never has. Rain is translucent and casts no shadow, so it is
// never drawn in a prepass.

import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    mesh_functions,
    mesh_view_bindings::{globals, view},
    view_transformations::position_world_to_clip,
};

// rain.png holds four density bands side by side, each 64 px tall at 32 px per metre: one
// repeat per 2 m. See `push_rain` in src/render/rain.rs.
const BANDS: f32 = 4.0;
const REPEAT_M: f32 = 2.0;
// How fast the streaks scroll down. Over the hour after which `globals.time` wraps, they scroll
// a whole number of repeats, so the wrap doesn't show.
const FALL_M_PER_S: f32 = 8.0;

// `rain`: (side, width_m, scroll_phase_m, band), as `ATTRIBUTE_RAIN` describes.
@vertex
fn vertex(vertex_in: Vertex, @location(8) rain: vec4<f32>) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    // A point on the streak's axis, in world space, so stacked streaks in neighbouring Chunks
    // scroll as one stream.
    let axis = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0)).xyz;

    // Turn the streak about the vertical axis to face the camera. Side +1 goes to the camera's
    // right, so the triangles wind counter-clockwise towards it and the texture isn't mirrored.
    var to_camera = view.world_position.xz - axis.xz;
    if dot(to_camera, to_camera) < 1e-8 {
        // Right on the axis: any way will do.
        to_camera = vec2<f32>(0.0, 1.0);
    }
    to_camera = normalize(to_camera);
    let right = vec3<f32>(to_camera.y, 0.0, -to_camera.x);
    out.world_position = vec4<f32>(axis + right * rain.x * 0.5 * rain.y, 1.0);
    out.position = position_world_to_clip(out.world_position.xyz);

@if(VERTEX_NORMALS)
    out.world_normal = vec3<f32>(to_camera.x, 0.0, to_camera.y);

    // Across the streak, its band of the texture, left to right. Up it, one repeat per 2 m,
    // upright, moving down as time passes; `v` is linear in y, so it interpolates correctly.
@if(VERTEX_UVS_A)
    out.uv = vec2<f32>(
        (rain.w + rain.x * 0.5 + 0.5) / BANDS,
        -(axis.y + globals.time * FALL_M_PER_S + rain.z) / REPEAT_M,
    );
@if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;
@if(VERTEX_COLORS)
    out.color = vertex.color;
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(vertex_in.instance_index, world_from_local[3]);

    return out;
}
