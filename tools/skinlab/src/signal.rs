//! The music fed to the visualizations: a built-in test beat, or one of your songs. Each
//! video frame gets what Windows Media Player gives its plug-ins: 1024 waveform samples and
//! 1024 spectrum bins per channel, as bytes.

use anyhow::{Context, Result};
use std::f32::consts::PI;
use std::path::Path;

pub struct Audio {
    pub rate: u32,
    /// Interleaved stereo.
    pub samples: Vec<f32>,
}

impl Audio {
    /// A beat that moves every kind of visualization: kick on every beat, snare on 2 and 4,
    /// hi-hats in between, a bass line, a sweeping lead and a slow chord pad. 124 BPM.
    pub fn test_beat(seconds: f32) -> Audio {
        let rate = 44100u32;
        let n = (seconds * rate as f32) as usize;
        let beat = 60.0 / 124.0;
        let mut s = Vec::with_capacity(n * 2);
        let mut seed = 0x1234_5678u32;
        let mut noise = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed as f32 / u32::MAX as f32) * 2.0 - 1.0
        };
        let bass = [55.0, 55.0, 65.4, 73.4];
        let chord = [220.0, 277.2, 329.6, 415.3];
        for i in 0..n {
            let t = i as f32 / rate as f32;
            let b = t / beat;
            let in_beat = (b.fract()) * beat;
            let bar = (b / 4.0) as usize;
            let kick = (2.0 * PI * (50.0 + 90.0 * (-in_beat * 30.0).exp()) * in_beat).sin() * (-in_beat * 9.0).exp();
            let snare_t = ((b + 1.0) / 2.0).fract() * 2.0 * beat;
            let snare = if (b as usize) % 2 == 1 { noise() * (-snare_t * 18.0).exp() * 0.5 } else { 0.0 };
            let hat_t = ((b * 2.0).fract()) * beat / 2.0;
            let hat = noise() * (-hat_t * 60.0).exp() * 0.18;
            let f = bass[bar % 4];
            let bassline = (2.0 * PI * f * t).sin().signum() * 0.12 * (-in_beat * 2.0).exp();
            let lead_f = 440.0 * 2f32.powf(((t * 0.25).sin() * 12.0).round() / 12.0);
            let lead = (2.0 * PI * lead_f * t).sin() * 0.08 * (0.5 + 0.5 * (t * 0.7).sin());
            let pad: f32 = chord.iter().map(|c| (2.0 * PI * c * t).sin()).sum::<f32>() * 0.03;
            let pan = (t * 0.3).sin() * 0.3;
            let m = kick * 0.9 + bassline + pad;
            let l = m + snare + hat * (1.0 - pan) + lead * (1.0 + pan);
            let r = m + snare + hat * (1.0 + pan) + lead * (1.0 - pan);
            s.push((l * 0.7).clamp(-1.0, 1.0));
            s.push((r * 0.7).clamp(-1.0, 1.0));
        }
        Audio { rate, samples: s }
    }

    /// Decodes a FLAC / MP3 / WAV file (the first `seconds`, from `start` seconds in).
    pub fn from_file(path: &Path, start: f32, seconds: f32) -> Result<Audio> {
        use symphonia::core::audio::SampleBuffer;
        use symphonia::core::codecs::DecoderOptions;
        use symphonia::core::formats::FormatOptions;
        use symphonia::core::io::MediaSourceStream;
        use symphonia::core::meta::MetadataOptions;
        use symphonia::core::probe::Hint;
        let file = std::fs::File::open(path).with_context(|| format!("can't open {}", path.display()))?;
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        if let Some(e) = path.extension() {
            hint.with_extension(&e.to_string_lossy());
        }
        let probed = symphonia::default::get_probe().format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())?;
        let mut fmt = probed.format;
        let track = fmt.default_track().context("no audio track")?.clone();
        let rate = track.codec_params.sample_rate.unwrap_or(44100);
        let mut dec = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default())?;
        let skip = (start * rate as f32) as usize * 2;
        let want = (seconds * rate as f32) as usize * 2;
        let mut out = Vec::with_capacity(want);
        let mut seen = 0usize;
        while out.len() < want {
            let Ok(pkt) = fmt.next_packet() else { break };
            if pkt.track_id() != track.id {
                continue;
            }
            let Ok(buf) = dec.decode(&pkt) else { continue };
            let spec = *buf.spec();
            let mut sb = SampleBuffer::<f32>::new(buf.capacity() as u64, spec);
            sb.copy_interleaved_ref(buf);
            let ch = spec.channels.count().max(1);
            for frame in sb.samples().chunks(ch) {
                let (l, r) = (frame[0], if ch > 1 { frame[1] } else { frame[0] });
                if seen >= skip && out.len() < want {
                    out.push(l);
                    out.push(r);
                }
                seen += 2;
            }
        }
        anyhow::ensure!(!out.is_empty(), "no audio decoded from {}", path.display());
        Ok(Audio { rate, samples: out })
    }

    pub fn seconds(&self) -> f32 {
        self.samples.len() as f32 / 2.0 / self.rate as f32
    }

    /// The plug-in's view of the music at time t: waveform[ch][1024] and frequency[ch][1024]
    /// as bytes (waveform centred on 128; spectrum 0–255 from 0 Hz to half the sample rate).
    pub fn levels(&self, t: f32) -> ([[u8; 1024]; 2], [[u8; 1024]; 2]) {
        let frames = self.samples.len() / 2;
        let centre = (t * self.rate as f32) as isize;
        let mut wave = [[128u8; 1024]; 2];
        let mut freq = [[0u8; 1024]; 2];
        for ch in 0..2 {
            let mut re = [0f32; 2048];
            let mut im = [0f32; 2048];
            for k in 0..2048 {
                let idx = centre - 1024 + k as isize;
                let v = if idx >= 0 && (idx as usize) < frames { self.samples[idx as usize * 2 + ch] } else { 0.0 };
                if (512..1536).contains(&k) {
                    wave[ch][k - 512] = (128.0 + v * 127.0).clamp(0.0, 255.0) as u8;
                }
                let hann = 0.5 - 0.5 * (2.0 * PI * k as f32 / 2047.0).cos();
                re[k] = v * hann;
            }
            fft(&mut re, &mut im);
            for b in 0..1024 {
                let mag = (re[b] * re[b] + im[b] * im[b]).sqrt() / 512.0;
                // roughly like the player: loud bins near 255, quiet ones fall off fast
                let db = 20.0 * (mag + 1e-6).log10();
                freq[ch][b] = ((db + 70.0) / 70.0 * 255.0).clamp(0.0, 255.0) as u8;
            }
        }
        (wave, freq)
    }
}

/// In-place radix-2 FFT (n a power of two).
pub fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * PI / len as f32;
        let (wr, wi) = (ang.cos(), ang.sin());
        for i in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (ar, ai) = (re[i + k], im[i + k]);
                let (br, bi) = (re[i + k + len / 2], im[i + k + len / 2]);
                let (tr, ti) = (br * cr - bi * ci, br * ci + bi * cr);
                re[i + k] = ar + tr;
                im[i + k] = ai + ti;
                re[i + k + len / 2] = ar - tr;
                im[i + k + len / 2] = ai - ti;
                let ncr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = ncr;
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sine_lights_its_bin() {
        let rate = 44100;
        let f = 1000.0;
        let samples: Vec<f32> = (0..rate).flat_map(|i| {
            let v = (2.0 * PI * f * i as f32 / rate as f32).sin() * 0.8;
            [v, v]
        }).collect();
        let a = Audio { rate: rate as u32, samples };
        let (wave, freq) = a.levels(0.5);
        let peak = (0..1024).max_by_key(|&b| freq[0][b]).unwrap();
        let expect = (f / (rate as f32 / 2048.0)).round() as usize; // ≈ 46
        assert!((peak as isize - expect as isize).abs() <= 1, "peak at bin {peak}, want {expect}");
        assert!(wave[0].iter().any(|&v| v > 200) && wave[0].iter().any(|&v| v < 56));
    }

    #[test]
    fn test_beat_has_a_kick() {
        let a = Audio::test_beat(2.0);
        let (_, freq) = a.levels(0.01); // right on the first kick
        let low: u32 = freq[0][1..6].iter().map(|&v| v as u32).sum();
        let high: u32 = freq[0][600..605].iter().map(|&v| v as u32).sum();
        assert!(low > high, "the kick should dominate the low bins");
    }
}
