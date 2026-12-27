//! Loudness as the ear judges it, after ITU-R BS.1770.
//!
//! The renderer measures every stem and every piece of a kit once. With that
//! the director knows how loud a mix will be before it sounds, and can balance
//! it without a compressor that would react to the beat.

use super::MUSIC_RATE;

/// The two filters of the standard, for both channels.
pub struct Weighting {
    shelf: Biquad,
    rumble: Biquad,
    state: [[[f64; 2]; 2]; 2],
}

#[derive(Clone, Copy)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
}

impl Biquad {
    fn run(self, state: &mut [f64; 2], x: f64) -> f64 {
        let y = self.b[0] * x + state[0];
        state[0] = self.b[1] * x - self.a[0] * y + state[1];
        state[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// Models the head: a gentle rise above 1.7 kHz.
fn shelf(rate: f64) -> Biquad {
    let k = (std::f64::consts::PI * 1_681.974_450_955_532 / rate).tan();
    let q = std::f64::consts::FRAC_1_SQRT_2;
    let high = 10f64.powf(3.999_843_853_97 / 20.0);
    let band = high.powf(0.499_666_774_155);
    let norm = 1.0 + k / q + k * k;
    Biquad {
        b: [
            (high + band * k / q + k * k) / norm,
            2.0 * (k * k - high) / norm,
            (high - band * k / q + k * k) / norm,
        ],
        a: [2.0 * (k * k - 1.0) / norm, (1.0 - k / q + k * k) / norm],
    }
}

/// Takes away what is felt rather than heard.
fn rumble(rate: f64) -> Biquad {
    let k = (std::f64::consts::PI * 38.135_470_876_139_82 / rate).tan();
    let q = 0.500_327_037_323_877_3;
    let norm = 1.0 + k / q + k * k;
    Biquad {
        b: [1.0, -2.0, 1.0],
        a: [2.0 * (k * k - 1.0) / norm, (1.0 - k / q + k * k) / norm],
    }
}

impl Weighting {
    /// For samples at [`MUSIC_RATE`].
    pub fn new() -> Self {
        let rate = MUSIC_RATE;
        Self {
            shelf: shelf(f64::from(rate)),
            rumble: rumble(f64::from(rate)),
            state: Default::default(),
        }
    }

    /// Weighted power of one frame, summed over both channels.
    pub fn power(&mut self, frame: [f32; 2]) -> f64 {
        let mut power = 0.0;
        for (x, [first, second]) in frame.into_iter().zip(&mut self.state) {
            let x = self.shelf.run(first, f64::from(x));
            let x = self.rumble.run(second, x);
            power += x * x;
        }
        power
    }
}

impl Default for Weighting {
    fn default() -> Self {
        Self::new()
    }
}

/// Mean weighted power to LUFS.
pub fn lufs(power: f32) -> f32 {
    -0.691 + 10.0 * power.max(1e-12).log10()
}

/// The mean weighted power that measures `lufs`.
pub fn power_of(lufs: f32) -> f32 {
    10f32.powf((lufs + 0.691) / 10.0)
}

/// Loudness of the last `window` frames at every `hop` frames: 0.4 s give the
/// momentary and 3 s the short-term loudness of the standard.
pub fn track(frames: &[[f32; 2]], window: usize, hop: usize) -> Vec<f32> {
    let mut weighting = Weighting::new();
    let mut sums = Vec::with_capacity(frames.len() + 1);
    let mut sum = 0.0;
    sums.push(sum);
    for frame in frames {
        sum += weighting.power(*frame);
        sums.push(sum);
    }
    (window..=frames.len())
        .step_by(hop.max(1))
        .map(|end| lufs(((sums[end] - sums[end - window]) / window.max(1) as f64) as f32))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_sine_measures_as_the_standard_says() {
        // 997 Hz at full scale in one channel is -3.01 LUFS, by definition.
        let tone: Vec<[f32; 2]> = (0..MUSIC_RATE * 2)
            .map(|i| (i as f32 * 997.0 * std::f32::consts::TAU / MUSIC_RATE as f32).sin())
            .map(|x| [x, 0.0])
            .collect();
        let level = track(&tone, MUSIC_RATE as usize, MUSIC_RATE as usize);
        assert!((level[1] + 3.01).abs() < 0.05, "{level:?}");
        // Deep tones count for less, bright ones for more.
        let at = |hertz: f32| {
            let tone: Vec<[f32; 2]> = (0..MUSIC_RATE * 2)
                .map(|i| [(i as f32 * hertz * std::f32::consts::TAU / MUSIC_RATE as f32).sin(); 2])
                .collect();
            track(&tone, MUSIC_RATE as usize, MUSIC_RATE as usize)[1]
        };
        assert!(at(30.0) < at(200.0) - 2.0 && at(5_000.0) > at(200.0) + 3.0);
        assert!((power_of(lufs(0.01)) - 0.01).abs() < 1e-6);
    }
}
