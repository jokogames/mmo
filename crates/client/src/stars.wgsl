// The stars of the sky: each a small square, all its corners at the star's place on the sky's
// sphere, opened on screen to the size its light deserves and drawn as a soft point.
//
// A star's light is 10^(-0.4 (m - m1)) times that of a star of magnitude m1 (`light.y`), drawn as
// one pixel. The point grows slowly with its light (as the eye and a camera see bright stars
// larger), and what does not go into its size goes into its brightness, so the light a star sends
// stays its own; the brightest overflow into the bloom.

#import bevy_pbr::mesh_functions::{get_world_from_local, mesh_position_local_to_clip}
#import bevy_pbr::mesh_view_bindings::view

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> light: vec4<f32>;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(2) corner: vec2<f32>,
    @location(5) star: vec4<f32>,
};

struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) corner: vec2<f32>,
    @location(1) color: vec3<f32>,
};

@vertex
fn vertex(v: Vertex) -> Out {
    var out: Out;
    let world_from_local = get_world_from_local(v.instance_index);
    var clip = mesh_position_local_to_clip(world_from_local, vec4<f32>(v.position, 1.0));
    let flux = pow(10.0, -0.4 * (v.star.w - light.y)) * light.x;
    // Pixels from the centre to the square's edge; the point's own falloff fits within.
    let radius = clamp(1.6 * pow(max(flux, 1e-6), 0.2), 1.6, 9.0);
    let peak = flux * 2.6 / (radius * radius);
    clip = vec4<f32>(clip.xy + v.corner * radius * 2.0 / view.viewport.zw * clip.w, clip.zw);
    out.clip = clip;
    out.corner = v.corner;
    out.color = v.star.rgb * min(peak, 40.0);
    return out;
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
    let r2 = dot(in.corner, in.corner);
    let glow = exp(-5.0 * r2) * step(r2, 1.0);
    return vec4<f32>(in.color * glow, 0.0);
}
