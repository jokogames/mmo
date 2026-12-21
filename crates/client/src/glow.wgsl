// The glow of the Milky Way's uncatalogued stars, from a map worked out from the model of the
// galaxy (`mmo_protocol::milkyway`), in the game's frame: u the longitude about +y from +x toward
// −z, v from +y down to −y. The map holds square roots, taken back a little less than squared (faint glows stay seen); it is somewhat desaturated, as the
// eye sees faint light.

#import bevy_pbr::forward_io::VertexOutput
#import bevy_pbr::mesh_view_bindings::view

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var map: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var map_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var<uniform> light: vec4<f32>;

const PI: f32 = 3.14159265;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let d = normalize(in.world_position.xyz - view.world_position);
    let u = fract(atan2(-d.z, d.x) / (2.0 * PI));
    let v = acos(clamp(d.y, -1.0, 1.0)) / PI;
    let s = textureSampleLevel(map, map_sampler, vec2<f32>(u, v), 0.0).rgb;
    let c = pow(s, vec3<f32>(1.6));
    let grey = dot(c, vec3<f32>(0.3, 0.5, 0.2));
    return vec4<f32>(mix(vec3<f32>(grey), c, 0.45) * light.x, 1.0);
}
