//! Decode an MP3 into the 16-bit stereo WAV files the rest of the app uses.
//! Encode exported tracks back to MP3 when that is the chosen format.

use std::fs::File;
use std::path::Path;

use shine_rs::mp3_encoder::{encode_pcm_to_mp3, Mp3EncoderConfig, StereoMode};

use crate::wavio::{self, Writer};

const MP3_BITRATE: u32 = 192;
const MP3_RATES: [u32; 3] = [32_000, 44_100, 48_000];

pub fn decode_to_wav(src: &Path, dest: &Path) -> Result<(), String> {
    let file = File::open(src).map_err(|err| err.to_string())?;
    let mut decoder = minimp3::Decoder::new(file);
    let mut writer: Option<Writer> = None;
    let mut rate = 0u32;
    loop {
        match decoder.next_frame() {
            Ok(frame) => {
                if frame.channels == 0 || frame.data.is_empty() {
                    continue;
                }
                let frame_rate = frame.sample_rate.max(1) as u32;
                if writer.is_none() {
                    rate = frame_rate;
                    writer = Some(Writer::create(dest, rate)?);
                }
                let out = writer.as_mut().unwrap();
                if frame_rate != rate {
                    return Err("That MP3 changes sample rate mid-file.".into());
                }
                let channels = frame.channels.max(1);
                for sample in frame.data.chunks(channels) {
                    let left = sample.first().copied().unwrap_or(0) as f32 / 32768.0;
                    let right = if channels > 1 {
                        sample[1] as f32 / 32768.0
                    } else {
                        left
                    };
                    out.write_stereo(left, right)?;
                }
            }
            Err(minimp3::Error::Eof) => break,
            Err(minimp3::Error::SkippedData) => continue,
            Err(err) => return Err(err.to_string()),
        }
    }
    match writer {
        Some(writer) => writer.finish(),
        None => Err("That MP3 has no audio frames.".into()),
    }
}

pub fn write_stereo_file(path: &Path, interleaved: &[f32], rate: u32) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    let rate = rate.max(1);
    let target = nearest_rate(rate);
    let samples = if target == rate {
        interleaved.to_vec()
    } else {
        resample_stereo(interleaved, rate, target)
    };
    let pcm: Vec<i16> = samples.iter().copied().map(wavio::to_i16).collect();
    let config = Mp3EncoderConfig::new()
        .sample_rate(target)
        .bitrate(MP3_BITRATE)
        .channels(2)
        .stereo_mode(StereoMode::JointStereo);
    let bytes = encode_pcm_to_mp3(config, &pcm).map_err(|err| err.to_string())?;
    std::fs::write(path, bytes).map_err(|err| err.to_string())
}

fn nearest_rate(rate: u32) -> u32 {
    MP3_RATES
        .iter()
        .copied()
        .min_by_key(|candidate| candidate.abs_diff(rate))
        .unwrap_or(44_100)
}

fn resample_stereo(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    let frames = input.len() / 2;
    if frames == 0 || from == 0 {
        return Vec::new();
    }
    let out_frames = ((frames as u64 * to as u64) / from as u64).max(1) as usize;
    let mut out = Vec::with_capacity(out_frames * 2);
    let last = frames - 1;
    for index in 0..out_frames {
        let src = index as f64 * from as f64 / to as f64;
        let left = src.floor() as usize;
        let right = (left + 1).min(last);
        let frac = (src - left as f64) as f32;
        let l0 = left.min(last);
        out.push(input[l0 * 2] + (input[right * 2] - input[l0 * 2]) * frac);
        out.push(input[l0 * 2 + 1] + (input[right * 2 + 1] - input[l0 * 2 + 1]) * frac);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_an_mp3_into_wav() {
        let Ok(src) = std::env::var("GF_MP3") else {
            return;
        };
        let dest = std::env::temp_dir().join("gainforge-mp3-test.wav");
        decode_to_wav(Path::new(&src), &dest).expect("mp3 decode");
        let info = crate::wavio::scan(&dest, 1024).expect("wav scan");
        assert!(info.frames > 1000);
        let _ = std::fs::remove_file(dest);
    }

    #[test]
    fn encodes_stereo_pcm_to_mp3() {
        let rate = 44_100u32;
        let frames = rate as usize / 5;
        let mut samples = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let t = i as f32 / rate as f32;
            let sample = (t * 440.0 * std::f32::consts::TAU).sin() * 0.2;
            samples.push(sample);
            samples.push(sample);
        }
        let dest = std::env::temp_dir().join("gainforge-mp3-encode-test.mp3");
        write_stereo_file(&dest, &samples, rate).expect("mp3 encode");
        let wav = std::env::temp_dir().join("gainforge-mp3-encode-test.wav");
        decode_to_wav(&dest, &wav).expect("mp3 decode");
        let info = crate::wavio::scan(&wav, 1024).expect("wav scan");
        assert!(info.frames > 1000);
        let _ = std::fs::remove_file(dest);
        let _ = std::fs::remove_file(wav);
    }
}
