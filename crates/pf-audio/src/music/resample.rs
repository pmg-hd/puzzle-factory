//! Converts the fixed music rate to the rate of the device.

use super::MUSIC_RATE;

/// Input frames the filter looks at for every output frame.
const TAPS: usize = 24;
/// Input frames requested at a time.
const BLOCK: usize = 256;

/// A windowed-sinc resampler with one filter per output phase. The ratio of the
/// two rates is kept as an exact fraction, so the position never drifts.
pub struct Resampler {
    kernel: Vec<f32>,
    phases: usize,
    step: usize,
    phase: usize,
    /// Interleaved stereo history followed by unread input.
    buffer: Vec<f32>,
    /// First frame under the filter.
    position: usize,
    filled: usize,
}

impl Resampler {
    pub fn new(rate: u32) -> Self {
        let divisor = gcd(MUSIC_RATE, rate);
        let (phases, step) = ((rate / divisor) as usize, (MUSIC_RATE / divisor) as usize);
        // Keep the whole audible band when going up, avoid aliases when going down.
        let cutoff = (rate as f32 / MUSIC_RATE as f32).min(1.0);
        let half = TAPS as f32 / 2.0;
        let mut kernel = Vec::with_capacity(phases * TAPS);
        for phase in 0..phases {
            let offset = phase as f32 / phases as f32;
            let row: Vec<f32> = (0..TAPS)
                .map(|tap| {
                    let x = tap as f32 - (half - 1.0) - offset;
                    let window = (0.5 + 0.5 * (std::f32::consts::PI * x / half).cos()).max(0.0);
                    sinc(x * cutoff) * window
                })
                .collect();
            let sum: f32 = row.iter().sum();
            kernel.extend(row.iter().map(|k| k / sum));
        }
        Self {
            kernel,
            phases,
            step,
            phase: 0,
            buffer: vec![0.0; (TAPS + 2 * BLOCK) * 2],
            position: 0,
            filled: TAPS - 1,
        }
    }

    /// Fills `out` with stereo frames, asking `pull` for input as needed.
    pub fn fill(&mut self, out: &mut [f32], mut pull: impl FnMut(&mut [f32])) {
        for frame in out.as_chunks_mut::<2>().0 {
            while self.position + TAPS > self.filled {
                self.buffer
                    .copy_within(self.position * 2..self.filled * 2, 0);
                self.filled -= self.position;
                self.position = 0;
                pull(&mut self.buffer[self.filled * 2..(self.filled + BLOCK) * 2]);
                self.filled += BLOCK;
            }
            let input = &self.buffer[self.position * 2..(self.position + TAPS) * 2];
            let row = &self.kernel[self.phase * TAPS..(self.phase + 1) * TAPS];
            let (mut left, mut right) = (0.0, 0.0);
            for (k, x) in row.iter().zip(input.as_chunks::<2>().0.iter()) {
                left += k * x[0];
                right += k * x[1];
            }
            frame[0] = left;
            frame[1] = right;
            self.phase += self.step;
            self.position += self.phase / self.phases;
            self.phase %= self.phases;
        }
    }
}

fn sinc(x: f32) -> f32 {
    let x = x * std::f32::consts::PI;
    if x.abs() < 1e-6 { 1.0 } else { x.sin() / x }
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Resamples a sine and returns the error against the ideal one, in dB.
    fn error_db(rate: u32, hertz: f64) -> f64 {
        let mut resampler = Resampler::new(rate);
        let mut n = 0u32;
        let mut out = vec![0.0f32; rate as usize];
        let angle = std::f64::consts::TAU * hertz;
        for chunk in out.chunks_mut(334) {
            resampler.fill(chunk, |input| {
                for frame in input.as_chunks_mut::<2>().0 {
                    frame.fill((angle * f64::from(n) / f64::from(MUSIC_RATE)).sin() as f32);
                    n += 1;
                }
            });
        }
        // The filter centre sits half its length after the first silent frames.
        let delay = (TAPS / 2) as f64 / f64::from(MUSIC_RATE);
        let error: f64 = out
            .as_chunks::<2>()
            .0
            .iter()
            .enumerate()
            .skip(200)
            .map(|(i, frame)| {
                let ideal = (angle * (i as f64 / f64::from(rate) - delay)).sin();
                (f64::from(frame[0]) - ideal).powi(2)
            })
            .sum();
        10.0 * (error / (out.len() / 2 - 200) as f64 * 2.0).log10()
    }

    #[test]
    fn common_rates_stay_clean() {
        for rate in [44_100, 48_000, 96_000, 22_050] {
            for hertz in [100.0, 1_000.0, 5_000.0] {
                let error = error_db(rate, hertz);
                assert!(error < -50.0, "{hertz} Hz at {rate}: {error:.1} dB");
            }
        }
    }

    #[test]
    fn equal_rates_only_delay() {
        assert!(error_db(MUSIC_RATE, 7_000.0) < -90.0);
    }
}
