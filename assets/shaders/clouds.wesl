// Gas drawn as cloud (step 50).
//
// Each volume is a box over one Chunk, drawn by its back faces and never depth-tested (see
// `CloudMaterial::specialize` in src/render/clouds.rs). For each pixel, this marches the camera's
// ray through the box, stopping at the scene, which it reads from the depth prepass. The density
// texture holds the Chunk's gas, and one Cell around it: RGB is the gas's linear colour, and A the
// cube root of its opacity per metre. Noise breaks it into slowly churning billows.

import bevy_pbr::render::{
    forward_io::VertexOutput,
    mesh_functions,
    mesh_view_bindings::{globals, view},
    view_transformations::{frag_coord_to_uv, position_ndc_to_world, uv_to_ndc},
};

@if(DEPTH_PREPASS)
import bevy_pbr::prepass::utils::prepass_depth;

@if(TONEMAP_IN_SHADER)
import bevy_core_pipeline::tonemapping::tone_mapping;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var density: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var density_sampler: sampler;
// x: light, 0–1; y: draw distance, m; z: fade, m; w: unused.
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> params: vec4<f32>;

// One Chunk across, and the texture's edge: the Chunk and one Cell around it.
const CHUNK: f32 = 32.0;
const TEXELS: f32 = 34.0;
// How far apart samples are along the ray, in metres.
const STEP: f32 = 0.5;
// Enough steps for the box's longest diagonal, 32√3 ≈ 55.4 m.
const MAX_STEPS: i32 = 112;
// How many billows there are per metre.
const BILLOW_SCALE: f32 = 0.35;

// A hash of a lattice point, from 0 to 1.
fn hash(cell: vec3<i32>) -> f32 {
    // WGSL has no precedence between `^` and `*`: each product needs its parentheses.
    var h = (bitcast<u32>(cell.x) * 0x8da6b343u)
        ^ (bitcast<u32>(cell.y) * 0xd8163841u)
        ^ (bitcast<u32>(cell.z) * 0xcb1ab31fu);
    h = (h ^ (h >> 16u)) * 0x7feb352du;
    h = (h ^ (h >> 15u)) * 0x846ca68bu;
    h = h ^ (h >> 16u);
    return f32(h) * (1.0 / 4294967295.0);
}

// Smooth value noise, from 0 to 1.
fn value_noise(p: vec3<f32>) -> f32 {
    let cell = vec3<i32>(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let x00 = mix(hash(cell), hash(cell + vec3(1, 0, 0)), u.x);
    let x10 = mix(hash(cell + vec3(0, 1, 0)), hash(cell + vec3(1, 1, 0)), u.x);
    let x01 = mix(hash(cell + vec3(0, 0, 1)), hash(cell + vec3(1, 0, 1)), u.x);
    let x11 = mix(hash(cell + vec3(0, 1, 1)), hash(cell + vec3(1, 1, 1)), u.x);
    return mix(mix(x00, x10, u.y), mix(x01, x11, u.y), u.z);
}

// How much a cloud's opacity is scaled at world position `p` at `time` seconds, where `thin` is
// from 0, deep inside a Cell's gas, to 1 at its edge. Three octaves of value noise, each drifting
// its own way so the billows churn, scale it between about 0.35 and 1.65, about 1 on average, so
// a uniform region still reads its Mass. At an edge, the lower half of the noise is cut away, so
// the edge breaks into wisps.
fn billows(p: vec3<f32>, time: f32, thin: f32) -> f32 {
    let q = p * BILLOW_SCALE;
    let n = (4.0 * value_noise(q + time * vec3(0.031, 0.017, -0.023))
        + 2.0 * value_noise(q * 2.03 + time * vec3(-0.043, 0.029, 0.037) + 17.1)
        + value_noise(q * 4.01 + time * vec3(0.061, -0.047, 0.053) + 41.7)) / 7.0;
    let cut = 0.5 * thin;
    return (0.35 + 1.3 * n) * smoothstep(cut, cut + 0.2, n);
}

// Interleaved gradient noise: a different offset for each pixel, from 0 to 1, to hide banding.
fn interleaved_gradient_noise(pixel: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(pixel, vec2(0.06711056, 0.00583715))));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let eye = view.world_position;
    let ray = normalize(in.world_position.xyz - eye);
    // The box's lowest corner, from its centre in the model matrix, so a volume moved across a
    // seam needs no change to its material.
    let world_from_local = mesh_functions::get_world_from_local(in.instance_index);
    let origin = world_from_local[3].xyz - vec3(CHUNK * 0.5);

    // t0, t1: where the ray from the eye enters and leaves [origin, origin + 32].
    let inverse = 1.0 / select(ray, vec3(1e-6), abs(ray) < vec3(1e-6));
    let a = (origin - eye) * inverse;
    let b = (origin + CHUNK - eye) * inverse;
    let near = min(a, b);
    let far = max(a, b);
    let t0 = max(max(max(near.x, near.y), near.z), 0.0);
    var t1 = min(min(min(far.x, far.y), far.z), params.y);

    // Stop at the scene: the depth prepass at this pixel, back to world space. Reversed Z: 0 is
    // infinitely far, where only the sky is.
@if(DEPTH_PREPASS) {
    let scene_depth = prepass_depth(in.position, 0u);
    if scene_depth > 0.0 {
        let ndc = vec3(uv_to_ndc(frag_coord_to_uv(in.position.xy)), scene_depth);
        t1 = min(t1, distance(eye, position_ndc_to_world(ndc)));
    }
}
    if t1 <= t0 {
        discard;
    }

    // Samples lie at the same distances along the ray in every volume, so no sample is doubled or
    // missed where two boxes meet.
    let jitter = interleaved_gradient_noise(in.position.xy);
    var t = (ceil(t0 / STEP - jitter) + jitter) * STEP;
    let time = globals.time;
    let light = params.x;
    var transmittance = 1.0;
    var color = vec3(0.0);
    for (var i = 0; i < MAX_STEPS && t < t1 && transmittance > 0.01; i++) {
        let p = eye + ray * t;
        let local = p - origin + 1.0;
        let texel = textureSampleLevel(density, density_sampler, local / TEXELS, 0.0);
        if texel.a > 0.0 {
            // The Cell the sample is in, unfiltered: where filtering has thinned it, near an
            // edge, the billows erode harder.
            // A sample in a transparent Cell, lit only by its neighbour, is all edge.
            let own = textureLoad(density, vec3<i32>(clamp(floor(local), vec3(0.0), vec3(TEXELS - 1.0))), 0).a;
            let thin = select(1.0 - clamp(texel.a / own, 0.0, 1.0), 1.0, own <= 0.0);
            var opacity = texel.a * texel.a * texel.a; // per metre
            opacity *= billows(p, time, thin);
            // Draw distance fade.
            opacity *= 1.0 - smoothstep(params.y - params.z, params.y, t);
            let step_alpha = 1.0 - pow(1.0 - min(opacity, 0.99), STEP);
            color += transmittance * step_alpha * texel.rgb * light;
            transmittance *= 1.0 - step_alpha;
        }
        t += STEP;
    }
    let alpha = 1.0 - transmittance;
    if alpha < 1.0 / 512.0 {
        discard;
    }

    // Tone mapping works on colour that isn't premultiplied, as for every other material.
@if(TONEMAP_IN_SHADER) {
    let mapped = tone_mapping(vec4(color / alpha, 1.0), view.color_grading).rgb;
    color = mapped * alpha;
}
    return vec4(color, alpha); // premultiplied
}
