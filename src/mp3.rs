//! Decode an MP3 into the 16-bit stereo WAV files the rest of the app uses.

use std::fs::File;
use std::path::Path;

use crate::wavio::Writer;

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
}
