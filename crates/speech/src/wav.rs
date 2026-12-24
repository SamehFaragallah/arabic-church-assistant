//! Sound files for tests and the command-line tool: WAV (16-bit or 32-bit float, any rate, any channels) to 16 kHz
//! mono float. The old engine read files with PyAV (libav's decoder and resampler): a 16-bit sample becomes x / 32768
//! (checked: identical on the test recordings), channels are averaged, and another rate goes through the engine's
//! resampler (`resample::to_16k`, a windowed-sinc low-pass by FFT), where PyAV used libswresample.
use std::path::Path;

pub fn read_16k_mono(path: &Path) -> Result<Vec<f32>, String> {
    let mut r = hound::WavReader::open(path).map_err(|e| e.to_string())?;
    let spec = r.spec();
    let ch = spec.channels.max(1) as usize;
    let samples: Vec<f32> = match (spec.sample_format, spec.bits_per_sample) {
        (hound::SampleFormat::Float, 32) => r.samples::<f32>().collect::<Result<_, _>>().map_err(|e| e.to_string())?,
        (hound::SampleFormat::Int, 16) => r.samples::<i16>().map(|s| s.map(|v| v as f32 / 32768.0)).collect::<Result<_, _>>().map_err(|e| e.to_string())?,
        (hound::SampleFormat::Int, b) if b <= 32 => {
            let scale = (1u64 << (b - 1)) as f32;
            r.samples::<i32>().map(|s| s.map(|v| v as f32 / scale)).collect::<Result<_, _>>().map_err(|e| e.to_string())?
        }
        (f, b) => return Err(format!("not a sound format this reads ({f:?}, {b} bits)")),
    };
    let mono: Vec<f32> = if ch == 1 { samples } else { samples.chunks(ch).map(|c| c.iter().sum::<f32>() / ch as f32).collect() };
    if spec.sample_rate as usize == crate::RATE { Ok(mono) } else { crate::resample::to_16k(&mono, spec.sample_rate) }
}
