// What stands between the eye and the view: the visor (and the station's windows) that turn dark
// before the star, the star's corona and rays, then the image as the player set it.

#import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput

struct Lens {
    // Where the star is on the view's plane (one unit ahead; x right, y up), its radius there, and
    // whether it is ahead at all.
    star: vec4<f32>,
    // Its colour, and how strong its glare is.
    color: vec4<f32>,
    // Half the width and half the height of the view's plane, the time, how dark the visor is.
    view: vec4<f32>,
    // Brightness, contrast, gamma, saturation.
    grade: vec4<f32>,
    // Warmth, vignette, chromatic fringe, grain.
    film: vec4<f32>,
    // Which colours are told apart badly, and what the visor lets through: far from the star, near it.
    sight: vec4<f32>,
}

@group(0) @binding(0) var screen: texture_2d<f32>;
@group(0) @binding(1) var screen_sampler: sampler;
@group(0) @binding(2) var<uniform> lens: Lens;

fn at(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(screen, screen_sampler, uv, 0.0).rgb;
}

fn to_uv(p: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(p.x / lens.view.x, -p.y / lens.view.y) * 0.5 + 0.5;
}

// How much of the star's disc shows at a point of it: nothing else is nearly as bright.
fn bare(p: vec2<f32>) -> f32 {
    let uv = to_uv(p);
    if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) {
        return 0.0;
    }
    let c = at(uv);
    return smoothstep(4.0, 8.0, max(c.r, max(c.g, c.b)));
}

fn star_seen(s: vec2<f32>, radius: f32) -> f32 {
    let r = radius * 0.6;
    let d = r * 0.707;
    return (bare(s) * 2.0
        + bare(s + vec2<f32>(r, 0.0)) + bare(s - vec2<f32>(r, 0.0))
        + bare(s + vec2<f32>(0.0, r)) + bare(s - vec2<f32>(0.0, r))
        + bare(s + vec2<f32>(d, d)) + bare(s - vec2<f32>(d, d))
        + bare(s + vec2<f32>(d, -d)) + bare(s - vec2<f32>(d, -d))) / 10.0;
}

fn noise(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(12.9898, 78.233))) * 43758.5453);
}

fn bump(x: f32, middle: f32, width: f32) -> f32 {
    let t = (x - middle) / width;
    return exp(-t * t);
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let off = uv - 0.5;
    var color = at(uv);
    if lens.film.z > 0.0 {
        let shift = off * dot(off, off) * lens.film.z;
        color.r = at(uv + shift).r;
        color.b = at(uv - shift).b;
    }

    if lens.star.w > 0.0 {
        let p = vec2<f32>(off.x, -off.y) * 2.0 * lens.view.xy;
        let s = lens.star.xy;
        let radius = lens.star.z;
        let seen = star_seen(s, radius);
        // The visor: never less dark than the star is bare.
        let dark = max(lens.view.w, smoothstep(0.0, 0.3, seen));
        let d = distance(p, s);
        let beyond = max(d - radius, 0.0);
        let near = exp(-beyond / (0.24 + radius * 0.6));
        let through = mix(lens.sight.y, lens.sight.z, near);
        let tint = mix(vec3<f32>(1.0), vec3<f32>(1.0, 0.95, 0.84), dark);
        color *= mix(1.0, through, dark) * tint;

        // The corona: however far, the star is never less than a small bright disc.
        let core = max(radius, 0.0095);
        let out = max(d - core * 0.8, 0.0) / core;
        let way = p - s;
        let a = atan2(way.y, way.x + 1e-6);
        let time = lens.view.z;
        let curl = sin(a * 4.0 + time * 0.05) * 1.7;
        let wisps = 0.62 + 0.23 * sin(a * 9.0 + curl) + 0.15 * sin(a * 17.0 - curl * 2.0 - time * 0.08);
        let corona = exp(-out * 0.55) * 0.95 + wisps * exp(-out * 0.13) * 0.42;
        let rays = pow(abs(cos(a * 3.0 + 0.26)), 90.0) * exp(-out * 0.075) * 0.3;
        let veil = 0.16 * exp(-d * 5.0) + 0.05 * exp(-d * 1.8);
        let rainbow = vec3<f32>(bump(d, 0.372, 0.016), bump(d, 0.36, 0.018), bump(d, 0.348, 0.016)) * 0.018;
        let glare = lens.color.rgb * (corona + rays + veil) + rainbow;
        // Great and near, the star's own face is to be seen, not its glare.
        let great = smoothstep(0.012, 0.04, radius);
        let face = (1.0 - smoothstep(radius * 0.98, radius * 1.02, d)) * great;
        color += glare * lens.color.w * seen * (1.0 - face);
        // The small disc itself, whatever the strength of the glare.
        let disc = (1.0 - smoothstep(core * 0.75, core * 1.05, d)) * (1.0 - great);
        color = mix(color, vec3<f32>(0.4) + lens.color.rgb * 0.7, disc * seen);
    }

    // The image as the player set it.
    color = max(color, vec3<f32>(0.0)) * lens.grade.x;
    if lens.grade.y != 1.0 {
        color = max((color - 0.18) * lens.grade.y + 0.18, vec3<f32>(0.0));
    }
    if lens.grade.z != 1.0 {
        color = pow(color, vec3<f32>(1.0 / lens.grade.z));
    }
    let grey = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
    color = max(mix(vec3<f32>(grey), color, lens.grade.w), vec3<f32>(0.0));
    color *= vec3<f32>(1.0 + lens.film.x * 0.16, 1.0 + lens.film.x * 0.02, 1.0 - lens.film.x * 0.2);
    if lens.sight.x > 0.5 {
        // What is lost to the eye is moved to the colours it tells apart.
        let c = min(color, vec3<f32>(1.0));
        if lens.sight.x < 1.5 {
            let lost = c.r - (0.567 * c.r + 0.433 * c.g);
            color += vec3<f32>(0.0, 0.7 * lost, 0.7 * lost);
        } else if lens.sight.x < 2.5 {
            let lost = c.r - (0.625 * c.r + 0.375 * c.g);
            color += vec3<f32>(0.0, 0.7 * lost, 0.7 * lost);
        } else {
            let lost = c.b - (0.475 * c.g + 0.525 * c.b);
            color += vec3<f32>(0.7 * lost, 0.7 * lost, 0.0);
        }
        color = max(color, vec3<f32>(0.0));
    }
    if lens.film.y > 0.0 {
        color *= 1.0 - lens.film.y * smoothstep(0.1, 0.55, dot(off, off) * 1.3);
    }
    if lens.film.w > 0.0 {
        let grain = noise(uv * 913.0 + fract(lens.view.z) * 7.0) - 0.5;
        color = max(color + grain * lens.film.w * (0.02 + sqrt(min(grey, 1.0)) * 0.1), vec3<f32>(0.0));
    }
    return vec4<f32>(color, 1.0);
}
