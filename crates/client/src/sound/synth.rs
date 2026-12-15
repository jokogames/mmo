//! The sounds themselves, written rather than recorded: sines, filtered noise and envelopes, worked
//! out once when the game starts. No file, no licence, nothing to download.

use std::f32::consts::TAU;
use std::num::NonZero;
use std::sync::Arc;
use std::time::Duration;

use bevy::audio::{ChannelCount, Decodable, Sample, SampleRate, Source};
use bevy::prelude::*;

/// Samples a second, of every sound.
pub const RATE: u32 = 24_000;
const DT: f32 = 1.0 / RATE as f32;

/// A sound in memory: two ears, one after the other. Round and round when it loops.
#[derive(Asset, TypePath, Clone)]
pub struct Clip {
    samples: Arc<[i16]>,
    looped: bool,
}

pub struct Playing {
    clip: Clip,
    next: usize,
}

impl Iterator for Playing {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.next >= self.clip.samples.len() {
            if !self.clip.looped || self.clip.samples.is_empty() {
                return None;
            }
            self.next = 0;
        }
        let sample = self.clip.samples[self.next];
        self.next += 1;
        Some(Sample::from(sample) / 32_768.0)
    }
}

impl Source for Playing {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        NonZero::new(2).expect("two")
    }

    fn sample_rate(&self) -> SampleRate {
        NonZero::new(RATE).expect("not zero")
    }

    fn total_duration(&self) -> Option<Duration> {
        (!self.clip.looped).then(|| {
            Duration::from_secs_f64(self.clip.samples.len() as f64 / 2.0 / f64::from(RATE))
        })
    }
}

impl Decodable for Clip {
    type Decoder = Playing;

    fn decoder(&self) -> Playing {
        Playing {
            clip: self.clone(),
            next: 0,
        }
    }
}

/// White noise, the same each time.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// A filter of two poles: what it keeps is under `low`, or about it for `band`.
#[derive(Default)]
struct Filter {
    low: f32,
    band: f32,
}

impl Filter {
    fn run(&mut self, x: f32, hertz: f32, damping: f32) {
        let f = 2.0 * (std::f32::consts::PI * hertz.min(RATE as f32 / 7.0) * DT).sin();
        self.low += f * self.band;
        let high = x - self.low - damping * self.band;
        self.band += f * high;
    }
}

/// A sound being made: both ears, as long as asked.
struct Tape {
    ears: Vec<[f32; 2]>,
    looped: bool,
}

impl Tape {
    fn new(seconds: f32) -> Self {
        Tape {
            ears: vec![[0.0; 2]; (seconds * RATE as f32) as usize],
            looped: false,
        }
    }

    fn looped(seconds: f32) -> Self {
        Tape {
            looped: true,
            ..Tape::new(seconds)
        }
    }

    /// Adds a sound from a time on, given by its own time; past the end of a loop, it goes on from
    /// the start.
    fn add(&mut self, from: f32, seconds: f32, pan: f32, mut f: impl FnMut(f32) -> f32) {
        let first = (from * RATE as f32) as usize;
        let count = (seconds * RATE as f32) as usize;
        let (left, right) = ((1.0 - pan).min(1.0), (1.0 + pan).min(1.0));
        let len = self.ears.len();
        for i in 0..count {
            let mut k = first + i;
            if k >= len {
                if !self.looped {
                    break;
                }
                k %= len;
            }
            let y = f(i as f32 * DT);
            self.ears[k][0] += y * left;
            self.ears[k][1] += y * right;
        }
    }

    /// Adds noise through a filter whose pitch and loudness change with time, different in each ear.
    /// A loop's noise is faded into itself, so that its end joins its start.
    fn noise(&mut self, seed: u32, damping: f32, band: bool, shape: impl Fn(f32) -> (f32, f32)) {
        let len = self.ears.len();
        let fade = if self.looped { len / 6 } else { 0 };
        #[allow(clippy::needless_range_loop)]
        for ear in 0..2 {
            let mut noise = Noise(seed.wrapping_mul(0x9E37_79B9).wrapping_add(ear as u32 * 77) | 1);
            let mut filter = Filter::default();
            for i in 0..len + fade {
                let t = (i % len) as f32 * DT;
                let (hertz, loud) = shape(t);
                filter.run(noise.next(), hertz, damping);
                let y = if band { filter.band } else { filter.low } * loud;
                let share = if i < fade {
                    (i as f32 / fade as f32).sqrt()
                } else if i >= len {
                    (1.0 - (i - len) as f32 / fade as f32).sqrt()
                } else {
                    1.0
                };
                self.ears[i % len][ear] += y * share;
            }
        }
    }

    /// Echoes thrown from one ear to the other.
    fn echo(&mut self, seconds: f32, share: f32) {
        let delay = (seconds * RATE as f32) as usize;
        let len = self.ears.len();
        // (Twice round a loop, for its start to carry the echoes of its end.)
        let rounds = if self.looped { 2 * len } else { len };
        let dry = self.ears.clone();
        let mut wet = vec![[0.0f32; 2]; len];
        for i in 0..rounds {
            let k = i % len;
            let before = if i >= delay {
                let b = (i - delay) % len;
                [dry[b][0] + wet[b][0], dry[b][1] + wet[b][1]]
            } else {
                [0.0; 2]
            };
            wet[k] = [before[1] * share, before[0] * share];
        }
        for (ear, wet) in self.ears.iter_mut().zip(wet) {
            ear[0] += wet[0];
            ear[1] += wet[1];
        }
    }

    /// Done: brought to a loudness (its highest peak), with no click at its ends.
    fn done(mut self, peak: f32) -> Clip {
        let len = self.ears.len();
        if !self.looped {
            let edge = (0.004 * RATE as f32) as usize;
            for i in 0..edge.min(len / 2) {
                let k = i as f32 / edge as f32;
                for ear in 0..2 {
                    self.ears[i][ear] *= k;
                    self.ears[len - 1 - i][ear] *= k;
                }
            }
        }
        let highest = self
            .ears
            .iter()
            .flatten()
            .fold(1e-6f32, |m, y| m.max(y.abs()));
        let k = peak / highest * 32_767.0;
        Clip {
            samples: self.ears.iter().flatten().map(|y| (y * k) as i16).collect(),
            looped: self.looped,
        }
    }
}

fn sine(hertz: f32, t: f32) -> f32 {
    (TAU * hertz * t).sin()
}

/// Quick to come, then dying away: `decay` a second.
fn struck(t: f32, attack: f32, decay: f32) -> f32 {
    (t / attack).min(1.0) * (-decay * t).exp()
}

/// Up from nothing and back, over a length.
fn swell(t: f32, seconds: f32) -> f32 {
    (std::f32::consts::PI * (t / seconds).clamp(0.0, 1.0)).sin()
}

/// A note of the equal scale, by its number (69 is the A of 440 Hz).
fn note(n: f32) -> f32 {
    440.0 * ((n - 69.0) / 12.0).exp2()
}

/// A step on the station's deck: a heel on hollow metal.
pub fn step_deck(seed: u32) -> Clip {
    let mut tape = Tape::new(0.22);
    let pitch = 1.0 + seed as f32 * 0.07;
    tape.add(0.0, 0.2, 0.0, |t| {
        sine(96.0 * pitch, t) * struck(t, 0.002, 34.0)
            + sine(410.0 * pitch, t) * struck(t, 0.001, 60.0) * 0.22
            + sine(1_130.0 * pitch, t) * struck(t, 0.001, 90.0) * 0.08
    });
    tape.noise(40 + seed, 0.9, true, |t| {
        (1_500.0 * pitch, struck(t, 0.001, 70.0) * 0.35)
    });
    tape.done(0.5)
}

/// A step on a world's ground: sand and gravel giving way.
pub fn step_ground(seed: u32) -> Clip {
    let mut tape = Tape::new(0.26);
    let pitch = 1.0 + seed as f32 * 0.11;
    tape.noise(60 + seed, 0.8, true, |t| {
        let second = struck((t - 0.06).max(0.0), 0.02, 26.0);
        (850.0 * pitch, struck(t, 0.006, 30.0) + second * 0.7)
    });
    tape.add(0.0, 0.15, 0.0, |t| {
        sine(62.0, t) * struck(t, 0.004, 32.0) * 0.5
    });
    tape.done(0.42)
}

/// Feet back on the ground after a jump.
pub fn landing() -> Clip {
    let mut tape = Tape::new(0.4);
    tape.add(0.0, 0.4, 0.0, |t| {
        sine(70.0 - 40.0 * t, t) * struck(t, 0.003, 14.0)
    });
    tape.noise(5, 0.9, true, |t| (700.0, struck(t, 0.002, 26.0) * 0.5));
    tape.done(0.6)
}

/// A button pressed.
pub fn click() -> Clip {
    let mut tape = Tape::new(0.12);
    tape.add(0.0, 0.12, 0.0, |t| {
        sine(1_320.0, t) * struck(t, 0.001, 55.0) + sine(1_980.0, t) * struck(t, 0.001, 80.0) * 0.4
    });
    tape.done(0.28)
}

/// A panel that opens (two notes up) or closes (down).
pub fn panel(opens: bool) -> Clip {
    let mut tape = Tape::new(0.32);
    let (a, b) = if opens { (74.0, 81.0) } else { (81.0, 74.0) };
    for (k, n) in [a, b].into_iter().enumerate() {
        let pan = k as f32 * 0.5 - 0.25;
        tape.add(k as f32 * 0.06, 0.25, pan, |t| {
            (sine(note(n), t) + 0.25 * sine(note(n) * 2.0, t)) * struck(t, 0.004, 22.0)
        });
    }
    tape.noise(9, 0.6, true, |t| (2_600.0, swell(t, 0.2) * 0.04));
    tape.done(0.26)
}

/// Something done: a quest, an arrival. Four notes that open.
pub fn chime() -> Clip {
    let mut tape = Tape::new(2.6);
    for (k, n) in [74.0, 78.0, 81.0, 86.0].into_iter().enumerate() {
        tape.add(k as f32 * 0.11, 2.0, k as f32 * 0.25 - 0.4, |t| {
            bell(note(n), t) * struck(t, 0.004, 3.2)
        });
    }
    tape.echo(0.27, 0.35);
    tape.done(0.42)
}

/// The autopilot takes over, or lets go.
pub fn autopilot(on: bool) -> Clip {
    let mut tape = Tape::new(0.5);
    let notes = if on { [69.0, 76.0] } else { [76.0, 69.0] };
    for (k, n) in notes.into_iter().enumerate() {
        tape.add(k as f32 * 0.13, 0.3, 0.0, |t| {
            (sine(note(n), t) + 0.3 * sine(note(n) * 3.0, t)) * struck(t, 0.006, 12.0)
        });
    }
    tape.done(0.3)
}

/// A ship's power coming up as its controls are taken, or going down.
pub fn power(up: bool) -> Clip {
    let seconds = 1.9;
    let mut tape = Tape::new(seconds);
    for (k, share) in [1.0, 1.5, 2.01, 3.0].into_iter().enumerate() {
        let mut phase = 0.0f32;
        tape.add(0.0, seconds, k as f32 * 0.3 - 0.45, |t| {
            let way = t / seconds;
            let way = if up { way } else { 1.0 - way };
            phase += TAU * (48.0 + 110.0 * way * way) * share * DT;
            phase.sin() * swell(t, seconds).sqrt() / (1.0 + k as f32)
        });
    }
    tape.noise(21, 0.5, true, |t| {
        let way = if up { t / seconds } else { 1.0 - t / seconds };
        (300.0 + 1_500.0 * way, swell(t, seconds) * 0.12)
    });
    tape.done(0.45)
}

/// A ship set down: its weight on its feet, then the air let out.
pub fn touchdown() -> Clip {
    let mut tape = Tape::new(2.2);
    tape.add(0.0, 0.9, 0.0, |t| {
        sine(52.0 - 14.0 * t, t) * struck(t, 0.006, 5.0)
            + sine(131.0, t) * struck(t, 0.004, 11.0) * 0.3
    });
    tape.noise(33, 0.7, true, |t| {
        let air = (t - 0.25).max(0.0);
        (
            3_000.0 - 900.0 * air,
            struck(air, 0.08, 2.6) * 0.28 + struck(t, 0.002, 18.0) * 0.4,
        )
    });
    tape.done(0.7)
}

/// A ship's engines, round and round: a low hum, and the breath of its nozzles. Every sine has a
/// whole number of turns in the loop.
pub fn engine() -> Clip {
    let mut tape = Tape::looped(4.0);
    for (k, (hertz, loud)) in [
        (55.0, 1.0),
        (55.5, 0.8),
        (110.25, 0.45),
        (165.0, 0.2),
        (82.5, 0.3),
    ]
    .into_iter()
    .enumerate()
    {
        tape.add(0.0, 4.0, k as f32 * 0.2 - 0.4, |t| {
            sine(hertz, t) * loud * 0.4
        });
    }
    tape.noise(51, 0.9, false, |t| {
        (260.0 + 40.0 * sine(0.5, t), 0.9 + 0.1 * sine(0.75, t))
    });
    tape.done(0.5)
}

/// The boost's fire, over the engines.
pub fn fire() -> Clip {
    let mut tape = Tape::looped(3.0);
    tape.noise(52, 1.1, false, |t| (900.0, 0.9 + 0.2 * sine(7.0, t)));
    tape.noise(53, 0.7, true, |_| (2_400.0, 0.25));
    tape.done(0.5)
}

/// Gathering for the ultra-boost, and gone: a long rise, then a blow.
pub fn leap() -> Clip {
    let mut tape = Tape::new(3.4);
    for (k, share) in [1.0, 1.005, 2.0, 3.01].into_iter().enumerate() {
        let mut phase = 0.0f32;
        tape.add(0.0, 1.5, k as f32 * 0.4 - 0.6, |t| {
            phase += TAU * 70.0 * (2.6 * t).exp2() * share * DT;
            phase.sin() * (t / 1.4).powi(2).min(1.0) * ((1.5 - t) * 12.0).min(1.0) * 0.3
        });
    }
    tape.noise(61, 0.5, true, |t| {
        if t < 1.5 {
            (300.0 + 2_200.0 * (t / 1.5).powi(2), (t / 1.5).powi(2) * 0.3)
        } else {
            let t = t - 1.5;
            (2_200.0 * (-1.6 * t).exp() + 120.0, struck(t, 0.01, 1.8))
        }
    });
    tape.add(1.48, 1.9, 0.0, |t| {
        sine(64.0 * (-0.5 * t).exp() + 8.0, t) * struck(t, 0.008, 2.2) * 1.3
    });
    tape.done(0.75)
}

/// In ultra-boost: space rushing by, a wide shimmer.
pub fn rush() -> Clip {
    let mut tape = Tape::looped(8.0);
    tape.noise(71, 0.35, true, |t| (520.0 + 160.0 * sine(0.25, t), 0.5));
    tape.noise(72, 0.5, false, |_| (140.0, 1.2));
    for (k, n) in [38.0, 45.0, 50.0, 57.0].into_iter().enumerate() {
        let hertz = whole(note(n), 8.0);
        tape.add(0.0, 8.0, k as f32 * 0.4 - 0.6, |t| {
            sine(hertz, t) * (0.6 + 0.4 * sine(0.125 * (k + 1) as f32, t)) * 0.22
        });
    }
    tape.done(0.5)
}

/// Out of ultra-boost: everything falls back.
pub fn fall_back() -> Clip {
    let mut tape = Tape::new(2.4);
    let mut phase = 0.0f32;
    tape.add(0.0, 2.2, 0.0, |t| {
        phase += TAU * (40.0 + 260.0 * (-3.0 * t).exp()) * DT;
        phase.sin() * struck(t, 0.02, 2.0)
    });
    tape.noise(81, 0.6, true, |t| {
        (
            1_800.0 * (-1.8 * t).exp() + 100.0,
            struck(t, 0.02, 2.2) * 0.5,
        )
    });
    tape.done(0.6)
}

/// Into the portal: a great glass bell turned backwards, then struck.
pub fn portal() -> Clip {
    let mut tape = Tape::new(4.6);
    for (k, n) in [50.0, 57.0, 62.0, 66.0, 73.0].into_iter().enumerate() {
        let pan = k as f32 * 0.35 - 0.7;
        tape.add(0.0, 0.9, pan, |t| {
            bell(note(n), t) * (t / 0.9).powi(3) * ((0.9 - t) * 40.0).min(1.0)
        });
        tape.add(0.9, 3.6, pan, |t| {
            bell(note(n) * (1.0 + 0.004 * sine(5.0, t)), t) * struck(t, 0.004, 1.1)
        });
    }
    tape.add(0.9, 2.5, 0.0, |t| {
        sine(44.0, t) * struck(t, 0.01, 1.6) * 2.0
    });
    tape.echo(0.19, 0.45);
    tape.done(0.7)
}

/// The air of a world rushing past the hull, or over its plains.
pub fn wind() -> Clip {
    let mut tape = Tape::looped(12.0);
    let gust = |t: f32| 0.5 + 0.3 * sine(0.25, t) + 0.2 * sine(5.0 / 12.0, t + 0.7);
    tape.noise(91, 0.45, true, |t| {
        (330.0 + 260.0 * gust(t), 0.3 + 0.7 * gust(t))
    });
    tape.noise(92, 0.8, false, |t| (150.0, 0.5 + 0.3 * gust(t)));
    tape.done(0.5)
}

/// The station around one: its ventilation, its transformers far below.
pub fn station() -> Clip {
    let mut tape = Tape::looped(10.0);
    tape.noise(95, 0.9, false, |t| (210.0 + 30.0 * sine(0.2, t), 1.0));
    for (hertz, loud, pan) in [(50.0, 0.5, -0.3), (100.1, 0.22, 0.3), (74.9, 0.25, 0.0)] {
        tape.add(0.0, 10.0, pan, |t| {
            sine(hertz, t) * loud * (0.8 + 0.2 * sine(0.3, t)) * 0.25
        });
    }
    tape.done(0.4)
}

/// The mining laser on the rock.
pub fn laser() -> Clip {
    let mut tape = Tape::looped(2.0);
    for (k, hertz) in [220.0, 221.5, 440.5, 883.0].into_iter().enumerate() {
        tape.add(0.0, 2.0, k as f32 * 0.4 - 0.6, |t| {
            sine(hertz, t) * (0.75 + 0.25 * sine(23.0, t)) / (1.0 + k as f32)
        });
    }
    tape.noise(99, 0.4, true, |t| (1_900.0, 0.3 + 0.15 * sine(11.0, t)));
    tape.done(0.4)
}

/// The nearest pitch that has a whole number of turns in a loop.
fn whole(hertz: f32, seconds: f32) -> f32 {
    (hertz * seconds).round() / seconds
}

fn bell(hertz: f32, t: f32) -> f32 {
    sine(hertz, t)
        + 0.35 * sine(hertz * 2.002, t) * (-2.5 * t).exp()
        + 0.18 * sine(hertz * 3.01, t) * (-5.0 * t).exp()
        + 0.1 * sine(hertz * 5.43, t) * (-9.0 * t).exp()
}

// ---- The music ----
//
// Three layers that loop, each of its own length, so that what is heard together is never twice the
// same for hours: slow chords, bells far apart, a high line. All of it in the one scale (D, without
// the notes that would clash), so that they may fall together in any way.

/// The chords, sixteen seconds each, each melting into the next.
pub fn chords() -> Clip {
    const EACH: f32 = 16.0;
    let chords: [[f32; 5]; 4] = [
        // D minor, with its ninth.
        [38.0, 50.0, 57.0, 64.0, 65.0],
        // B flat major, its seventh.
        [34.0, 50.0, 53.0, 57.0, 62.0],
        // F major, its ninth.
        [41.0, 48.0, 57.0, 60.0, 67.0],
        // G minor, over C.
        [36.0, 50.0, 55.0, 58.0, 62.0],
    ];
    let mut tape = Tape::looped(EACH * chords.len() as f32);
    for (k, chord) in chords.into_iter().enumerate() {
        for (i, n) in chord.into_iter().enumerate() {
            for (voice, off) in [-0.0021f32, 0.0, 0.0024].into_iter().enumerate() {
                let hertz = note(n) * (1.0 + off);
                let pan = (voice as f32 - 1.0) * 0.6;
                let loud = if i == 0 { 1.0 } else { 0.5 };
                let turn = 0.11 + 0.03 * (i * 3 + voice) as f32;
                // Each is turned a step at a time, far cheaper than as many sines.
                let mut at = [0.0f32, 1.0];
                let (sin, cos) = (TAU * hertz * DT).sin_cos();
                tape.add(k as f32 * EACH, EACH * 1.5, pan, |t| {
                    at = [at[0] * cos + at[1] * sin, at[1] * cos - at[0] * sin];
                    let come = (t / (EACH * 0.5)).min(1.0);
                    let go = ((EACH * 1.5 - t) / (EACH * 0.5)).min(1.0);
                    let body = come.min(go);
                    let body = body * body * (3.0 - 2.0 * body);
                    // Its octave comes and goes: the colour moves.
                    let colour = 0.22 + 0.16 * sine(turn, t);
                    (at[0] + colour * 2.0 * at[0] * at[1]) * body * loud
                });
            }
        }
    }
    tape.noise(7, 0.6, true, |t| {
        (900.0 + 500.0 * sine(1.0 / 32.0, t), 0.05)
    });
    tape.done(0.6)
}

/// Bells, few and far apart, their echoes going from ear to ear.
pub fn bells() -> Clip {
    let seconds = 53.0;
    let mut tape = Tape::looped(seconds);
    let scale = [62.0, 65.0, 69.0, 72.0, 74.0, 77.0, 81.0];
    let mut noise = Noise(0xE7E2);
    let mut t0 = 1.0;
    while t0 < seconds - 2.0 {
        let n = scale[((noise.next() + 1.0) * 0.5 * 6.99) as usize];
        let pan = noise.next() * 0.7;
        let loud = 0.6 + 0.4 * noise.next().abs();
        tape.add(t0, 5.0, pan, |t| {
            bell(note(n), t) * struck(t, 0.012, 1.1) * loud * ((5.0 - t) * 2.0).min(1.0)
        });
        // Now and then, another answers at once.
        t0 += if noise.next() > 0.35 {
            0.75
        } else {
            3.5 + 3.0 * noise.next().abs()
        };
    }
    tape.echo(0.75, 0.5);
    tape.done(0.5)
}

/// A voice high over the rest, barely there.
pub fn line() -> Clip {
    let seconds = 71.0;
    let mut tape = Tape::looped(seconds);
    for (from, long, n) in [
        (2.0, 9.0, 69.0),
        (11.0, 7.0, 72.0),
        (18.0, 12.0, 74.0),
        (34.0, 8.0, 77.0),
        (42.0, 7.0, 74.0),
        (49.0, 13.0, 69.0),
    ] {
        for (k, off) in [0.999f32, 1.001].into_iter().enumerate() {
            let mut phase = 0.0f32;
            tape.add(from, long * 1.15, k as f32 - 0.5, |t| {
                // It wavers once it is there.
                let waver = 0.004 * sine(4.6, t) * (t / 3.0).min(1.0);
                phase = (phase + TAU * note(n) * off * (1.0 + waver) * DT) % TAU;
                let body = swell(t, long * 1.15);
                (phase.sin() + 0.2 * (2.0 * phase).sin()) * body * body
            });
        }
    }
    tape.echo(0.61, 0.45);
    tape.done(0.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<(&'static str, Clip)> {
        vec![
            ("step_deck", step_deck(1)),
            ("step_ground", step_ground(1)),
            ("landing", landing()),
            ("click", click()),
            ("panel", panel(true)),
            ("chime", chime()),
            ("autopilot", autopilot(true)),
            ("power", power(true)),
            ("touchdown", touchdown()),
            ("engine", engine()),
            ("fire", fire()),
            ("leap", leap()),
            ("rush", rush()),
            ("fall_back", fall_back()),
            ("portal", portal()),
            ("wind", wind()),
            ("station", station()),
            ("laser", laser()),
            ("chords", chords()),
            ("bells", bells()),
            ("line", line()),
        ]
    }

    #[test]
    fn sounds_are_heard_and_do_not_click() {
        for (name, clip) in all() {
            let s: Vec<f32> = clip.decoder().take(clip.samples.len()).collect();
            let peak = s.iter().fold(0.0f32, |m, y| m.max(y.abs()));
            let power = (s.iter().map(|y| y * y).sum::<f32>() / s.len() as f32).sqrt();
            let middle = s.iter().sum::<f32>() / s.len() as f32;
            assert!((0.2..0.8).contains(&peak), "{name}: peak {peak}");
            assert!(power > 0.008, "{name}: too faint, {power}");
            assert!(middle.abs() < 0.03, "{name}: off its middle, {middle}");
            let ends = if clip.looped {
                // No larger a step from its end to its start than elsewhere in it.
                let largest = s
                    .chunks(2)
                    .zip(s.chunks(2).skip(1))
                    .map(|(a, b)| (a[0] - b[0]).abs())
                    .fold(0.0f32, f32::max);
                ((s[0] - s[s.len() - 2]).abs() / largest.max(1e-4) - 1.0).max(0.0)
            } else {
                s[0].abs().max(s[s.len() - 1].abs())
            };
            assert!(ends < 0.05, "{name}: clicks at its ends, {ends}");
            println!(
                "{name}: {:.1} s, peak {peak:.2}, power {power:.3}",
                s.len() as f32 / 2.0 / RATE as f32
            );
        }
    }

    /// Writes them to listen to: `SOUNDS=<folder> cargo test -p mmo-client write_sounds -- --ignored`.
    #[test]
    #[ignore = "writes files"]
    fn write_sounds() {
        let Ok(folder) = std::env::var("SOUNDS") else {
            return;
        };
        let wav = |samples: &[i16]| {
            let size = samples.len() as u32 * 2;
            let mut out = Vec::new();
            out.extend(b"RIFF");
            out.extend((36 + size).to_le_bytes());
            out.extend(b"WAVEfmt ");
            out.extend(16u32.to_le_bytes());
            out.extend(1u16.to_le_bytes());
            out.extend(2u16.to_le_bytes());
            out.extend(RATE.to_le_bytes());
            out.extend((RATE * 4).to_le_bytes());
            out.extend(4u16.to_le_bytes());
            out.extend(16u16.to_le_bytes());
            out.extend(b"data");
            out.extend(size.to_le_bytes());
            samples.iter().for_each(|s| out.extend(s.to_le_bytes()));
            out
        };
        let write = |name: &str, samples: &[i16]| {
            std::fs::write(format!("{folder}/{name}.wav"), wav(samples)).unwrap();
        };
        let mut sounds = Vec::new();
        for (name, clip) in all() {
            if !["chords", "bells", "line"].contains(&name) {
                // One after the other, each loop for four seconds.
                let most = RATE as usize * 8;
                sounds.extend(clip.samples.iter().take(most));
                sounds.extend(vec![0i16; RATE as usize]);
            }
        }
        write("sounds", &sounds);
        // The music as the game mixes it, two minutes of it.
        let layers = [(chords(), 0.5), (bells(), 0.3), (line(), 0.2)];
        let mixed: Vec<i16> = (0..RATE as usize * 2 * 120)
            .map(|i| {
                layers
                    .iter()
                    .map(|(clip, k)| f32::from(clip.samples[i % clip.samples.len()]) * k)
                    .sum::<f32>() as i16
            })
            .collect();
        write("music", &mixed);
    }
}
