// The rarer things of the sky, each followed along the view ray in the space round it, measured in
// its own radius (its centre at 0): a black hole, whose gravity bends the light of its disc round
// it; a supernova's shell flying out; the clouds dead stars leave, seen from outside or within.

#import bevy_pbr::forward_io::VertexOutput
#import bevy_pbr::mesh_view_bindings::view

struct Astro {
    // xyz: its centre (in the scene), w: the metres its unit of length is.
    center: vec4<f32>,
    // rgb: its colour, a: how bright.
    color: vec4<f32>,
    // x: what it is (0: a black hole, 1: a supernova, 2: a remnant, 3: a pulsar's cloud, 4: a
    // planetary nebula), y: the time, z: whether matter falls into the hole, w: its own seed.
    kind: vec4<f32>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> astro: Astro;

fn hash(p: vec3<f32>) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.zyx + 31.32);
    return fract((q.x + q.y) * q.z);
}

fn noise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(hash(i), hash(i + vec3(1.0, 0.0, 0.0)), u.x);
    let b = mix(hash(i + vec3(0.0, 1.0, 0.0)), hash(i + vec3(1.0, 1.0, 0.0)), u.x);
    let c = mix(hash(i + vec3(0.0, 0.0, 1.0)), hash(i + vec3(1.0, 0.0, 1.0)), u.x);
    let d = mix(hash(i + vec3(0.0, 1.0, 1.0)), hash(i + vec3(1.0, 1.0, 1.0)), u.x);
    return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}

fn clouds(p: vec3<f32>) -> f32 {
    return noise(p) * 0.55 + noise(p * 2.3 + 7.1) * 0.3 + noise(p * 5.1 + 3.7) * 0.15;
}

// Bright where the noise crosses its middle: threads.
fn threads(p: vec3<f32>) -> f32 {
    let n = 1.0 - abs(clouds(p) * 2.0 - 1.0);
    return pow(n, 9.0);
}

const INNER: f32 = 3.0;
const OUTER: f32 = 13.0;

// The light of the disc where a ray crosses it, and how much it hides.
fn disc(p: vec3<f32>, way: vec3<f32>) -> vec4<f32> {
    let r = length(p.xz);
    if (r < INNER || r > OUTER) {
        return vec4(0.0);
    }
    let turn = atan2(p.z, p.x);
    // Matter nearer the hole goes round faster.
    let speed = 1.6 / pow(r / INNER, 1.5);
    let a = turn - astro.kind.y * speed * 0.35;
    let streaks = noise(vec3(r * 5.0, cos(a) * 3.0, sin(a) * 3.0)) * 0.6
        + noise(vec3(r * 14.0, cos(a) * 5.0 + 9.0, sin(a) * 5.0)) * 0.4;
    let edge = smoothstep(INNER, INNER + 0.5, r) * (1.0 - smoothstep(OUTER * 0.55, OUTER, r));
    let heat = pow(INNER / r, 1.1);
    // Brighter on the side that comes toward the eye, dimmer on the other.
    let along = normalize(vec3(-p.z, 0.0, p.x));
    let doppler = pow(1.0 - 0.52 * sqrt(INNER / r) * dot(along, way), 3.0);
    let color = mix(astro.color.rgb * vec3(1.0, 0.6, 0.35), vec3(1.0, 0.93, 0.85), clamp(heat * 1.1 - 0.1, 0.0, 1.0));
    let dense = edge * (0.35 + 0.9 * streaks);
    return vec4(color * dense * heat * doppler * astro.color.a, clamp(dense * 0.95, 0.0, 1.0));
}

fn hole(eye: vec3<f32>, ray: vec3<f32>) -> vec4<f32> {
    let reach = 16.0;
    // From where the ray comes near.
    let b = dot(eye, ray);
    let miss = dot(eye, eye) - b * b;
    if (miss > reach * reach || (b > 0.0 && dot(eye, eye) > reach * reach)) {
        return vec4(0.0);
    }
    var start = 0.0;
    if (dot(eye, eye) > reach * reach) {
        start = -b - sqrt(reach * reach - miss);
    }
    var p = eye + ray * start;
    var v = ray;
    let h = cross(p, v);
    let h2 = dot(h, h);
    var light = vec3(0.0);
    var left = 1.0;
    var nearest = 100.0;
    for (var i = 0; i < 110; i++) {
        let r = length(p);
        if (r < 1.0) {
            return vec4(light, 1.0);
        }
        if (r > reach * 1.02 && dot(p, v) > 0.0) {
            break;
        }
        nearest = min(nearest, r);
        let step = clamp(r * 0.11, 0.035, 1.2);
        // A photon's way about a hole whose horizon is at 1.
        v += -1.5 * h2 * p / pow(r, 5.0) * step;
        let next = p + v * step;
        if (astro.kind.z > 0.5 && p.y * next.y < 0.0) {
            let k = p.y / (p.y - next.y);
            let d = disc(mix(p, next, k), normalize(v));
            light += d.rgb * left;
            left *= 1.0 - d.a;
        }
        p = next;
    }
    // Light that went nearly round: a thin ring at the edge of the shadow.
    let ring = exp(-pow((nearest - 1.52) / 0.05, 2.0));
    light += vec3(1.0, 0.86, 0.7) * ring * left * mix(0.35, 1.6, astro.kind.z);
    return vec4(light, 1.0 - left);
}

fn shell(r: f32, at: f32, thick: f32) -> f32 {
    let x = (r - at) / thick;
    return exp(-x * x);
}

// How much light a point of a cloud gives, and its colour.
fn glow(p: vec3<f32>) -> vec3<f32> {
    let r = length(p);
    if (r > 1.0) {
        return vec3(0.0);
    }
    let kind = astro.kind.x;
    let seed = astro.kind.w;
    let own = astro.color.rgb;
    if (kind < 1.5) {
        // The supernova: a shell in lumps, hot within.
        let way = p / max(r, 1e-3);
        let lumps = clouds(way * 5.0 + seed);
        let at = 0.78 + 0.17 * lumps;
        let hot = mix(vec3(1.0, 0.42, 0.16), vec3(0.75, 0.88, 1.0), smoothstep(0.35, 0.65, lumps));
        return hot * shell(r, at, 0.06) * (0.5 + 2.2 * threads(p * 5.0 + seed)) * 2.4
            + vec3(1.0, 0.75, 0.55) * exp(-r * 5.0) * 1.3;
    }
    let q = p * 3.2 + seed;
    if (kind < 2.5) {
        let at = 0.82 + 0.12 * noise(q);
        let t = threads(q * 1.7);
        let other = mix(own, vec3(0.35, 0.6, 1.0), smoothstep(0.4, 0.65, noise(q * 0.8 + 11.0)));
        return other * shell(r, at, 0.09) * (0.12 + 2.6 * t);
    }
    if (kind < 3.5) {
        let t = threads(q * 1.9) * smoothstep(0.25, 0.8, r) * (1.0 - smoothstep(0.85, 1.0, r));
        return own * exp(-r * 2.4) * (0.4 + clouds(q)) * 0.8 + vec3(1.0, 0.5, 0.25) * t * 1.6;
    }
    // A planetary nebula: rings one in the other, blue green within, red without.
    let wall = mix(0.52, 0.8, abs(p.y) / max(r, 1e-3)) + 0.05 * noise(q * 2.0);
    let c = mix(vec3(0.25, 0.75, 1.0), mix(own, vec3(1.0, 0.3, 0.2), 0.6), smoothstep(wall - 0.12, wall + 0.12, r));
    return c * shell(r, wall, 0.13) * (0.4 + clouds(q * 2.0)) * 0.9;
}

fn cloud(eye: vec3<f32>, ray: vec3<f32>, spot: vec2<f32>) -> vec4<f32> {
    let b = dot(eye, ray);
    let miss = dot(eye, eye) - b * b;
    if (miss > 1.0) {
        return vec4(0.0);
    }
    let half = sqrt(1.0 - miss);
    let start = max(0.0, -b - half);
    let end = -b + half;
    if (end <= start) {
        return vec4(0.0);
    }
    let steps = 18;
    let step = (end - start) / f32(steps);
    let shift = fract(52.98 * fract(dot(spot, vec2(0.0671, 0.00584))));
    var sum = vec3(0.0);
    for (var i = 0; i < steps; i++) {
        sum += glow(eye + ray * (start + (f32(i) + shift) * step)) * step;
    }
    // Added to what lies behind.
    return vec4(sum * astro.color.a, 0.0);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let ray = normalize(in.world_position.xyz - view.world_position);
    let eye = (view.world_position - astro.center.xyz) / astro.center.w;
    if (astro.kind.x < 0.5) {
        return hole(eye, ray);
    }
    return cloud(eye, ray, in.position.xy);
}
