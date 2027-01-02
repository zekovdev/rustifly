//! Bounded local clips. All decoding, processing and metering happens off the UI thread.
use crate::eq::{self, EqSettings};
use std::path::Path;
use symphonia::core::{audio::SampleBuffer, io::MediaSourceStream, probe::Hint};

pub const PRESETS: [[f32; 10]; 5] = [
    eq::SIGNATURE.bands_db,
    [3.5, 4., 2., -0.5, -1., 0., 1.5, 1., 2., 1.5],
    [5., 4., 1., -1., 0., 0., 0., 0.5, 0., 0.],
    [0., -0.5, -1., 0., 0.5, 1.5, 2., 0.5, 1., 0.],
    [0.; 10],
];

pub struct Source {
    pub rate: u32,
    pub name: Option<String>,
    pub data: Vec<f32>,
}

fn valid(rate: u32) -> bool {
    matches!(
        rate,
        8000 | 11025
            | 12000
            | 16000
            | 22050
            | 24000
            | 32000
            | 44100
            | 48000
            | 88200
            | 96000
            | 176400
            | 192000
    )
}

impl Source {
    pub fn signal() -> Self {
        let rate = 48000;
        let frames = rate * 8;
        let mut data = Vec::with_capacity(frames * 2);
        let mut seed = 23142u32;
        let mut phase = 0f64;
        let mut low = [0.; 2];
        for i in 0..frames {
            let t = (i % 96000) as f64 / rate as f64;
            phase += std::f64::consts::TAU * 32. * 4_f64.powf(t) / rate as f64;
            let env = (i.min(frames - 1 - i) as f64 / 1200.).min(1.);
            for (c, l) in low.iter_mut().enumerate() {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let white = seed as f64 / u32::MAX as f64 - 0.5;
                *l += 0.08 * (white - *l);
                let impulse = if i % 24000 == 0 && (i / 24000) % 2 == c {
                    0.15
                } else {
                    0.
                };
                data.push(
                    (env * (0.046 * phase.sin() + 0.12 * *l + 0.022 * white + impulse)) as f32,
                );
            }
        }
        Self {
            rate: rate as u32,
            name: None,
            data,
        }
    }

    pub fn load(path: &Path) -> Option<Self> {
        let mut file = std::fs::File::open(path).ok()?;
        if !file.metadata().ok()?.is_file() {
            return None;
        }
        let name = Some(path.file_name()?.to_string_lossy().into_owned());
        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|v| v.to_str()) {
            if ext.eq_ignore_ascii_case("wav") {
                return wav(&mut file, name);
            }
            hint.with_extension(ext);
        }
        let stream = MediaSourceStream::new(Box::new(file), Default::default());
        let mut reader = symphonia::default::get_probe()
            .format(&hint, stream, &Default::default(), &Default::default())
            .ok()?
            .format;
        let track = reader.default_track()?;
        let id = track.id;
        let mut codec = symphonia::default::get_codecs()
            .make(&track.codec_params, &Default::default())
            .ok()?;
        let mut rate = 0;
        let mut data = Vec::new();
        for _ in 0..16384 {
            let packet = match reader.next_packet() {
                Ok(p) => p,
                Err(symphonia::core::errors::Error::IoError(e))
                    if e.kind() == std::io::ErrorKind::UnexpectedEof =>
                {
                    break;
                }
                Err(_) => return None,
            };
            if packet.track_id() != id {
                continue;
            }
            let buf = codec.decode(&packet).ok()?;
            let spec = *buf.spec();
            let n = spec.channels.count();
            if !(1..=2).contains(&n) || !valid(spec.rate) || (rate != 0 && rate != spec.rate) {
                return None;
            }
            rate = spec.rate;
            let mut tmp = SampleBuffer::<f32>::new(buf.frames() as u64, spec);
            tmp.copy_interleaved_ref(buf);
            let limit = rate as usize * 20;
            for f in tmp.samples().chunks_exact(n).take(limit - data.len() / 2) {
                data.extend([f[0], f[n - 1]]);
            }
            if data.len() / 2 >= limit {
                break;
            }
        }
        (!data.is_empty() && data.iter().all(|v| v.is_finite())).then_some(Self {
            data,
            name,
            rate,
        })
    }
}

fn wav(f: &mut (impl std::io::Read + std::io::Seek), name: Option<String>) -> Option<Source> {
    let mut h = [0; 12];
    f.read_exact(&mut h).ok()?;
    if &h[..4] != b"RIFF" || &h[8..] != b"WAVE" {
        return None;
    }
    let mut desc = None;
    for _ in 0..128 {
        f.read_exact(&mut h[..8]).ok()?;
        let len = u32::from_le_bytes(h[4..8].try_into().ok()?) as usize;
        let next = f.stream_position().ok()? + len.next_multiple_of(2) as u64;
        if &h[..4] == b"fmt " && len >= 16 {
            let mut fmt = [0; 16];
            f.read_exact(&mut fmt).ok()?;
            let word = |i: usize| u16::from_le_bytes([fmt[i], fmt[i + 1]]) as usize;
            let rate = u32::from_le_bytes(fmt[4..8].try_into().ok()?);
            if !valid(rate)
                || !(1..=2).contains(&word(2))
                || !matches!((word(0), word(14)), (1, 16 | 24 | 32) | (3, 32))
            {
                return None;
            }
            desc = Some((rate, word(0), word(2), word(14) / 8));
        } else if &h[..4] == b"data" {
            let (rate, format, n, size) = desc?;
            let frames = (len / (n * size)).min(rate as usize * 20);
            if frames == 0 {
                return None;
            }
            let mut bytes = vec![0; frames * n * size];
            f.read_exact(&mut bytes).ok()?;
            let mut data = Vec::with_capacity(frames * 2);
            for b in bytes.chunks_exact(size) {
                let mut word = [0; 4];
                word[4 - size..].copy_from_slice(b);
                let value = if format == 3 {
                    f32::from_le_bytes(word)
                } else {
                    i32::from_le_bytes(word) as f32 / 2147483648.
                };
                if !value.is_finite() {
                    return None;
                }
                data.push(value);
                if n == 1 {
                    data.push(value);
                }
            }
            return Some(Source { rate, name, data });
        }
        f.seek(std::io::SeekFrom::Start(next)).ok()?;
    }
    None
}

#[derive(Clone, Copy, Debug)]
pub struct Level {
    pub rms: f64,
    pub peak: f64,
}
impl Level {
    fn read(buf: &[f32]) -> Option<Self> {
        let mut sum = 0.;
        let mut peak = 0f64;
        for &v in buf {
            if !v.is_finite() {
                return None;
            }
            let v = f64::from(v);
            sum += v * v;
            peak = peak.max(v.abs());
        }
        let rms = (sum / buf.len() as f64).sqrt();
        (rms > 1e-10).then_some(Self { rms, peak })
    }
}
pub struct Pair {
    pub rate: u32,
    pub name: Option<String>,
    pub different: bool,
    pub samples: [Vec<f32>; 2],
    pub levels: [Level; 2],
}
pub fn process(samples: &mut [f64], settings: EqSettings, rate: u32) {
    let shared = eq::shared();
    let mut dsp = eq::Processor::at_rate(shared.clone(), rate);
    shared.publish(settings);
    dsp.process(samples);
}
impl Pair {
    pub fn make(source: &Source, settings: EqSettings) -> Option<Self> {
        let mut wet: Vec<_> = source.data.iter().copied().map(f64::from).collect();
        process(&mut wet, settings, source.rate);
        let mut samples = [
            source.data.clone(),
            wet.into_iter().map(|x| x as f32).collect(),
        ];
        let levels = [Level::read(&samples[0])?, Level::read(&samples[1])?];
        // Both sides may only get quieter. Keep 3 dB of sample-peak margin.
        let target = levels.iter().fold(0.1_f64, |v, l| {
            v.min(l.rms).min(l.rms * 10_f64.powf(-3. / 20.) / l.peak)
        });
        for (buf, l) in samples.iter_mut().zip(levels) {
            let gain = (target / l.rms) as f32;
            for x in buf {
                *x *= gain;
            }
        }
        let levels = [Level::read(&samples[0])?, Level::read(&samples[1])?];
        Some(Self {
            different: samples[0] != samples[1],
            rate: source.rate,
            name: source.name.clone(),
            samples,
            levels,
        })
    }
    pub fn seconds(&self) -> f32 {
        self.samples[0].len() as f32 / (2. * self.rate as f32)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    fn mono(format: u16, depth: u16, samples: &[u8]) -> Cursor<Vec<u8>> {
        let mut bytes = b"RIFF".to_vec();
        let size = samples.len() as u32;
        bytes.extend((36 + size).to_le_bytes());
        bytes.extend(b"WAVEfmt \x10\0\0\0");
        bytes.extend(format.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(48000u32.to_le_bytes());
        bytes.extend((48000u32 * u32::from(depth / 8)).to_le_bytes());
        bytes.extend((depth / 8).to_le_bytes());
        bytes.extend(depth.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend(size.to_le_bytes());
        bytes.extend(samples);
        Cursor::new(bytes)
    }
    #[test]
    fn wav_keeps_signed_pcm_and_float_levels_and_rejects_bad_data() {
        for (format, depth, data) in [
            (1, 16, vec![0, 192]),
            (1, 24, vec![0, 0, 192]),
            (1, 32, vec![0, 0, 0, 192]),
            (3, 32, (-0.5f32).to_le_bytes().to_vec()),
        ] {
            let mut file = mono(format, depth, &data);
            let audio = wav(&mut file, None).unwrap();
            assert_eq!(audio.rate, 48000);
            assert_eq!(audio.data, [-0.5, -0.5]);
            let mut bytes = file.into_inner();
            bytes.pop();
            assert!(wav(&mut Cursor::new(bytes), None).is_none());
        }
        assert!(wav(&mut mono(3, 32, &f32::NAN.to_le_bytes()), None).is_none());
    }
    #[test]
    fn wav_caps_both_channels_at_twenty_seconds() {
        let mut long = mono(1, 16, &vec![0; 48000 * 21 * 2]);
        let audio = wav(&mut long, None).unwrap();
        assert_eq!(audio.data.len(), 48000 * 20 * 2);
        assert!(Pair::make(&audio, EqSettings::default()).is_none());
    }
}
