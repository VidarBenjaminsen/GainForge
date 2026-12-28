//! Song splitting, key and tempo guesses, and a local stem splitter.
//!
//! Stem separation is harmonic/percussive: attacks become drums, the low
//! sustain becomes bass, and the centered midrange becomes vocals. It is
//! not a neural model. The raw recording is always kept.

use std::path::{Path, PathBuf};

use crate::wavio::{self, Reader, Writer};

pub const PEAK_HOP: usize = 1024;

pub const STEM_FILES: [&str; 4] = ["vocals.wav", "bass.wav", "guitar.wav", "drums.wav"];
pub const STEM_LABELS: [&str; 4] = ["Vocals", "Bass", "Guitar", "Drums"];

#[derive(Clone, Debug, Default)]
pub struct Split {
    pub songs: Vec<(f64, f64)>,
    pub skipped: usize,
}

#[derive(Clone, Debug)]
pub struct Stems {
    pub rate: u32,
    pub frames: u64,
    pub paths: [PathBuf; 4],
    pub peaks: [Vec<f32>; 4],
}

pub fn find_segments(
    peaks: &[f32],
    hop: usize,
    sample_rate: u32,
    min_song: f32,
    gap: f32,
) -> Split {
    if peaks.is_empty() || hop == 0 || sample_rate == 0 {
        return Split::default();
    }
    let mut vals: Vec<f32> = peaks.iter().copied().filter(|p| p.is_finite()).collect();
    if vals.is_empty() {
        return Split::default();
    }
    vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let music = vals[((vals.len() - 1) as f32 * 0.80) as usize].max(0.05);
    let floor = vals[((vals.len() - 1) as f32 * 0.05) as usize].max(0.0);
    // A new song starts when the band stops, down at the room tone. A quieter
    // verse stays above that floor, so it must not open another track.
    let gate = (floor * 2.5).clamp(0.008, (music * 0.12).max(0.008));
    // A rest of a few seconds is still the same song. Two songs played
    // straight through stay one track; only a real stop splits them.
    let bridge = gap.max(5.0);

    let to_secs = |index: usize| index as f64 * hop as f64 / sample_rate as f64;
    // A click or a count-in spike must not glue two songs together. The gate
    // still uses the raw peaks; only the stop detector looks at a short average.
    let envelope = smooth_peaks(peaks, hop, sample_rate, 0.20);
    let mut merged = merge_runs(&envelope, gate, bridge, sample_rate, hop);
    if merged.is_empty() {
        merged = merge_runs(&envelope, 0.02, bridge, sample_rate, hop);
    }
    if merged.is_empty() {
        return Split::default();
    }

    let mut bodies = Vec::new();
    let mut short = Vec::new();
    let mut skipped = 0usize;
    for (start, end) in merged {
        let (body_start, body_end) = trim_to_onset(peaks, start, end);
        let dur = (to_secs(body_end) - to_secs(body_start)) as f32;
        if dur >= min_song {
            bodies.push((body_start, body_end));
        } else {
            skipped += 1;
            short.push((body_start, body_end));
        }
    }
    // A rehearsal song is a few minutes. A body that ran past five minutes still
    // has the band playing through shorter stops, so look again inside it.
    bodies = split_long_bodies(peaks, &bodies, hop, sample_rate, min_song, gap, &mut skipped);
    if bodies.is_empty() {
        if let Some((start, end)) = short.iter().copied().max_by_key(|(s, e)| e - s) {
            if to_secs(end) - to_secs(start) >= 3.0 {
                bodies.push((start, end));
                skipped = skipped.saturating_sub(1);
            }
        }
    }
    if bodies.is_empty() {
        return Split::default();
    }

    // Keep a short pad of the surrounding silence so the attack is not clipped,
    // and do not let that pad run into the next song.
    let pad_bins = ((0.35 * sample_rate as f64) / hop as f64).round() as usize;
    let mut songs = Vec::new();
    for (index, (start, end)) in bodies.iter().copied().enumerate() {
        let left_limit = if index == 0 {
            0
        } else {
            let previous = bodies[index - 1].1;
            previous + start.saturating_sub(previous) / 2
        };
        let right_limit = if index + 1 == bodies.len() {
            peaks.len()
        } else {
            let next = bodies[index + 1].0;
            end + next.saturating_sub(end) / 2
        };
        let padded_start = start.saturating_sub(pad_bins).max(left_limit);
        let padded_end = (end + pad_bins).min(right_limit).max(padded_start + 1);
        songs.push((to_secs(padded_start), to_secs(padded_end)));
    }
    let mut split = Split { songs, skipped };
    reject_non_songs(&mut split, peaks, hop, sample_rate, min_song, None);
    split
}

/// Re-check the peak split with the recording itself. Talk, noodling, and
/// short demonstration jams can look loud enough to survive the peak gate.
pub fn refine_split_with_audio(mut split: Split, mono: &[f32], sample_rate: u32, min_song: f32) -> Split {
    if split.songs.is_empty() || sample_rate == 0 || mono.is_empty() {
        return split;
    }
    reject_non_songs(&mut split, &[], 1, sample_rate, min_song, Some(mono));
    split
}

fn smooth_peaks(peaks: &[f32], hop: usize, sample_rate: u32, seconds: f32) -> Vec<f32> {
    if peaks.is_empty() || hop == 0 || sample_rate == 0 {
        return peaks.to_vec();
    }
    let radius = ((seconds * sample_rate as f32) / hop as f32).round() as usize;
    if radius == 0 {
        return peaks.to_vec();
    }
    let mut out = vec![0.0f32; peaks.len()];
    for i in 0..peaks.len() {
        let from = i.saturating_sub(radius);
        let to = (i + radius + 1).min(peaks.len());
        let mut sum = 0.0f32;
        for value in &peaks[from..to] {
            sum += *value;
        }
        out[i] = sum / (to - from) as f32;
    }
    out
}

/// Split a body that is too long to be one song. The first pass only cuts when
/// the room goes quiet for the full gap. Inside a long body, a shorter stop
/// that drops well below that song's own level is enough.
fn split_long_bodies(
    peaks: &[f32],
    bodies: &[(usize, usize)],
    hop: usize,
    sample_rate: u32,
    min_song: f32,
    gap: f32,
    skipped: &mut usize,
) -> Vec<(usize, usize)> {
    if hop == 0 || sample_rate == 0 {
        return bodies.to_vec();
    }
    let to_secs = |index: usize| index as f64 * hop as f64 / sample_rate as f64;
    // Øving songs top out around five minutes. A longer body is several songs
    // played with shorter stops than the first-pass gap.
    let long_secs = 300.0f32;
    let envelope = smooth_peaks(peaks, hop, sample_rate, 0.30);
    let local_gap = (gap * 0.4).clamp(2.0, 3.0);
    let spike_bins = ((0.35 * sample_rate as f64) / hop as f64).round() as usize;
    let mut out = Vec::new();
    for (start, end) in bodies.iter().copied() {
        let dur = (to_secs(end) - to_secs(start)) as f32;
        if dur < long_secs || end <= start + 2 || end > envelope.len() {
            out.push((start, end));
            continue;
        }
        let mut levels: Vec<f32> = envelope[start..end].to_vec();
        levels.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let loud = levels[(levels.len() - 1) * 3 / 4].max(0.05);
        let local_gate = (loud * 0.28).max(0.08);
        let mut local = envelope[start..end].to_vec();
        bridge_spikes(&mut local, local_gate, spike_bins.max(1));
        let pieces = merge_runs(&local, local_gate, local_gap, sample_rate, hop);
        let mut kept = Vec::new();
        for (piece_start, piece_end) in pieces {
            let abs_start = start + piece_start;
            let abs_end = start + piece_end;
            let (body_start, body_end) = trim_to_onset(peaks, abs_start, abs_end);
            let piece_dur = (to_secs(body_end) - to_secs(body_start)) as f32;
            if piece_dur >= min_song {
                kept.push((body_start, body_end));
            } else {
                *skipped += 1;
            }
        }
        // Count-ins and short false cuts stay with the song beside them.
        let mut merged_pieces: Vec<(usize, usize)> = Vec::new();
        for (piece_start, piece_end) in kept {
            let piece_dur = (to_secs(piece_end) - to_secs(piece_start)) as f32;
            if piece_dur < 40.0 {
                if let Some(last) = merged_pieces.last_mut() {
                    last.1 = piece_end;
                    continue;
                }
            }
            merged_pieces.push((piece_start, piece_end));
        }
        if merged_pieces.len() >= 2 {
            if merged_pieces[0].1 > merged_pieces[0].0
                && (to_secs(merged_pieces[0].1) - to_secs(merged_pieces[0].0)) < 40.0
            {
                let first = merged_pieces.remove(0);
                merged_pieces[0].0 = first.0;
            }
            out.extend(merged_pieces);
        } else {
            out.push((start, end));
        }
    }
    out
}

fn bridge_spikes(peaks: &mut [f32], gate: f32, max_bins: usize) {
    let mut i = 0;
    while i < peaks.len() {
        if peaks[i] >= gate {
            let start = i;
            i += 1;
            while i < peaks.len() && peaks[i] >= gate {
                i += 1;
            }
            let short = i - start <= max_bins;
            let quiet_before = start == 0 || peaks[start - 1] < gate;
            let quiet_after = i == peaks.len() || peaks[i] < gate;
            if short && quiet_before && quiet_after && start > 0 && i < peaks.len() {
                for value in &mut peaks[start..i] {
                    *value = gate * 0.5;
                }
            }
        } else {
            i += 1;
        }
    }
}

fn merge_runs(peaks: &[f32], gate: f32, gap: f32, sample_rate: u32, hop: usize) -> Vec<(usize, usize)> {
    let to_secs = |index: usize| index as f64 * hop as f64 / sample_rate as f64;
    let mut runs = Vec::new();
    let mut i = 0;
    while i < peaks.len() {
        if peaks[i] >= gate {
            let start = i;
            i += 1;
            while i < peaks.len() && peaks[i] >= gate {
                i += 1;
            }
            runs.push((start, i));
        } else {
            i += 1;
        }
    }
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (start, end) in runs {
        if let Some(last) = merged.last_mut() {
            let gap_secs = to_secs(start) - to_secs(last.1);
            if gap_secs < gap as f64 {
                last.1 = end;
                continue;
            }
        }
        merged.push((start, end));
    }
    merged
}

/// Places where `region` falls well below the music on both sides, as seconds.
pub fn split_on_soft_gaps(
    peaks: &[f32],
    hop: usize,
    rate: u32,
    start: f64,
    end: f64,
    min_gap: f32,
) -> Vec<(f64, f64)> {
    if peaks.is_empty() || hop == 0 || rate == 0 || end <= start {
        return vec![(start, end)];
    }
    let to_index = |secs: f64| ((secs * rate as f64) / hop as f64).round() as usize;
    let to_secs = |index: usize| index as f64 * hop as f64 / rate as f64;
    let a = to_index(start).min(peaks.len().saturating_sub(1));
    let b = to_index(end).clamp(a + 1, peaks.len());
    let pieces = split_region(peaks, a, b, hop, rate, min_gap);
    if pieces.len() < 2 {
        return vec![(start, end)];
    }
    pieces.into_iter().map(|(s, e)| (to_secs(s), to_secs(e))).collect()
}

/// Split one loud region at interior dips. Edges are left for the onset trim.
/// Used when a track is split by hand. The automatic finder does not call this:
/// a dip inside a song must stay part of that song.
fn split_region(peaks: &[f32], start: usize, end: usize, hop: usize, rate: u32, min_gap: f32) -> Vec<(usize, usize)> {
    if end <= start + 1 || hop == 0 || rate == 0 || end > peaks.len() {
        return vec![(start, end.min(peaks.len()))];
    }
    let bin = hop as f64 / rate as f64;
    let min_bins = ((min_gap as f64 / bin).ceil() as usize).max(1);
    let len = end - start;
    if len < min_bins * 2 + 4 {
        return vec![(start, end)];
    }
    let smooth_n = ((0.15 / bin).round() as usize).max(1);
    let mut smooth = vec![0.0f32; len];
    for i in 0..len {
        let from = i.saturating_sub(smooth_n);
        let to = (i + smooth_n + 1).min(len);
        let mut sum = 0.0f32;
        for value in &peaks[start + from..start + to] {
            sum += *value;
        }
        smooth[i] = sum / (to - from) as f32;
    }
    let mut levels = smooth.clone();
    levels.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let loud = levels[(levels.len() - 1) * 3 / 4].max(0.05);
    let gate = (loud * 0.42).clamp(0.035, 0.45);
    let side = ((1.5 / bin).round() as usize).max(2);
    let mut valleys = Vec::new();
    let mut i = 0;
    while i < smooth.len() {
        if smooth[i] < gate {
            let dip_start = i;
            while i < smooth.len() && smooth[i] < gate {
                i += 1;
            }
            let dip_end = i;
            if dip_end - dip_start < min_bins || dip_start == 0 || dip_end >= smooth.len() {
                continue;
            }
            let left_from = dip_start.saturating_sub(side);
            let right_to = (dip_end + side).min(smooth.len());
            let left_peak = smooth[left_from..dip_start].iter().copied().fold(0.0f32, f32::max);
            let right_peak = smooth[dip_end..right_to].iter().copied().fold(0.0f32, f32::max);
            if left_peak > gate * 1.7 && right_peak > gate * 1.7 {
                valleys.push((start + dip_start, start + dip_end));
            }
        } else {
            i += 1;
        }
    }
    if valleys.is_empty() {
        return vec![(start, end)];
    }
    let mut pieces = Vec::new();
    let mut cursor = start;
    for (dip_start, dip_end) in valleys {
        if dip_start > cursor {
            pieces.push((cursor, dip_start));
        }
        cursor = dip_end;
    }
    if cursor < end {
        pieces.push((cursor, end));
    }
    pieces.retain(|(a, b)| *b > *a);
    if pieces.len() < 2 {
        vec![(start, end)]
    } else {
        pieces
    }
}

/// Drop pieces that are not a rehearsal song: a quiet patch, talking, or a
/// short jam that only shows a part. When the take already has full-length
/// songs, a much shorter burst is treated as one of those leftovers.
fn reject_non_songs(
    split: &mut Split,
    peaks: &[f32],
    hop: usize,
    sample_rate: u32,
    min_song: f32,
    mono: Option<&[f32]>,
) {
    if split.songs.is_empty() {
        return;
    }
    let durations: Vec<f32> = split
        .songs
        .iter()
        .map(|(start, end)| (end - start) as f32)
        .collect();
    let mut long: Vec<f32> = durations.iter().copied().filter(|dur| *dur >= 90.0).collect();
    let typical = if long.len() >= 2 {
        median_f32(&mut long)
    } else {
        0.0
    };
    // A rehearsal song is usually a couple of minutes. Once the take has a
    // set of those, a piece well under that length is a jam or a false cut.
    let jam_cut = if typical >= 110.0 {
        (typical * 0.72).clamp(80.0, 132.0)
    } else {
        0.0
    };

    let mut kept = Vec::new();
    let mut dropped = 0usize;
    for (index, (start, end)) in split.songs.iter().copied().enumerate() {
        let dur = durations[index];
        if dur + 0.05 < min_song {
            dropped += 1;
            continue;
        }
        if jam_cut > 0.0 && dur < jam_cut {
            dropped += 1;
            continue;
        }
        if song_is_quiet_patch(peaks, hop, sample_rate, start, end) {
            dropped += 1;
            continue;
        }
        if let Some(samples) = mono {
            if song_is_talk_or_noodling(samples, sample_rate, start, end, dur) {
                dropped += 1;
                continue;
            }
        }
        kept.push((start, end));
    }

    if kept.is_empty() {
        if let Some((start, end)) = split
            .songs
            .iter()
            .copied()
            .max_by(|a, b| (a.1 - a.0).partial_cmp(&(b.1 - b.0)).unwrap_or(std::cmp::Ordering::Equal))
        {
            if end - start >= 3.0 {
                kept.push((start, end));
                dropped = dropped.saturating_sub(1);
            }
        }
    }

    split.skipped += dropped;
    split.songs = kept;
}

fn song_is_quiet_patch(peaks: &[f32], hop: usize, sample_rate: u32, start: f64, end: f64) -> bool {
    if peaks.is_empty() || hop == 0 || sample_rate == 0 {
        return false;
    }
    let a = ((start.max(0.0) * sample_rate as f64) / hop as f64) as usize;
    let b = ((end.max(0.0) * sample_rate as f64) / hop as f64) as usize;
    let b = b.min(peaks.len());
    if a >= b || a >= peaks.len() {
        return false;
    }
    let slice = &peaks[a..b];
    let mut mean = 0.0f32;
    let mut loud = 0usize;
    for peak in slice {
        mean += *peak;
        if *peak >= 0.08 {
            loud += 1;
        }
    }
    mean /= slice.len() as f32;
    let duty = loud as f32 / slice.len() as f32;
    mean < 0.035 && duty < 0.12
}

fn song_is_talk_or_noodling(mono: &[f32], sample_rate: u32, start: f64, end: f64, dur: f32) -> bool {
    let a = (start.max(0.0) * sample_rate as f64) as usize;
    let b = ((end.max(0.0) * sample_rate as f64) as usize).min(mono.len());
    if a >= b {
        return false;
    }
    let slice = &mono[a..b];
    let take = (sample_rate as usize * 24).min(slice.len());
    let from = slice.len().saturating_sub(take) / 2;
    let window = &slice[from..from + take];
    let tempo = estimate_tempo(window, sample_rate);
    let musical = is_musical(window, sample_rate);
    let pulse = pulse_strength(window, sample_rate);
    if !musical && pulse < 0.10 {
        return true;
    }
    // Talking and loose noodling wander instead of holding a beat. A short
    // leftover with no steady pulse is not a song.
    if dur < 100.0 && tempo.is_none() && pulse < 0.12 {
        return true;
    }
    if dur < 80.0 && pulse < 0.09 {
        return true;
    }
    false
}

fn pulse_strength(mono: &[f32], sample_rate: u32) -> f32 {
    if sample_rate == 0 || mono.len() < sample_rate as usize {
        return 0.0;
    }
    let win = 1024usize;
    let hop = 512usize;
    let mut env = Vec::new();
    let mut prev = 0.0f32;
    let mut i = 0;
    while i + win <= mono.len() {
        let mut energy = 0.0f32;
        for sample in &mono[i..i + win] {
            energy += sample * sample;
        }
        energy /= win as f32;
        env.push((energy - prev).max(0.0));
        prev = energy;
        i += hop;
    }
    if env.len() < 16 {
        return 0.0;
    }
    let mean = env.iter().sum::<f32>() / env.len() as f32;
    for value in &mut env {
        *value -= mean;
    }
    let env_rate = sample_rate as f32 / hop as f32;
    let min_lag = (env_rate * 60.0 / 180.0).round() as usize;
    let max_lag = (env_rate * 60.0 / 70.0).round() as usize;
    let max_lag = max_lag.min(env.len() / 2);
    if max_lag <= min_lag {
        return 0.0;
    }
    let mut best = 0.0f32;
    for lag in min_lag..=max_lag {
        let mut corr = 0.0f32;
        let mut a = 0.0f32;
        let mut b = 0.0f32;
        for i in 0..env.len() - lag {
            corr += env[i] * env[i + lag];
            a += env[i] * env[i];
            b += env[i + lag] * env[i + lag];
        }
        let norm = (a * b).sqrt();
        if norm > 1.0e-8 {
            best = best.max(corr / norm);
        }
    }
    best
}

fn median_f32(values: &mut [f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    values[values.len() / 2]
}

/// Move the edges in from quiet lead-in and tail until the bins are part of the song.
fn trim_to_onset(peaks: &[f32], start: usize, end: usize) -> (usize, usize) {
    if start >= end || end > peaks.len() {
        return (start, end);
    }
    let mut levels: Vec<f32> = peaks[start..end].to_vec();
    levels.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let loud = levels[(levels.len() - 1) * 3 / 4].max(0.05);
    let onset = (loud * 0.16).clamp(0.04, 0.35);
    let mut left = start;
    let mut right = end;
    while left < right && peaks[left] < onset {
        left += 1;
    }
    while right > left && peaks[right - 1] < onset {
        right -= 1;
    }
    if left >= right {
        (start, end)
    } else {
        (left, right)
    }
}

pub fn is_musical(mono: &[f32], sample_rate: u32) -> bool {
    if sample_rate == 0 || mono.len() < (sample_rate as usize / 5).max(64) {
        return false;
    }
    let rms = rms(mono);
    if rms < 0.006 {
        return false;
    }
    let step = (sample_rate / 8_000).max(1) as usize;
    let dec: Vec<f32> = mono.iter().step_by(step).copied().take(8_000).collect();
    if dec.len() < 64 {
        return false;
    }
    let dec_rate = sample_rate / step as u32;
    let min_lag = (dec_rate / 400).max(2) as usize;
    let max_lag = (dec_rate as usize / 80).min(dec.len() / 2);
    let mut best = 0.0f32;
    if max_lag > min_lag {
        let mut lag = min_lag;
        while lag < max_lag {
            let mut corr = 0.0f32;
            let mut a = 0.0f32;
            let mut b = 0.0f32;
            let n = dec.len() - lag;
            for i in 0..n {
                let x = dec[i];
                let y = dec[i + lag];
                corr += x * y;
                a += x * x;
                b += y * y;
            }
            let norm = (a * b).sqrt();
            if norm > 1.0e-8 {
                best = best.max(corr / norm);
            }
            lag += 2;
        }
    }
    let mut lp = 0.0f32;
    let mut low_e = 0.0f32;
    let mut full_e = 0.0f32;
    let coeff = (-std::f32::consts::TAU * 180.0 / dec_rate as f32).exp();
    for &x in &dec {
        lp = coeff * lp + (1.0 - coeff) * x;
        low_e += lp * lp;
        full_e += x * x;
    }
    let low_ratio = if full_e > 1.0e-8 { low_e / full_e } else { 0.0 };
    best > 0.28 || low_ratio > 0.2
}

pub fn estimate_tempo(mono: &[f32], sample_rate: u32) -> Option<f32> {
    if sample_rate == 0 || mono.len() < sample_rate as usize {
        return None;
    }
    let win = 1024usize;
    let hop = 512usize;
    let mut env = Vec::new();
    let mut prev = 0.0f32;
    let mut i = 0;
    while i + win <= mono.len() {
        let mut energy = 0.0f32;
        for s in &mono[i..i + win] {
            energy += s * s;
        }
        energy /= win as f32;
        env.push((energy - prev).max(0.0));
        prev = energy;
        i += hop;
    }
    if env.len() < 16 {
        return None;
    }
    let mean = env.iter().sum::<f32>() / env.len() as f32;
    for v in &mut env {
        *v -= mean;
    }
    let env_rate = sample_rate as f32 / hop as f32;
    let min_lag = (env_rate * 60.0 / 180.0).round() as usize;
    let max_lag = (env_rate * 60.0 / 70.0).round() as usize;
    let max_lag = max_lag.min(env.len() / 2);
    if max_lag <= min_lag {
        return None;
    }
    let mut best_lag = min_lag;
    let mut best = 0.0f32;
    for lag in min_lag..=max_lag {
        let mut corr = 0.0f32;
        let mut a = 0.0f32;
        let mut b = 0.0f32;
        for i in 0..env.len() - lag {
            corr += env[i] * env[i + lag];
            a += env[i] * env[i];
            b += env[i + lag] * env[i + lag];
        }
        let norm = (a * b).sqrt();
        let score = if norm > 1.0e-8 { corr / norm } else { 0.0 };
        if score > best {
            best = score;
            best_lag = lag;
        }
    }
    if best < 0.12 || best_lag == 0 {
        return None;
    }
    Some(60.0 * env_rate / best_lag as f32)
}

pub fn estimate_key(mono: &[f32], sample_rate: u32) -> Option<String> {
    if sample_rate == 0 || mono.len() < sample_rate as usize / 2 {
        return None;
    }
    let step = (sample_rate / 4_000).max(1) as usize;
    let dec: Vec<f32> = mono.iter().step_by(step).copied().take(4_000 * 6).collect();
    if dec.len() < 1_000 {
        return None;
    }
    let dec_rate = sample_rate as f32 / step as f32;
    let mut chroma = [0.0f32; 12];
    let c3 = 130.8128f32;
    for offset in 0..36 {
        let freq = c3 * 2.0f32.powf(offset as f32 / 12.0);
        if freq >= dec_rate * 0.45 {
            break;
        }
        chroma[offset % 12] += goertzel(&dec, freq, dec_rate);
    }
    let sum: f32 = chroma.iter().sum();
    if sum < 1.0e-6 {
        return None;
    }
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    const MAJOR: [f32; 12] = [
        6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
    ];
    const MINOR: [f32; 12] = [
        6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
    ];
    let mut best = f32::MIN;
    let mut name = None;
    for tonic in 0..12 {
        let mut major = 0.0f32;
        let mut minor = 0.0f32;
        for i in 0..12 {
            let bin = chroma[(tonic + i) % 12];
            major += bin * MAJOR[i];
            minor += bin * MINOR[i];
        }
        if major > best {
            best = major;
            name = Some(format!("{} major", NAMES[tonic]));
        }
        if minor > best {
            best = minor;
            name = Some(format!("{} minor", NAMES[tonic]));
        }
    }
    name
}

pub fn separate_to_dir(
    source: &Path,
    start_frame: u64,
    end_frame: u64,
    dir: &Path,
) -> Result<Stems, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut reader = Reader::open(source)?;
    let rate = reader.rate().max(1);
    let end_frame = end_frame.max(start_frame);
    reader.seek_frame(start_frame)?;
    let want = (end_frame - start_frame) as usize;
    let mut left = Vec::with_capacity(want.min(8_000_000));
    let mut right = Vec::with_capacity(want.min(8_000_000));
    let mut got = 0usize;
    while got < want {
        let n = (want - got).min(16_384);
        let block = reader.read_chunk(n)?;
        if block.is_empty() {
            break;
        }
        for frame in block.chunks_exact(2) {
            left.push(frame[0]);
            right.push(frame[1]);
            got += 1;
            if got >= want {
                break;
            }
        }
        if block.len() < n * 2 {
            break;
        }
    }
    if left.is_empty() {
        return Err("That track has no audio to separate.".into());
    }

    let mut paths: [PathBuf; 4] = Default::default();
    let mut writers = Vec::with_capacity(4);
    for (i, name) in STEM_FILES.iter().enumerate() {
        let path = dir.join(name);
        writers.push(Writer::create(&path, rate)?);
        paths[i] = path;
    }
    let mut peaks = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    let mut acc = [0.0f32; 4];
    let mut filled = 0usize;
    let mut frames = 0u64;
    let block = (rate as usize).saturating_mul(8).max(FFT_SIZE * 4);
    let pad = (rate as usize / 2).max(FFT_SIZE);
    let mut pos = 0usize;
    while pos < left.len() {
        let end = (pos + block).min(left.len());
        let ctx_a = pos.saturating_sub(pad);
        let ctx_b = (end + pad).min(left.len());
        let stems = split_block(&left[ctx_a..ctx_b], &right[ctx_a..ctx_b], rate);
        let skip = pos - ctx_a;
        let keep = end - pos;
        for frame in 0..keep {
            let i = skip + frame;
            for stem in 0..4 {
                let l = stems[stem][i * 2];
                let r = stems[stem][i * 2 + 1];
                writers[stem].write_stereo(l, r)?;
                acc[stem] = acc[stem].max(l.abs()).max(r.abs());
            }
            filled += 1;
            frames += 1;
            if filled >= PEAK_HOP {
                for stem in 0..4 {
                    peaks[stem].push(acc[stem]);
                    acc[stem] = 0.0;
                }
                filled = 0;
            }
        }
        pos = end;
    }
    if filled > 0 {
        for stem in 0..4 {
            peaks[stem].push(acc[stem]);
        }
    }
    for writer in writers {
        writer.finish()?;
    }
    for path in &paths {
        lift_stem(path, frames, rate)?;
    }
    let mut peak_arr: [Vec<f32>; 4] = Default::default();
    for (i, peak) in peaks.into_iter().enumerate() {
        peak_arr[i] = normalize_peaks(peak);
    }
    Ok(Stems {
        rate,
        frames,
        paths,
        peaks: peak_arr,
    })
}

const FFT_SIZE: usize = 2048;
const HOP: usize = 512;

/// Vocals, bass, guitar, drums. Each buffer is stereo interleaved and matches `left.len()`.
fn split_block(left: &[f32], right: &[f32], rate: u32) -> [Vec<f32>; 4] {
    let n = left.len().min(right.len());
    if n == 0 {
        return Default::default();
    }
    let spec_l = stft(&left[..n]);
    let spec_r = stft(&right[..n]);
    let frames = spec_l.len() / FFT_SIZE;
    let bins = FFT_SIZE / 2 + 1;
    let mag_l = half_mags(&spec_l, frames, bins);
    let mag_r = half_mags(&spec_r, frames, bins);
    let harm_l = median_time(&mag_l, frames, bins, 8);
    let perc_l = median_freq(&mag_l, frames, bins, 8);
    let harm_r = median_time(&mag_r, frames, bins, 8);
    let perc_r = median_freq(&mag_r, frames, bins, 8);

    let mut masked_l = spec_l.clone();
    let mut masked_r = spec_r.clone();
    let mut out_l = [vec![0.0f32; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]];
    let mut out_r = [vec![0.0f32; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]];
    let rate_f = rate.max(1) as f32;
    for stem in 0..4 {
        apply_stem_mask(
            &spec_l,
            &spec_r,
            &harm_l,
            &perc_l,
            &harm_r,
            &perc_r,
            frames,
            bins,
            rate_f,
            stem,
            &mut masked_l,
            &mut masked_r,
        );
        istft_into(&masked_l, &mut out_l[stem]);
        istft_into(&masked_r, &mut out_r[stem]);
    }
    let mut stereo = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for stem in 0..4 {
        let mut mix = Vec::with_capacity(n * 2);
        for i in 0..n {
            mix.push(out_l[stem][i]);
            mix.push(out_r[stem][i]);
        }
        stereo[stem] = mix;
    }
    stereo
}

fn stft(channel: &[f32]) -> Vec<rustfft::num_complex::Complex<f32>> {
    use rustfft::num_complex::Complex;
    use rustfft::FftPlanner;
    let window = hann(FFT_SIZE);
    let n_frames = if channel.is_empty() {
        0
    } else {
        channel.len().saturating_sub(1) / HOP + 1
    };
    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(FFT_SIZE);
    let mut spec = vec![Complex::new(0.0, 0.0); n_frames * FFT_SIZE];
    let mut buf = vec![Complex::new(0.0, 0.0); FFT_SIZE];
    for frame in 0..n_frames {
        let start = frame * HOP;
        for i in 0..FFT_SIZE {
            let sample = channel.get(start + i).copied().unwrap_or(0.0) * window[i];
            buf[i] = Complex::new(sample, 0.0);
        }
        fft.process(&mut buf);
        spec[frame * FFT_SIZE..(frame + 1) * FFT_SIZE].copy_from_slice(&buf);
    }
    spec
}

fn istft_into(spec: &[rustfft::num_complex::Complex<f32>], out: &mut [f32]) {
    use rustfft::FftPlanner;
    let window = hann(FFT_SIZE);
    let frames = spec.len() / FFT_SIZE;
    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_inverse(FFT_SIZE);
    let mut buf = spec.to_vec();
    let mut weight = vec![0.0f32; out.len()];
    for sample in out.iter_mut() {
        *sample = 0.0;
    }
    let scale = 1.0 / FFT_SIZE as f32;
    for frame in 0..frames {
        let start = frame * HOP;
        let slice = &mut buf[frame * FFT_SIZE..(frame + 1) * FFT_SIZE];
        fft.process(slice);
        for i in 0..FFT_SIZE {
            let at = start + i;
            if at >= out.len() {
                break;
            }
            out[at] += slice[i].re * scale * window[i];
            weight[at] += window[i] * window[i];
        }
    }
    for (sample, w) in out.iter_mut().zip(weight) {
        if w > 1.0e-4 {
            *sample /= w;
        }
    }
}

fn half_mags(spec: &[rustfft::num_complex::Complex<f32>], frames: usize, bins: usize) -> Vec<f32> {
    let mut mag = vec![0.0f32; frames * bins];
    for frame in 0..frames {
        for bin in 0..bins {
            mag[frame * bins + bin] = spec[frame * FFT_SIZE + bin].norm();
        }
    }
    mag
}

fn apply_stem_mask(
    spec_l: &[rustfft::num_complex::Complex<f32>],
    spec_r: &[rustfft::num_complex::Complex<f32>],
    harm_l: &[f32],
    perc_l: &[f32],
    harm_r: &[f32],
    perc_r: &[f32],
    frames: usize,
    bins: usize,
    rate: f32,
    stem: usize,
    out_l: &mut [rustfft::num_complex::Complex<f32>],
    out_r: &mut [rustfft::num_complex::Complex<f32>],
) {
    for frame in 0..frames {
        for bin in 0..bins {
            let freq = bin as f32 * rate / FFT_SIZE as f32;
            let l = spec_l[frame * FFT_SIZE + bin];
            let r = spec_r[frame * FFT_SIZE + bin];
            let mid = (l + r).norm();
            let side = (l - r).norm();
            let center = mid / (mid + side + 1.0e-8);
            let base = frame * bins + bin;
            let masks_l = stem_masks(harm_l[base], perc_l[base], freq, center);
            let masks_r = stem_masks(harm_r[base], perc_r[base], freq, center);
            let gain_l = masks_l[stem];
            let gain_r = masks_r[stem];
            let dst = frame * FFT_SIZE + bin;
            out_l[dst] = l * gain_l;
            out_r[dst] = r * gain_r;
            if bin != 0 && bin != FFT_SIZE / 2 {
                let mirror = frame * FFT_SIZE + (FFT_SIZE - bin);
                out_l[mirror] = spec_l[mirror] * gain_l;
                out_r[mirror] = spec_r[mirror] * gain_r;
            }
        }
    }
}

/// vocals, bass, guitar, drums. The four weights sum to 1.
fn stem_masks(harmonic: f32, percussive: f32, freq: f32, center: f32) -> [f32; 4] {
    let hp = harmonic * harmonic;
    let pp = percussive * percussive;
    let perc = pp / (pp + hp + 1.0e-12);
    let harm = 1.0 - perc;
    let low = smoother(220.0, 80.0, freq);
    let voice = smoother(140.0, 280.0, freq) * smoother(5600.0, 2600.0, freq);
    let centered = center.clamp(0.0, 1.0);
    let bass = harm * low * (0.4 + 0.6 * centered);
    let vocal = harm * (1.0 - low) * voice * (0.2 + 0.8 * centered);
    let guitar = (harm - bass - vocal).max(0.0);
    let drum = perc;
    let sum = bass + vocal + guitar + drum;
    if sum < 1.0e-6 {
        return [0.0; 4];
    }
    let scale = 1.0 / sum;
    [vocal * scale, bass * scale, guitar * scale, drum * scale]
}

fn smoother(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn hann(n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos())
        .collect()
}

fn median_time(mag: &[f32], frames: usize, bins: usize, radius: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; mag.len()];
    let mut window = vec![0.0f32; radius * 2 + 1];
    for bin in 0..bins {
        for frame in 0..frames {
            let a = frame.saturating_sub(radius);
            let b = (frame + radius + 1).min(frames);
            let mut n = 0;
            for t in a..b {
                window[n] = mag[t * bins + bin];
                n += 1;
            }
            out[frame * bins + bin] = median_of(&mut window[..n]);
        }
    }
    out
}

fn median_freq(mag: &[f32], frames: usize, bins: usize, radius: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; mag.len()];
    let mut window = vec![0.0f32; radius * 2 + 1];
    for frame in 0..frames {
        for bin in 0..bins {
            let a = bin.saturating_sub(radius);
            let b = (bin + radius + 1).min(bins);
            let mut n = 0;
            for k in a..b {
                window[n] = mag[frame * bins + k];
                n += 1;
            }
            out[frame * bins + bin] = median_of(&mut window[..n]);
        }
    }
    out
}

fn median_of(window: &mut [f32]) -> f32 {
    if window.is_empty() {
        return 0.0;
    }
    window.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    window[window.len() / 2]
}

fn lift_stem(path: &Path, frames: u64, rate: u32) -> Result<(), String> {
    if frames == 0 {
        return Ok(());
    }
    let (mut samples, file_rate) = wavio::read_stereo(path, 0, frames)?;
    let peak = samples.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
    if peak < 0.012 || peak > 0.9 {
        return Ok(());
    }
    let gain = (0.89 / peak).min(5.0);
    if gain <= 1.03 {
        return Ok(());
    }
    for sample in &mut samples {
        *sample *= gain;
    }
    wavio::write_stereo_file(path, &samples, file_rate.max(rate))
}

pub fn slice_peaks(peaks: &[f32], hop: usize, rate: u32, start: f64, end: f64) -> Vec<f32> {
    if hop == 0 || rate == 0 || peaks.is_empty() {
        return Vec::new();
    }
    let a = ((start.max(0.0) * rate as f64) / hop as f64) as usize;
    let b = ((end.max(0.0) * rate as f64) / hop as f64) as usize;
    let b = b.min(peaks.len());
    if a >= b || a >= peaks.len() {
        return Vec::new();
    }
    peaks[a..b].to_vec()
}

#[derive(Clone, Copy)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    pub fn lowpass(sample_rate: f32, freq: f32, q: f32) -> Self {
        let freq = freq.clamp(10.0, sample_rate * 0.45);
        let w0 = std::f32::consts::TAU * freq / sample_rate;
        let alpha = w0.sin() / (2.0 * q.max(0.05));
        let cos = w0.cos();
        Self::from_coeffs(
            (1.0 - cos) * 0.5,
            1.0 - cos,
            (1.0 - cos) * 0.5,
            1.0 + alpha,
            -2.0 * cos,
            1.0 - alpha,
        )
    }

    pub fn highpass(sample_rate: f32, freq: f32, q: f32) -> Self {
        let freq = freq.clamp(10.0, sample_rate * 0.45);
        let w0 = std::f32::consts::TAU * freq / sample_rate;
        let alpha = w0.sin() / (2.0 * q.max(0.05));
        let cos = w0.cos();
        Self::from_coeffs(
            (1.0 + cos) * 0.5,
            -(1.0 + cos),
            (1.0 + cos) * 0.5,
            1.0 + alpha,
            -2.0 * cos,
            1.0 - alpha,
        )
    }

    fn from_coeffs(b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) -> Self {
        let inv = 1.0 / a0;
        Self {
            b0: b0 * inv,
            b1: b1 * inv,
            b2: b2 * inv,
            a1: a1 * inv,
            a2: a2 * inv,
            z1: 0.0,
            z2: 0.0,
        }
    }

    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

fn normalize_peaks(mut peaks: Vec<f32>) -> Vec<f32> {
    let max = peaks.iter().copied().fold(0.0f32, f32::max);
    if max > 1.0e-6 {
        for p in &mut peaks {
            *p = (*p / max).clamp(0.0, 1.0);
        }
    }
    peaks
}

fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let energy = samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
    energy.sqrt()
}

fn goertzel(samples: &[f32], freq: f32, sample_rate: f32) -> f32 {
    let n = samples.len() as f32;
    let k = (0.5 + n * freq / sample_rate).floor();
    let w = std::f32::consts::TAU * k / n;
    let coeff = 2.0 * w.cos();
    let mut s0 = 0.0f32;
    let mut s1 = 0.0f32;
    let mut s2 = 0.0f32;
    for &sample in samples {
        s0 = sample + coeff * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_two_songs_and_drops_a_short_blip() {
        let mut peaks = vec![0.0f32; 52];
        for i in 2..16 {
            peaks[i] = 0.8;
        }
        for i in 23..39 {
            peaks[i] = 0.75;
        }
        peaks[48] = 0.9;
        let split = find_segments(&peaks, 1000, 1000, 8.0, 2.0);
        assert_eq!(split.songs.len(), 2, "{split:?}");
        assert!(split.skipped >= 1);
        assert!((split.songs[0].1 - split.songs[0].0 - 14.0).abs() < 0.01);
    }

    #[test]
    fn keeps_a_quiet_passage_and_a_short_stop_inside_one_song() {
        let mut peaks = vec![0.04f32; 700];
        for i in 20..220 {
            peaks[i] = 0.82;
        }
        for i in 220..260 {
            peaks[i] = 0.2;
        }
        for i in 260..520 {
            peaks[i] = 0.78;
        }
        let split = find_segments(&peaks, 100, 1000, 8.0, 5.0);
        assert_eq!(split.songs.len(), 1, "{split:?}");

        for i in 220..250 {
            peaks[i] = 0.0;
        }
        let split = find_segments(&peaks, 100, 1000, 8.0, 5.0);
        assert_eq!(split.songs.len(), 1, "a 3s stop is still one song: {split:?}");
    }

    #[test]
    fn splits_only_after_a_real_stop() {
        let mut peaks = vec![0.04f32; 700];
        for i in 20..220 {
            peaks[i] = 0.82;
        }
        for i in 220..300 {
            peaks[i] = 0.0;
        }
        for i in 300..520 {
            peaks[i] = 0.78;
        }
        let split = find_segments(&peaks, 100, 1000, 8.0, 5.0);
        assert_eq!(split.songs.len(), 2, "{split:?}");
        assert!(split.songs[0].1 < 23.0, "first end {}", split.songs[0].1);
        assert!(split.songs[1].0 > 28.0, "second start {}", split.songs[1].0);
    }

    #[test]
    fn bridges_a_short_gap_inside_one_song() {
        let mut peaks = vec![0.0f32; 30];
        for i in 2..12 {
            peaks[i] = 0.7;
        }
        for i in 13..24 {
            peaks[i] = 0.7;
        }
        let split = find_segments(&peaks, 1000, 1000, 8.0, 2.0);
        assert_eq!(split.songs.len(), 1, "{split:?}");
    }

    #[test]
    fn trims_the_quiet_lead_in_and_tail_to_a_short_pad() {
        let mut peaks = vec![0.05f32; 200];
        for i in 40..140 {
            peaks[i] = 0.8;
        }
        let split = find_segments(&peaks, 100, 1000, 8.0, 2.0);
        assert_eq!(split.songs.len(), 1, "{split:?}");
        let (start, end) = split.songs[0];
        assert!(start > 3.4 && start < 4.0, "start {start}");
        assert!(end > 14.0 && end < 14.6, "end {end}");
    }

    #[test]
    fn splits_a_long_take_when_stops_are_broken_by_short_spikes() {
        // 0.1 s bins. A body longer than five minutes, with a 2.5 s stop that
        // contains a short spike. The first pass leaves it glued; the long-song
        // pass has to cut it.
        let hop = 100usize;
        let rate = 1000u32;
        let mut peaks = vec![0.02f32; 4200];
        for i in 20..2100 {
            peaks[i] = 0.55;
        }
        for i in 2125..4100 {
            peaks[i] = 0.52;
        }
        peaks[2110] = 0.40;
        let split = find_segments(&peaks, hop, rate, 8.0, 5.0);
        assert_eq!(split.songs.len(), 2, "{split:?}");
    }

    #[test]
    fn real_takes_keep_the_rehearsal_songs() {
        let takes = [
            (
                r"C:\Users\VidarPettersen\AppData\Roaming\GainForge\GainForge\data\projects\105\recordings\rec_262.wav",
                13usize,
            ),
            (
                r"C:\Users\VidarPettersen\AppData\Roaming\GainForge\GainForge\data\projects\86\recordings\rec_135.wav",
                13usize,
            ),
        ];
        for (path, expect) in takes {
            let path = std::path::Path::new(path);
            if !path.exists() {
                continue;
            }
            let info = crate::wavio::scan(path, PEAK_HOP).expect("scan take");
            let mut split = find_segments(&info.peaks, PEAK_HOP, info.rate, 8.0, 5.0);
            eprintln!("peaks {} -> {split:?}", path.display());
            let (mono, rate) = crate::wavio::read_mono(path, 0, info.frames).expect("read take");
            split = refine_split_with_audio(split, &mono, rate, 8.0);
            eprintln!("audio {} -> {split:?}", path.display());
            assert_eq!(split.songs.len(), expect, "{} -> {split:?}", path.display());
        }
    }

    #[test]
    fn drops_a_short_jam_when_the_take_has_full_songs() {
        let hop = 100usize;
        let rate = 1000u32;
        let mut peaks = vec![0.02f32; 5200];
        for i in 20..1820 {
            peaks[i] = 0.62;
        }
        for i in 2000..3800 {
            peaks[i] = 0.60;
        }
        for i in 4000..4300 {
            peaks[i] = 0.58;
        }
        let split = find_segments(&peaks, hop, rate, 8.0, 5.0);
        assert_eq!(split.songs.len(), 2, "{split:?}");
        assert!(split.skipped >= 1, "{split:?}");
    }

    #[test]
    fn keeps_a_short_stop_inside_a_normal_length_song() {
        let hop = 100usize;
        let rate = 1000u32;
        let mut peaks = vec![0.02f32; 1800];
        for i in 20..900 {
            peaks[i] = 0.55;
        }
        for i in 925..1700 {
            peaks[i] = 0.52;
        }
        let split = find_segments(&peaks, hop, rate, 8.0, 5.0);
        assert_eq!(split.songs.len(), 1, "{split:?}");
    }

    #[test]
    fn silence_is_not_musical_and_a_tone_is() {
        let silence = vec![0.0f32; 8_000];
        assert!(!is_musical(&silence, 8_000));
        let mut tone = Vec::with_capacity(8_000);
        for i in 0..8_000 {
            let t = i as f32 / 8_000.0;
            tone.push((std::f32::consts::TAU * 110.0 * t).sin() * 0.4);
        }
        assert!(is_musical(&tone, 8_000));
    }

    #[test]
    fn tempo_of_a_click_track_is_near_120() {
        let sr = 16_000u32;
        let mut mono = vec![0.0f32; sr as usize * 8];
        let period = sr as usize / 2;
        for i in (0..mono.len()).step_by(period) {
            for k in 0..40 {
                if i + k < mono.len() {
                    mono[i + k] = (1.0 - k as f32 / 40.0) * 0.9;
                }
            }
        }
        let bpm = estimate_tempo(&mono, sr).expect("tempo");
        assert!((bpm - 120.0).abs() < 5.0, "got {bpm}");
    }

    #[test]
    fn key_of_a440_is_a() {
        let sr = 16_000u32;
        let mut mono = Vec::with_capacity(sr as usize * 2);
        for i in 0..sr as usize * 2 {
            let t = i as f32 / sr as f32;
            mono.push((std::f32::consts::TAU * 440.0 * t).sin() * 0.5);
        }
        let key = estimate_key(&mono, sr).expect("key");
        assert!(key.starts_with('A'), "got {key}");
    }

    #[test]
    fn lowpass_rejects_a_high_tone() {
        let sr = 48_000.0f32;
        let mut low = Biquad::lowpass(sr, 200.0, 0.707);
        let mut high_energy = 0.0f32;
        let mut low_energy = 0.0f32;
        for i in 0..4_000 {
            let t = i as f32 / sr;
            let high = (std::f32::consts::TAU * 8_000.0 * t).sin();
            let yh = low.process(high);
            high_energy += yh * yh;
        }
        let mut low = Biquad::lowpass(sr, 200.0, 0.707);
        for i in 0..4_000 {
            let t = i as f32 / sr;
            let fundamental = (std::f32::consts::TAU * 80.0 * t).sin();
            let y = low.process(fundamental);
            low_energy += y * y;
        }
        assert!(
            high_energy * 8.0 < low_energy,
            "high {high_energy} low {low_energy}"
        );
    }

    #[test]
    fn stems_send_a_low_tone_to_bass_and_a_mid_tone_to_vocals() {
        let sr = 16_000u32;
        let n = sr as usize * 2;
        let tone = |freq: f32| -> (Vec<f32>, Vec<f32>) {
            let mut left = vec![0.0f32; n];
            let mut right = vec![0.0f32; n];
            for i in 0..n {
                let t = i as f32 / sr as f32;
                let s = (std::f32::consts::TAU * freq * t).sin() * 0.5;
                left[i] = s;
                right[i] = s;
            }
            (left, right)
        };
        let (left, right) = tone(90.0);
        let stems = split_block(&left, &right, sr);
        let bass = rms(&stems[1]);
        assert!(
            bass > rms(&stems[0]) * 1.8 && bass > rms(&stems[2]) * 1.8 && bass > rms(&stems[3]) * 1.8,
            "bass {bass} vocal {} guitar {} drums {}",
            rms(&stems[0]),
            rms(&stems[2]),
            rms(&stems[3])
        );
        let (left, right) = tone(1000.0);
        let stems = split_block(&left, &right, sr);
        let vocal = rms(&stems[0]);
        assert!(
            vocal > rms(&stems[1]) * 1.5 && vocal > rms(&stems[3]) * 1.5,
            "vocal {vocal} bass {} drums {}",
            rms(&stems[1]),
            rms(&stems[3])
        );
    }
}
