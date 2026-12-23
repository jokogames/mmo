// The screens of the active blocks (`device.rs`): what each one is, drawn as light in dark glass,
// asleep or at work; and the light running along their links. One quad a screen, no texture.
//
// The vertices' colour is the block's hue, and in its alpha a code: the kind (the logic's twenty in
// their order, 20 a ship's post, 21 a link, 22 a laser's beam, 23 a thruster's flame), 32 more when
// it is on (when it pushes, for a beam), 64 more on a button's cap or a lens.
// uv: -1 to 1 across a screen, u to the right and v up; along a link, v from 0 to 1.

#import bevy_pbr::forward_io::VertexOutput
#import bevy_pbr::mesh_view_bindings::{globals, view}

// x: how bright it all is.
@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> light: vec4<f32>;

const TAU: f32 = 6.2831853;
// Half the width of the glyphs' strokes.
const STROKE: f32 = 0.045;

fn segment(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let along = b - a;
    return distance(p, a + along * clamp(dot(p - a, along) / dot(along, along), 0.0, 1.0));
}

fn rounded(p: vec2<f32>, half: f32, r: f32) -> f32 {
    let q = abs(p) - vec2<f32>(half - r);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// Inside a stroke at this distance: 1, softened over a pixel.
fn ink(d: f32, soft: f32) -> f32 {
    return 1.0 - smoothstep(-soft, soft, d);
}

// The curved body of OR and XOR, as they are drawn on circuits.
fn shield(p: vec2<f32>) -> f32 {
    let bow = length(vec2<f32>(p.x + 0.36, abs(p.y) + 0.725)) - 1.065;
    return max(bow, 0.605 - length(p - vec2<f32>(-0.86, 0.0)));
}

// The seekers' arrow, at the top, the way they look.
fn heading(p: vec2<f32>) -> f32 {
    let q = vec2<f32>(abs(p.x), p.y);
    return segment(q, vec2<f32>(0.0, 0.74), vec2<f32>(0.34, 0.42));
}

// Waves going out of a point to both sides.
fn waves(p: vec2<f32>, size: f32) -> f32 {
    let r = length(p) / size;
    let aside = max(abs(p.y) - abs(p.x), 0.0) * 0.8;
    let rings = min(abs(r - 0.45), abs(r - 0.8)) * size;
    return min(max(rings, aside), max(r - 0.1, 0.0) * size);
}

// How far a point is from the lines of a kind's glyph.
fn glyph(kind: u32, p: vec2<f32>, time: f32) -> f32 {
    let two = min(
        segment(p, vec2<f32>(-0.7, 0.16), vec2<f32>(-0.34, 0.16)),
        segment(p, vec2<f32>(-0.7, -0.16), vec2<f32>(-0.34, -0.16)),
    );
    switch kind {
        // AND: a flat back, a round front.
        case 0u: {
            let round = select(abs(p.y) - 0.34, length(p - vec2<f32>(0.04, 0.0)) - 0.34, p.x > 0.04);
            let body = abs(max(-0.34 - p.x, round));
            return min(min(body, two), segment(p, vec2<f32>(0.38, 0.0), vec2<f32>(0.7, 0.0)));
        }
        // OR, a shield; XOR, the same behind one more bow.
        case 1u: {
            return min(min(abs(shield(p)), two), segment(p, vec2<f32>(0.42, 0.0), vec2<f32>(0.7, 0.0)));
        }
        case 3u: {
            let q = p - vec2<f32>(0.08, 0.0);
            let back = q - vec2<f32>(-1.03, 0.0);
            let bow = max(abs(length(back) - 0.605), abs(q.y) - 0.36);
            let into = min(
                segment(p, vec2<f32>(-0.7, 0.16), vec2<f32>(-0.38, 0.16)),
                segment(p, vec2<f32>(-0.7, -0.16), vec2<f32>(-0.38, -0.16)),
            );
            return min(
                min(abs(shield(q)), select(bow, 1.0, back.x < 0.0)),
                min(into, segment(p, vec2<f32>(0.5, 0.0), vec2<f32>(0.7, 0.0))),
            );
        }
        // NOT: a triangle and its bubble.
        case 2u: {
            let a = vec2<f32>(-0.36, 0.36);
            let b = vec2<f32>(-0.36, -0.36);
            let c = vec2<f32>(0.24, 0.0);
            let body = min(segment(p, a, b), min(segment(p, b, c), segment(p, c, a)));
            let bubble = abs(length(p - vec2<f32>(0.36, 0.0)) - 0.1);
            let wires = min(
                segment(p, vec2<f32>(-0.7, 0.0), vec2<f32>(-0.36, 0.0)),
                segment(p, vec2<f32>(0.46, 0.0), vec2<f32>(0.7, 0.0)),
            );
            return min(min(body, bubble), wires);
        }
        // The pulse: a heart's beat.
        case 4u: {
            let up = min(
                segment(p, vec2<f32>(-0.72, 0.0), vec2<f32>(-0.32, 0.0)),
                segment(p, vec2<f32>(-0.32, 0.0), vec2<f32>(-0.14, 0.5)),
            );
            let down = min(
                segment(p, vec2<f32>(-0.14, 0.5), vec2<f32>(0.1, -0.46)),
                segment(p, vec2<f32>(0.1, -0.46), vec2<f32>(0.26, 0.0)),
            );
            return min(min(up, down), segment(p, vec2<f32>(0.26, 0.0), vec2<f32>(0.72, 0.0)));
        }
        // The activator: marks all round its button.
        case 5u: {
            let turn = atan2(p.y, p.x) / TAU * 24.0;
            let aside = abs(turn - round(turn)) / 24.0 * TAU * length(p);
            return max(aside + 0.02, abs(length(p) - 0.79) - 0.03);
        }
        // The lasers: arrows the way ships go, to the block or away from it.
        case 6u, 7u: {
            let q = vec2<f32>(abs(p.x), select(p.y, -p.y, kind == 6u));
            var d = 1.0;
            for (var k = -1; k <= 1; k++) {
                let y = f32(k) * 0.42;
                d = min(d, segment(q, vec2<f32>(0.0, y + 0.18), vec2<f32>(0.36, y - 0.16)));
            }
            return d;
        }
        // The delay: a clock, its hand going round.
        case 8u: {
            let a = time * 0.8;
            let hand = segment(p, vec2<f32>(0.0), vec2<f32>(sin(a), cos(a)) * 0.42);
            return min(abs(length(p) - 0.62), min(hand, segment(p, vec2<f32>(0.0), vec2<f32>(0.24, 0.0))));
        }
        // The beacon: it calls all round.
        case 9u: {
            return waves(p, 0.9);
        }
        // The hold, full to the top.
        case 10u: {
            let q = vec2<f32>(abs(p.x), p.y);
            let box = min(
                segment(q, vec2<f32>(0.56, 0.6), vec2<f32>(0.56, -0.6)),
                segment(q, vec2<f32>(0.56, -0.6), vec2<f32>(0.0, -0.6)),
            );
            var fill = 1.0;
            for (var k = 0; k < 3; k++) {
                let y = 0.36 - f32(k) * 0.32;
                fill = min(fill, segment(q, vec2<f32>(0.0, y), vec2<f32>(0.32, y)));
            }
            return min(box, fill);
        }
        // The hangar: its roof, its floor, a ship in it.
        case 11u: {
            let q = vec2<f32>(abs(p.x), p.y);
            let walls = min(
                segment(q, vec2<f32>(0.0, 0.66), vec2<f32>(0.64, 0.28)),
                min(segment(q, vec2<f32>(0.64, 0.28), vec2<f32>(0.64, -0.58)),
                    segment(q, vec2<f32>(0.64, -0.58), vec2<f32>(0.0, -0.58))),
            );
            return min(walls, max(length(p - vec2<f32>(0.0, -0.18)) - 0.14, 0.0));
        }
        // The unloader: down into a tray.
        case 12u: {
            let q = vec2<f32>(abs(p.x), p.y);
            let tray = min(
                segment(q, vec2<f32>(0.6, -0.2), vec2<f32>(0.6, -0.62)),
                segment(q, vec2<f32>(0.6, -0.62), vec2<f32>(0.0, -0.62)),
            );
            let arrow = min(
                segment(q, vec2<f32>(0.0, 0.66), vec2<f32>(0.0, -0.3)),
                segment(q, vec2<f32>(0.0, -0.3), vec2<f32>(0.26, -0.02)),
            );
            return min(tray, arrow);
        }
        // A thruster: its bell, its flames.
        case 13u: {
            let q = vec2<f32>(abs(p.x), p.y);
            let bell = min(
                segment(q, vec2<f32>(0.0, -0.62), vec2<f32>(0.2, -0.62)),
                min(segment(q, vec2<f32>(0.2, -0.62), vec2<f32>(0.44, -0.06)),
                    segment(q, vec2<f32>(0.44, -0.06), vec2<f32>(0.0, -0.06))),
            );
            let flames = min(
                segment(q, vec2<f32>(0.0, 0.16), vec2<f32>(0.0, 0.7)),
                segment(q, vec2<f32>(0.26, 0.16), vec2<f32>(0.26, 0.44)),
            );
            return min(bell, flames);
        }
        // A gyroscope: its axis, its wheel seen aslant, an arrow the way the nose goes.
        case 14u: {
            let wheel = abs(length(vec2<f32>(p.x, (p.y + 0.16) * 2.2)) - 0.62) * 0.7;
            let q = vec2<f32>(abs(p.x), p.y);
            let axis = segment(p, vec2<f32>(0.0, -0.7), vec2<f32>(0.0, 0.7));
            return min(wheel, min(axis, segment(q, vec2<f32>(0.0, 0.72), vec2<f32>(0.24, 0.46))));
        }
        // The drill: a beam into a crystal.
        case 15u: {
            let q = vec2<f32>(abs(p.x), p.y);
            let crystal = min(
                segment(q, vec2<f32>(0.0, 0.72), vec2<f32>(0.4, 0.34)),
                segment(q, vec2<f32>(0.4, 0.34), vec2<f32>(0.0, -0.04)),
            );
            let beam = segment(q, vec2<f32>(0.0, -0.72), vec2<f32>(0.0, -0.04));
            return min(crystal, min(beam, segment(q, vec2<f32>(0.2, -0.2), vec2<f32>(0.34, -0.36))));
        }
        // The seekers: the way to a rock, home, to a beacon.
        case 16u: {
            let q = p - vec2<f32>(0.0, -0.22);
            let a = atan2(q.y, q.x);
            let rock = abs(length(q) - 0.36 - 0.05 * sin(a * 3.0 + 0.6) - 0.03 * cos(a * 5.0));
            return min(heading(p), rock);
        }
        case 17u: {
            let q = vec2<f32>(abs(p.x), p.y);
            let house = min(
                segment(q, vec2<f32>(0.0, 0.16), vec2<f32>(0.42, -0.14)),
                min(segment(q, vec2<f32>(0.42, -0.14), vec2<f32>(0.42, -0.64)),
                    segment(q, vec2<f32>(0.42, -0.64), vec2<f32>(0.0, -0.64))),
            );
            return min(heading(p), house);
        }
        case 18u: {
            return min(heading(p), waves(p - vec2<f32>(0.0, -0.22), 0.72));
        }
        // The rangefinder: how far to a wall.
        case 19u: {
            let q = vec2<f32>(abs(p.x), p.y);
            let wall = segment(q, vec2<f32>(0.6, 0.62), vec2<f32>(0.0, 0.62));
            let arrow = min(
                segment(q, vec2<f32>(0.0, -0.66), vec2<f32>(0.0, 0.36)),
                segment(q, vec2<f32>(0.0, 0.36), vec2<f32>(0.24, 0.1)),
            );
            return min(min(wall, arrow), segment(q, vec2<f32>(0.0, -0.66), vec2<f32>(0.24, -0.66)));
        }
        // A ship's post: two broken rings turning against each other round its heart.
        case 20u: {
            let r = length(p);
            let a = atan2(p.y, p.x) / TAU;
            let outer = abs(fract((a + time * 0.05) * 3.0) - 0.5) / 3.0 * TAU * r - 0.72 * r;
            let inner = abs(fract((a - time * 0.09) * 2.0) - 0.5) / 2.0 * TAU * r - 1.15 * r;
            return min(
                min(max(abs(r - 0.7), outer + STROKE), max(abs(r - 0.44), inner + STROKE)),
                max(r - 0.16, 0.0),
            );
        }
        default: {
            return 1.0;
        }
    }
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let time = globals.time;
    let code = u32(round(in.color.a));
    let kind = code % 32u;
    let on = (code / 32u) % 2u == 1u;
    let cap = code >= 64u;
    let hue = in.color.rgb;
    // Its heat: the hue going to white where the light is strongest.
    let hot = mix(hue, vec3<f32>(1.0), 0.55);

    // The way uv goes over the surface, in metres (what is under it is seen shifted).
    let dpx = dpdx(in.world_position.xyz);
    let dpy = dpdy(in.world_position.xyz);
    let dux = dpdx(in.uv);
    let duy = dpdy(in.uv);
    let soft = max(length(vec2<f32>(dux.x, duy.x)), length(vec2<f32>(dux.y, duy.y)));
    let det = dux.x * duy.y - duy.x * dux.y;
    let over = select(1.0 / det, 0.0, abs(det) < 1e-12);
    let right = (dpx * duy.y - dpy * dux.y) * over;
    let up = (dpy * dux.x - dpx * duy.x) * over;

    if kind == 23u {
        // A flame: white where it comes out, its hue then nothing at its tip, never still.
        let length_of = length(up);
        let axis = up / max(length_of, 1e-6);
        let sight = view.world_position - in.world_position.xyz;
        let toward = normalize(sight - axis * dot(sight, axis));
        let middle = abs(dot(toward, normalize(in.world_normal)));
        let left = 1.0 - in.uv.y;
        let flicker = 0.85 + 0.15 * sin(time * 41.0 + in.uv.y * 9.0) * sin(time * 27.0);
        let c = hot * pow(middle, 5.0) * pow(left, 2.0) * 1.8
            + hue * pow(middle, 1.5) * pow(left, 1.4) * 0.9;
        return vec4<f32>(c * flicker * light.x, 0.0);
    }
    if kind == 22u {
        // A beam: brightest along its middle, waves of light going the way it moves ships, and a
        // flare where it lands.
        let length_of = length(up);
        let metres = in.uv.y * length_of;
        // (Seen across it: looking along the beam does not dim it.)
        let axis = up / max(length_of, 1e-6);
        let sight = view.world_position - in.world_position.xyz;
        let toward = normalize(sight - axis * dot(sight, axis));
        let middle = abs(dot(toward, normalize(in.world_normal)));
        let way = select(1.0, -1.0, on);
        let wave = 0.5 + 0.5 * sin(TAU * (metres * 0.55 + way * time * 3.0));
        let fine = 0.5 + 0.5 * sin(TAU * (metres * 2.9 + way * time * 7.0));
        let core = pow(middle, 9.0);
        let glow = pow(middle, 2.0);
        let landing = exp(-(length_of - metres) * 2.5) + 0.6 * exp(-metres * 5.0);
        let c = hot * core * (0.9 + 0.6 * pow(wave, 3.0) + landing)
            + hue * glow * (0.3 + 0.5 * pow(wave, 4.0) + 0.1 * fine + 0.7 * landing);
        return vec4<f32>(c * light.x, 0.0);
    }
    if kind == 21u {
        // Dashes going from the parent to the child, quick when it is on.
        let metres = in.uv.y * length(up);
        let wave = fract(metres * 2.2 - time * select(0.35, 2.4, on));
        let head = smoothstep(0.35, 0.95, wave) * (1.0 - smoothstep(0.95, 1.0, wave));
        let glow = select(0.06 + 0.16 * head, 0.14 + 0.75 * head, on);
        return vec4<f32>(mix(hue, hot, select(0.0, 0.5 * head, on)) * glow * light.x, 1.0);
    }

    let eye = normalize(view.world_position - in.world_position.xyz);
    let facing = max(abs(dot(eye, normalize(in.world_normal))), 0.2);
    let lean = vec2<f32>(
        dot(eye, right) / max(dot(right, right), 1e-9),
        dot(eye, up) / max(dot(up, up), 1e-9),
    ) * length(right) / facing;
    let p = in.uv;
    // The glyph floats a little under the glass, a grid of points far under it.
    let near = p - lean * 0.06;
    let deep = p - lean * 0.4;
    let r = length(p);

    if cap && kind != 5u {
        // A lens: rings going in or out of its heart.
        let way = select(-1.0, 1.0, kind == 6u);
        let rings = 0.5 + 0.5 * sin(TAU * (length(near) * 2.2 + way * time * 1.6));
        let rim = ink(abs(r - 0.9) - 0.045, soft);
        let heart = exp(-dot(near, near) * 7.0);
        let still = ink(abs(length(near) - 0.5) - 0.03, soft) + ink(length(near) - 0.16, soft);
        var c = hue * (0.03 + 0.3 * rim + 0.28 * still);
        if on {
            c = hue * (0.25 + 0.5 * pow(rings, 2.0)) + hot * (1.5 * heart + rim);
        }
        return vec4<f32>(c * light.x, 1.0);
    }
    if cap {
        // The button's cap: a disc of light, the sign of power on it.
        let gap = abs(p.x) < 0.2 && p.y > 0.0;
        let arc = select(abs(r - 0.46), 1.0, gap);
        let sign = min(arc, segment(p, vec2<f32>(0.0, 0.62), vec2<f32>(0.0, 0.12)));
        let mark = ink(sign - 0.075, soft);
        let rim = ink(abs(r - 0.86) - 0.05, soft);
        let breath = 0.5 + 0.5 * sin(time * 1.6);
        var c = hue * mix(0.09, 0.03, r);
        c += hue * (mark + rim) * (0.35 + 0.2 * breath);
        if on {
            c = hue * (0.75 - 0.35 * r) + hot * (rim * 0.9) - hue * mark * 0.6;
        }
        return vec4<f32>(max(c, vec3<f32>(0.0)) * light.x, 1.0);
    }

    // Dark glass, lit from its middle at work.
    var c = vec3<f32>(0.006, 0.008, 0.012) + hue * 0.012;
    let cell = fract(deep * 4.5) - 0.5;
    let points = ink(length(cell) - 0.09, soft * 4.5) * (1.0 - smoothstep(0.1, 0.25, soft * 4.5));
    c += hue * points * select(0.05, 0.22, on);
    let bloom = exp(-r * r * 2.2);

    let d = glyph(kind, near, time);
    let line = ink(d - STROKE, soft);
    let halo = exp(-max(d - STROKE, 0.0) * 9.0);
    // The rim of the screen, with a light going round it.
    let edge = abs(rounded(p, 0.9, 0.22));
    let rim = ink(edge - 0.028, soft);
    let turn = fract(atan2(p.y, p.x) / TAU - time * select(0.08, 0.5, on));
    let runner = pow(turn, 6.0);

    if on {
        // Current runs through the glyph, from its ways in to its way out.
        let run = select(near.x, select(near.y, -near.y, kind == 6u), kind == 6u || kind == 7u);
        let current = 0.8 + 0.35 * sin(run * 9.0 - time * 9.0);
        c += hue * (0.24 + 0.36 * bloom);
        c += hue * halo * 0.4;
        c = mix(c, hot * 1.35 * current, line);
        c += mix(hue, hot, runner) * rim * (0.65 + 0.9 * runner);
    } else {
        let breath = 0.85 + 0.15 * sin(time * 1.6);
        c += hue * halo * 0.035;
        c = mix(c, hue * 0.34 * breath, line);
        c += hue * rim * (0.09 + 0.35 * runner);
    }
    // The room, faintly, on the glass: brighter at a glance, and one slanted streak.
    let glance = pow(1.0 - facing, 3.0);
    let streak = smoothstep(0.16, 0.0, abs(p.x + p.y * 0.55 - 0.75 + lean.x * 0.5));
    c += vec3<f32>(0.55, 0.65, 0.8) * (0.10 * glance + 0.012 * streak);
    return vec4<f32>(c * light.x, 1.0);
}
