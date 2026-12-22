//! Preview performances so the app is playable before a band plugs in.
//! The same voice function draws waveforms and fills the playback window.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DemoKind {
    Session,
    Guitar,
    Bass,
    Drums,
    Keys,
}

pub fn envelope(kind: DemoKind, seed: u32, duration: f32, points: usize) -> Vec<f32> {
    let points = points.max(2);
    let rate = 48_000u32;
    let total = (duration.max(0.1) * rate as f32) as u64;
    let mut peaks = Vec::with_capacity(points);
    let subs = 8u64;
    for i in 0..points {
        let mut peak = 0.0f32;
        for s in 0..subs {
            let frame = ((i as u64 * subs + s) * total) / (points as u64 * subs);
            let (l, r) = voice(kind, seed, frame, rate);
            peak = peak.max(l.abs()).max(r.abs());
        }
        peaks.push(peak);
    }
    let max = peaks.iter().copied().fold(0.0f32, f32::max);
    if max > 1.0e-4 {
        for p in &mut peaks {
            *p = (*p / max).clamp(0.0, 1.0);
        }
    }
    peaks
}

pub fn render(kind: DemoKind, seed: u32, start: f32, len: f32, rate: u32) -> Vec<f32> {
    let rate = rate.max(8_000);
    let n = (len.max(0.0) * rate as f32) as usize;
    let origin = (start.max(0.0) * rate as f32) as u64;
    let mut out = Vec::with_capacity(n * 2);
    for i in 0..n {
        let (l, r) = voice(kind, seed, origin + i as u64, rate);
        out.push(l);
        out.push(r);
    }
    out
}

pub fn voice(kind: DemoKind, seed: u32, frame: u64, rate: u32) -> (f32, f32) {
    let sr = rate.max(1) as f32;
    let t = frame as f32 / sr;
    match kind {
        DemoKind::Drums => drums(t, frame, seed),
        DemoKind::Bass => mono_pan(bass(t, seed), 0.0),
        DemoKind::Guitar => {
            let g = guitar(t, frame, seed);
            (g * 0.82, g)
        }
        DemoKind::Keys => {
            let k = keys(t, seed);
            (k, k * 0.78)
        }
        DemoKind::Session => {
            let d = drums(t, frame, seed.wrapping_add(3));
            let b = bass(t, seed.wrapping_add(9));
            let g = guitar(t, frame, seed.wrapping_add(5));
            let k = keys(t, seed.wrapping_add(11));
            let dip = 1.0 - 0.5 * (-((t - 100.0) / 18.0).powi(2)).exp();
            let l = (d.0 * 0.85 + b * 0.7 + g * 0.28 + k * 0.42) * dip;
            let r = (d.1 * 0.85 + b * 0.7 + g * 0.48 + k * 0.3) * dip;
            (soft(l), soft(r))
        }
    }
}

fn drums(t: f32, frame: u64, seed: u32) -> (f32, f32) {
    let bpm = 86.0 + (seed % 28) as f32;
    let beat_f = t * bpm / 60.0;
    let beat = beat_f.fract();
    let step = beat_f.floor() as i32;
    let kick_f = 52.0 + 90.0 * (-beat * 10.0).exp();
    let kick = (std::f32::consts::TAU * kick_f * t).sin() * (-beat * 7.5).exp();
    let snare = if step % 2 == 1 {
        noise(frame.wrapping_mul(3).wrapping_add(seed as u64)) * (-beat * 11.0).exp()
    } else {
        0.0
    };
    let hat_phase = (beat_f * 2.0).fract();
    let hat = noise(frame.wrapping_add(17)) * (-hat_phase * 28.0).exp() * 0.45;
    let l = soft(kick * 0.95 + snare * 0.55 + hat * 0.7);
    let r = soft(kick * 0.9 + snare * 0.7 + hat * 0.85);
    (l, r)
}

fn bass(t: f32, seed: u32) -> f32 {
    let bpm = 86.0 + (seed % 28) as f32;
    let beat_f = t * bpm / 60.0;
    let step = beat_f.floor() as usize;
    let phase = beat_f.fract();
    let roots = [49.0, 55.0, 41.2, 61.7, 73.4, 65.4];
    let freq = roots[(step / 2 + seed as usize) % roots.len()];
    let env = (-phase * 3.2).exp();
    let s = (std::f32::consts::TAU * freq * t).sin()
        + 0.35 * (std::f32::consts::TAU * freq * 2.0 * t).sin();
    soft(s * env * 0.85)
}

fn guitar(t: f32, frame: u64, seed: u32) -> f32 {
    let bpm = 86.0 + (seed % 28) as f32;
    let eighth = t * bpm / 30.0;
    let env = 0.35 + 0.65 * (-eighth.fract() * 5.5).exp();
    let chords = [
        [196.0, 246.9, 293.7],
        [174.6, 220.0, 261.6],
        [220.0, 261.6, 329.6],
        [146.8, 196.0, 246.9],
    ];
    let chord = chords[((eighth as usize) / 8 + seed as usize) % chords.len()];
    let mut s = 0.0;
    for (i, freq) in chord.iter().enumerate() {
        s += (std::f32::consts::TAU * freq * t).sin();
        s += 0.25 * (std::f32::consts::TAU * freq * 2.0 * t + i as f32).sin();
    }
    let grit = noise(frame.wrapping_add(seed as u64)) * 0.08;
    soft((s * 0.28 + grit) * env)
}

fn keys(t: f32, seed: u32) -> f32 {
    let bpm = 86.0 + (seed % 28) as f32;
    let bar = t * bpm / 240.0;
    let env = 0.55 + 0.45 * (-bar.fract() * 2.4).exp();
    let roots = [261.6, 220.0, 196.0, 246.9];
    let root = roots[(bar as usize + seed as usize / 3) % roots.len()];
    let s = (std::f32::consts::TAU * root * t).sin()
        + 0.6 * (std::f32::consts::TAU * root * 1.25 * t).sin()
        + 0.45 * (std::f32::consts::TAU * root * 1.5 * t).sin();
    soft(s * 0.22 * env)
}

fn mono_pan(s: f32, _pan: f32) -> (f32, f32) {
    (s, s)
}

fn soft(x: f32) -> f32 {
    x.tanh()
}

fn noise(n: u64) -> f32 {
    let mut x = (n as u32).wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    (x >> 8) as f32 / 16_777_216.0 * 2.0 - 1.0
}
