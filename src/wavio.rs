//! Minimal WAV reading and writing. Recordings are 16-bit stereo.

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

use hound::{SampleFormat, WavReader, WavSpec, WavWriter};

pub struct Info {
    pub rate: u32,
    pub frames: u64,
    pub peaks: Vec<f32>,
}

pub fn scan(path: &Path, hop: usize) -> Result<Info, String> {
    let mut reader = open(path)?;
    let rate = reader.rate;
    let mut frames = 0u64;
    let mut peaks = Vec::new();
    let mut acc = 0.0f32;
    let mut filled = 0usize;
    let hop = hop.max(1);
    loop {
        let chunk = reader.read_chunk(hop)?;
        if chunk.is_empty() {
            break;
        }
        let n = chunk.len() / 2;
        for frame in chunk.chunks_exact(2) {
            acc = acc.max(frame[0].abs()).max(frame[1].abs());
            filled += 1;
            frames += 1;
            if filled >= hop {
                peaks.push(acc);
                acc = 0.0;
                filled = 0;
            }
        }
        if n == 0 {
            break;
        }
    }
    if filled > 0 {
        peaks.push(acc);
    }
    Ok(Info {
        rate,
        frames,
        peaks,
    })
}

/// Peak of each column across `frames`, starting at `start_frame`.
pub fn column_peaks(
    path: &Path,
    start_frame: u64,
    frames: u64,
    columns: usize,
) -> Result<Vec<f32>, String> {
    let columns = columns.max(1);
    let (samples, _) = read_stereo(path, start_frame, frames.max(1))?;
    let got = samples.len() / 2;
    let mut peaks = vec![0.0f32; columns];
    if got == 0 {
        return Ok(peaks);
    }
    for (col, peak) in peaks.iter_mut().enumerate() {
        let a = col * got / columns;
        let b = ((col + 1) * got / columns).max(a + 1).min(got);
        let mut value = 0.0f32;
        for frame in a..b {
            value = value
                .max(samples[frame * 2].abs())
                .max(samples[frame * 2 + 1].abs());
        }
        *peak = value;
    }
    Ok(peaks)
}

pub fn read_stereo(path: &Path, start_frame: u64, frames: u64) -> Result<(Vec<f32>, u32), String> {
    let mut reader = open(path)?;
    reader.seek_frame(start_frame)?;
    let samples = reader.read_chunk(frames as usize)?;
    Ok((samples, reader.rate))
}

pub fn read_mono(path: &Path, start_frame: u64, frames: u64) -> Result<(Vec<f32>, u32), String> {
    let (stereo, rate) = read_stereo(path, start_frame, frames)?;
    let mono = stereo
        .chunks_exact(2)
        .map(|c| (c[0] + c[1]) * 0.5)
        .collect();
    Ok((mono, rate))
}

pub struct Reader {
    inner: WavReader<BufReader<File>>,
    rate: u32,
    channels: u16,
    format: SampleFormat,
    bits: u16,
}

impl Reader {
    pub fn open(path: &Path) -> Result<Self, String> {
        open(path)
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    pub fn seek_frame(&mut self, frame: u64) -> Result<(), String> {
        // Hound counts frames and applies the channel count itself.
        if frame > u32::MAX as u64 {
            return Err("that position is past what the WAV reader can seek".into());
        }
        self.inner
            .seek(frame as u32)
            .map_err(|e| e.to_string())
    }

    /// Stereo interleaved, shorter than `frames` at end of file.
    pub fn read_chunk(&mut self, frames: usize) -> Result<Vec<f32>, String> {
        if frames == 0 {
            return Ok(Vec::new());
        }
        let mut out = Vec::with_capacity(frames * 2);
        match self.format {
            SampleFormat::Float => {
                let mut it = self.inner.samples::<f32>();
                for _ in 0..frames {
                    let Some(l) = next_sample(&mut it)? else {
                        break;
                    };
                    let r = if self.channels > 1 {
                        next_sample(&mut it)?.unwrap_or(l)
                    } else {
                        l
                    };
                    for _ in 2..self.channels {
                        let _ = next_sample(&mut it)?;
                    }
                    out.push(l);
                    out.push(r);
                }
            }
            SampleFormat::Int => {
                let denom = int_scale(self.bits);
                let mut it = self.inner.samples::<i32>();
                for _ in 0..frames {
                    let Some(l) = next_sample(&mut it)? else {
                        break;
                    };
                    let r = if self.channels > 1 {
                        next_sample(&mut it)?.unwrap_or(l)
                    } else {
                        l
                    };
                    for _ in 2..self.channels {
                        let _ = next_sample(&mut it)?;
                    }
                    out.push(l as f32 / denom);
                    out.push(r as f32 / denom);
                }
            }
        }
        Ok(out)
    }
}

pub struct Writer {
    inner: WavWriter<BufWriter<File>>,
}

impl Writer {
    pub fn create(path: &Path, rate: u32) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let spec = WavSpec {
            channels: 2,
            sample_rate: rate.max(1),
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let inner = WavWriter::create(path, spec).map_err(|e| e.to_string())?;
        Ok(Self { inner })
    }

    pub fn write_stereo(&mut self, l: f32, r: f32) -> Result<(), String> {
        self.inner
            .write_sample(to_i16(l))
            .map_err(|e| e.to_string())?;
        self.inner
            .write_sample(to_i16(r))
            .map_err(|e| e.to_string())
    }

    pub fn write_block(&mut self, interleaved: &[f32]) -> Result<(), String> {
        for frame in interleaved.chunks_exact(2) {
            self.write_stereo(frame[0], frame[1])?;
        }
        Ok(())
    }

    pub fn finish(self) -> Result<(), String> {
        self.inner.finalize().map_err(|e| e.to_string())
    }
}

pub fn write_stereo_file(path: &Path, interleaved: &[f32], rate: u32) -> Result<(), String> {
    let mut w = Writer::create(path, rate)?;
    w.write_block(interleaved)?;
    w.finish()
}

fn open(path: &Path) -> Result<Reader, String> {
    let inner = WavReader::open(path).map_err(|e| e.to_string())?;
    let spec = inner.spec();
    Ok(Reader {
        rate: spec.sample_rate,
        channels: spec.channels.max(1),
        format: spec.sample_format,
        bits: spec.bits_per_sample,
        inner,
    })
}

fn next_sample<T>(
    it: &mut dyn Iterator<Item = Result<T, hound::Error>>,
) -> Result<Option<T>, String> {
    match it.next() {
        Some(Ok(v)) => Ok(Some(v)),
        Some(Err(e)) => Err(e.to_string()),
        None => Ok(None),
    }
}

fn int_scale(bits: u16) -> f32 {
    let bits = bits.clamp(1, 31);
    (1i32 << (bits - 1)) as f32
}

pub fn to_i16(sample: f32) -> i16 {
    (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16
}

#[cfg(test)]
mod tests {
    use super::*;
    use hound::{SampleFormat, WavSpec, WavWriter};
    use std::path::Path;

    fn write_frames(path: &Path, channels: u16, frames: i16) {
        let spec = WavSpec {
            channels,
            sample_rate: 8_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let mut writer = WavWriter::create(path, spec).expect("wav");
        for frame in 0..frames {
            writer.write_sample(frame).expect("left");
            if channels > 1 {
                writer.write_sample(-frame).expect("right");
            }
        }
        writer.finalize().expect("finish");
    }

    fn sample(value: i16) -> f32 {
        value as f32 / 32_768.0
    }

    #[test]
    fn stereo_seek_reads_the_requested_frame() {
        let path = std::env::temp_dir().join("gainforge-seek-stereo.wav");
        write_frames(&path, 2, 40);
        let (got, rate) = read_stereo(&path, 10, 2).expect("read");
        let _ = std::fs::remove_file(&path);
        assert_eq!(rate, 8_000);
        assert_eq!(got, vec![sample(10), sample(-10), sample(11), sample(-11)]);
    }

    #[test]
    fn mono_seek_reads_the_requested_frame() {
        let path = std::env::temp_dir().join("gainforge-seek-mono.wav");
        write_frames(&path, 1, 40);
        let (got, rate) = read_stereo(&path, 10, 2).expect("read");
        let _ = std::fs::remove_file(&path);
        assert_eq!(rate, 8_000);
        assert_eq!(got, vec![sample(10), sample(10), sample(11), sample(11)]);
    }

    #[test]
    fn column_peaks_keep_a_spike_in_its_column() {
        let path = std::env::temp_dir().join("gainforge-column-peaks.wav");
        let spec = WavSpec {
            channels: 2,
            sample_rate: 8_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let mut writer = WavWriter::create(&path, spec).expect("wav");
        for frame in 0..40i16 {
            let sample = if frame == 30 { 20_000 } else { 100 };
            writer.write_sample(sample).expect("left");
            writer.write_sample(-sample).expect("right");
        }
        writer.finalize().expect("finish");
        let peaks = column_peaks(&path, 20, 20, 4).expect("peaks");
        let _ = std::fs::remove_file(&path);
        assert_eq!(peaks.len(), 4);
        let loud = peaks
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
            .map(|(index, _)| index);
        assert_eq!(loud, Some(2), "{peaks:?}");
        assert!(peaks[2] > 0.5, "{peaks:?}");
        assert!(peaks[0] < 0.05, "{peaks:?}");
    }
}
