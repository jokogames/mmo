// An atmosphere seen through: along the view ray, through a shell of air thinning with height,
// the starlight scattered toward the eye, and how much of what lies behind the air dims.
//
// Everything is measured from the ray's nearest point to the planet's centre: the numbers stay
// small and precise even when the planet is astronomical units away.

#import bevy_pbr::forward_io::VertexOutput
#import bevy_pbr::mesh_view_bindings::view

struct Atmosphere {
    // xyz: the planet's centre (in the scene), w: the ground's radius.
    center: vec4<f32>,
    // rgb: what colour the air scatters, a: how strongly.
    color: vec4<f32>,
    // xyz: toward the star, w: the radius of the top of the air.
    sun: vec4<f32>,
    // x: scale height (the air thins by e every x metres), y: 0 for the outer shell (drawn
    // while the camera is outside the air), 1 for the inner one (drawn while it is inside).
    shape: vec4<f32>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> air: Atmosphere;

const STEPS: i32 = 12;
// Optical depth per scale height of air at the ground.
const THICKNESS: f32 = 0.3;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let eye = view.world_position;
    let ray = normalize(in.world_position.xyz - eye);
    let from_center = eye - air.center.xyz;
    let ground = air.center.w;
    let top = air.sun.w;
    let height = air.shape.x;

    // One shell or the other, never both.
    let inside = dot(from_center, from_center) < top * top;
    if (inside != (air.shape.y > 0.5)) {
        discard;
    }

    let b = dot(from_center, ray);
    let nearest = from_center - ray * b;
    let d2 = dot(nearest, nearest);
    if (d2 >= top * top) {
        discard;
    }
    let half_chord = sqrt(top * top - d2);
    // Along the ray from its nearest point: the eye is at b (negative while that point is
    // ahead); the air spans the chord, stopped by the ground where the ray meets it.
    let start = max(-half_chord, b);
    var end = half_chord;
    if (d2 < ground * ground && b < 0.0) {
        let met = -sqrt(ground * ground - d2);
        // (Standing lower than the sea's level, the ground drawn is what stops it.)
        if (met > start) {
            end = met;
        }
    }
    if (end <= start) {
        discard;
    }

    let step = (end - start) / f32(STEPS);
    var depth = 0.0;
    var light = 0.0;
    for (var i = 0; i < STEPS; i++) {
        let s = start + (f32(i) + 0.5) * step;
        let at = nearest + ray * s;
        let r = length(at);
        let density = exp(-max(r - ground, 0.0) / height);
        let here = density * step / height * THICKNESS;
        // Lit where the star is above the horizon, softly across the terminator.
        let lit = smoothstep(-0.18, 0.22, dot(at / r, air.sun.xyz));
        light += lit * here * exp(-depth);
        depth += here;
    }

    // Light scattered forward glows around the star, seen through the limb.
    let forward = pow(max(dot(ray, air.sun.xyz), 0.0), 10.0) * 0.7;
    var glow = air.color.rgb * air.color.a * light * (1.0 + forward);
    var veil = (1.0 - exp(-depth)) * 0.65;
    // Deep in it by day, the sky is a colour of its own and hides the stars, as a true one does;
    // coming down, it closes in little by little.
    if (inside) {
        let up = length(from_center) - ground;
        let deep = 1.0 - smoothstep(0.0, height * 4.0, up);
        let day = clamp(light / max(1.0 - exp(-depth), 1e-4), 0.0, 1.0);
        // (Long before the sun is high, the stars are gone.)
        let closed = (1.0 - exp(-depth * 14.0)) * smoothstep(0.02, 0.45, day);
        let sky = air.color.rgb * closed * (0.55 + 0.45 * exp(-depth * 0.5)) * (1.0 + forward);
        glow = mix(glow, sky, deep * day);
        veil = mix(veil, max(veil, closed), deep);
    }
    // Premultiplied: the glow is added, what lies behind dims by the veil.
    return vec4<f32>(glow, veil);
}
