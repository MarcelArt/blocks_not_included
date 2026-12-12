// Gas drawn as cloud (step 50).
//
// Each volume is a box over one Chunk, drawn by its back faces and never depth-tested (see
// `CloudMaterial::specialize` in src/render/clouds.rs). For each pixel, this marches the camera's
// ray through the box, stopping at the scene, which it reads from the depth prepass. The density
// texture holds the Chunk's gas, and one Cell around it: RGB is the gas's linear colour, and A the
// cube root of its opacity per metre. Noise breaks it into slowly churning billows.
//
// Gas is seen to move (step 51). The `previous` texture holds the Chunk's gas a Tick ago, and the
// density blends from it to now over the glide, as liquid surfaces do (liquid.wesl). The `drift`
// texture holds which way, and how fast, the gas in each Cell drifts, and carries the billows
// along with it, as a flow map.
//
// The view's fog, of the fluid the eyes are in (step 52), fogs each cloud as it fogs everything
// else, at the distance of the cloud's nearest sample.
//
// A faint cloud (step 54), at most 0.2% opaque per metre now and a Tick ago, is marched in long
// steps, without billows or drift: in a haze that faint they can't be seen, and a view filled
// with it would otherwise march every pixel through the whole reach in short steps.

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

@if(DISTANCE_FOG)
import bevy_pbr::render::{
    fog::{atmospheric_fog, exponential_fog, exponential_squared_fog, linear_fog},
    mesh_view_bindings::fog,
    mesh_view_types::{
        FOG_MODE_ATMOSPHERIC, FOG_MODE_EXPONENTIAL, FOG_MODE_EXPONENTIAL_SQUARED, FOG_MODE_LINEAR,
    },
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var density: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var density_sampler: sampler;
// x: light, 0–1; y: draw distance, m; z: fade, m; w: unused.
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> params: vec4<f32>;
// The density a Tick ago: the same texture as `density` when nothing changed.
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var previous: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var previous_sampler: sampler;
// Each Cell's drift, each axis from −1.5..1.5 m/s mapped to 0..1; A unused.
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var drift: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var drift_sampler: sampler;
// x: `globals.time` when these textures were put in place; y: seconds to blend over, 0 for none.
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var<uniform> glide: vec4<f32>;
// x: metres between samples, 0.5, or 4 for a faint cloud; y: 1 to billow and drift, 0 for a faint
// cloud; z, w unused. `march_for` in src/render/clouds.rs.
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var<uniform> march: vec4<f32>;

// One Chunk across, and the texture's edge: the Chunk and one Cell around it.
const CHUNK: f32 = 32.0;
const TEXELS: f32 = 34.0;
// Enough steps of 0.5 m for the box's longest diagonal, 32√3 ≈ 55.4 m. A faint cloud's 4 m steps
// need at most 14.
const MAX_STEPS: i32 = 112;
// How many billows there are per metre.
const BILLOW_SCALE: f32 = 0.35;
// The fastest drift, m/s: `MAX_DRIFT` in src/render/clouds.rs.
const MAX_DRIFT: f32 = 1.5;
// How often, in seconds, each of the flow map's two copies of the billows jumps back.
const DRIFT_PERIOD: f32 = 2.0;
// Slower drifts than this, in m/s, are taken as still: one byte of a drift texel is 0.012 m/s,
// and still gas is stored as 128, 0.006 m/s.
const STILL_DRIFT: f32 = 0.02;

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

// The billows at `p`, carried along by a drift of `v` m/s: a flow map. Two copies of the billows
// slide along `v`, half a period apart, and each jumps back to where it started once a period.
// Each is weighted out as it jumps, so no jump shows, and neither is carried so far that the noise
// stretches endlessly where the drift varies. Still gas only churns.
fn drifting_billows(p: vec3<f32>, v: vec3<f32>, time: f32, thin: f32) -> f32 {
    if all(abs(v) < vec3(STILL_DRIFT)) {
        return billows(p, time, thin);
    }
    let phase_a = fract(time / DRIFT_PERIOD);
    let phase_b = fract(time / DRIFT_PERIOD + 0.5);
    // 1 as phase_a's copy jumps back, so it is hidden then.
    let weight = abs(phase_a * 2.0 - 1.0);
    return mix(
        billows(p - v * (phase_a * DRIFT_PERIOD), time, thin),
        billows(p - v * (phase_b * DRIFT_PERIOD), time, thin),
        weight
    );
}

// How far the blend from a Tick ago to now has gone, from 0 to 1, as in liquid.wesl. If
// `globals.time` wraps, once an hour, past the blend's start, it shows a Tick ago for at most
// one frame.
fn glide_progress(time: f32) -> f32 {
    return select(1.0, clamp((time - glide.x) / glide.y, 0.0, 1.0), glide.y > 0.0);
}

// The gas at `uvw`, `progress` of the way from a Tick ago to now. The cube root of the opacity
// blends, and is cubed later, so opacity eases rather than jumps. Colour blends by how much of
// each side is there, so gas fading in or out, from or to a transparent side, keeps its own.
fn blended(uvw: vec3<f32>, progress: f32) -> vec4<f32> {
    let before = textureSampleLevel(previous, previous_sampler, uvw, 0.0);
    let now = textureSampleLevel(density, density_sampler, uvw, 0.0);
    let weight_before = before.a * (1.0 - progress);
    let weight_now = now.a * progress;
    let rgb = (before.rgb * weight_before + now.rgb * weight_now)
        / max(weight_before + weight_now, 1e-6);
    return vec4(rgb, mix(before.a, now.a, progress));
}

// `color`, which isn't premultiplied, seen through the view's fog from `distance` metres away:
// the formula of `apply_fog` in bevy_pbr::pbr_functions, without its glow toward the sun, which
// the view fog turns off. That module would bring StandardMaterial's own bindings with it.
@if(DISTANCE_FOG)
fn fogged(color: vec3<f32>, distance: f32) -> vec3<f32> {
    let input = vec4(color, 1.0);
    let no_glow = vec3(0.0);
    if fog.mode == FOG_MODE_LINEAR {
        return linear_fog(fog, input, distance, no_glow).rgb;
    } else if fog.mode == FOG_MODE_EXPONENTIAL {
        return exponential_fog(fog, input, distance, no_glow).rgb;
    } else if fog.mode == FOG_MODE_EXPONENTIAL_SQUARED {
        return exponential_squared_fog(fog, input, distance, no_glow).rgb;
    } else if fog.mode == FOG_MODE_ATMOSPHERIC {
        return atmospheric_fog(fog, input, distance, no_glow).rgb;
    }
    return color;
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

    // How far apart samples are along the ray, in metres. `march` is the same for every fragment
    // of a draw, so every branch on it is uniform.
    let step = march.x;
    let billowing = march.y > 0.5;
    // Samples lie on a lattice fixed along the ray, so no sample is doubled or missed where two
    // boxes that step alike meet. Where a faint box meets a full one, each counts at most one
    // step more or less of its own segment: at 4 m and 0.2% per metre, at most 0.8% opacity.
    let jitter = interleaved_gradient_noise(in.position.xy);
    var t = (ceil(t0 / step - jitter) + jitter) * step;
    let time = globals.time;
    let light = params.x;
    let progress = glide_progress(time);
    var transmittance = 1.0;
    var color = vec3(0.0);
    // How far away the nearest sample that shows is, where the fog is taken.
    var nearest = t1;
    for (var i = 0; i < MAX_STEPS && t < t1 && transmittance > 0.01; i++) {
        let p = eye + ray * t;
        let local = p - origin + 1.0;
        let uvw = local / TEXELS;
        let texel = blended(uvw, progress);
        if texel.a > 0.0 {
            var opacity = texel.a * texel.a * texel.a; // per metre
            if billowing {
                // The Cell the sample is in, unfiltered: where filtering has thinned it, near an
                // edge, the billows erode harder.
                // A sample in a transparent Cell, lit only by its neighbour, is all edge.
                let cell = vec3<i32>(clamp(floor(local), vec3(0.0), vec3(TEXELS - 1.0)));
                let own = mix(textureLoad(previous, cell, 0).a, textureLoad(density, cell, 0).a, progress);
                let thin = select(1.0 - clamp(texel.a / own, 0.0, 1.0), 1.0, own <= 0.0);
                let v = (textureSampleLevel(drift, drift_sampler, uvw, 0.0).xyz * 2.0 - 1.0) * MAX_DRIFT;
                opacity *= drifting_billows(p, v, time, thin);
            }
            // Draw distance fade.
            opacity *= 1.0 - smoothstep(params.y - params.z, params.y, t);
            let step_alpha = 1.0 - pow(1.0 - min(opacity, 0.99), step);
            if step_alpha > 0.0 {
                nearest = min(nearest, t);
            }
            color += transmittance * step_alpha * texel.rgb * light;
            transmittance *= 1.0 - step_alpha;
        }
        t += step;
    }
    let alpha = 1.0 - transmittance;
    if alpha < 1.0 / 512.0 {
        discard;
    }

    // Fog and tone mapping work on colour that isn't premultiplied, as for every other material.
    var straight = color / alpha;
@if(DISTANCE_FOG) {
    straight = fogged(straight, nearest);
}
@if(TONEMAP_IN_SHADER) {
    straight = tone_mapping(vec4(straight, 1.0), view.color_grading).rgb;
}
    return vec4(straight * alpha, alpha); // premultiplied
}
