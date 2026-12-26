//! Look-ahead peak limiter that keeps the master below the ceiling.

/// Highest output level. The margin leaves room for peaks between samples.
const CEILING: f32 = 0.95;
const LOOKAHEAD_SECS: f32 = 0.004;
const RELEASE_SECS: f32 = 0.14;

/// Delays the signal a little so that the gain is already down when a peak
/// arrives. The gain is a moving average of the smallest gain needed within the
/// look-ahead, which by construction never exceeds what any sample allows.
pub struct Limiter {
    delay: Vec<[f32; 2]>,
    /// Needed gain per delayed frame, after the slow release.
    held: Vec<f32>,
    position: usize,
    sum: f64,
    /// Candidates for the sliding minimum as (frame, gain), oldest first.
    minima: std::collections::VecDeque<(u64, f32)>,
    frame: u64,
    released: f32,
    release: f32,
}

impl Limiter {
    pub fn new(rate: u32) -> Self {
        let length = ((LOOKAHEAD_SECS * rate as f32) as usize).max(1);
        Self {
            delay: vec![[0.0; 2]; length],
            held: vec![1.0; length],
            position: 0,
            sum: length as f64,
            minima: std::collections::VecDeque::with_capacity(length + 2),
            frame: 0,
            released: 1.0,
            release: 1.0 - (-1.0 / (RELEASE_SECS * rate as f32)).exp(),
        }
    }

    pub fn process(&mut self, out: &mut [f32]) {
        let length = self.delay.len();
        for frame in out.as_chunks_mut::<2>().0 {
            // A broken input must not poison the gain forever.
            for x in frame.iter_mut() {
                if !x.is_finite() {
                    *x = 0.0;
                }
            }
            let peak = frame[0].abs().max(frame[1].abs());
            let needed = if peak > CEILING { CEILING / peak } else { 1.0 };

            while self.minima.back().is_some_and(|&(_, gain)| gain >= needed) {
                self.minima.pop_back();
            }
            self.minima.push_back((self.frame, needed));
            if self
                .minima
                .front()
                .is_some_and(|&(at, _)| at + length as u64 <= self.frame)
            {
                self.minima.pop_front();
            }
            let lowest = self.minima.front().map_or(1.0, |&(_, gain)| gain);
            self.released = lowest.min(self.released + (1.0 - self.released) * self.release);

            self.sum += f64::from(self.released) - f64::from(self.held[self.position]);
            self.held[self.position] = self.released;
            let gain = ((self.sum / length as f64) as f32).min(1.0);

            let delayed = std::mem::replace(&mut self.delay[self.position], [frame[0], frame[1]]);
            frame[0] = (delayed[0] * gain).clamp(-1.0, 1.0);
            frame[1] = (delayed[1] * gain).clamp(-1.0, 1.0);
            self.position = (self.position + 1) % length;
            self.frame += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    #[test]
    fn quiet_signals_pass_untouched() {
        let mut limiter = Limiter::new(RATE);
        let input: Vec<f32> = (0..4000).map(|i| 0.6 * (i as f32 * 0.05).sin()).collect();
        let mut out = input.clone();
        limiter.process(&mut out);
        let delay = limiter.delay.len() * 2;
        for (x, y) in input.iter().zip(&out[delay..]) {
            assert!((x - y).abs() < 1e-5);
        }
    }

    #[test]
    fn peaks_stay_below_the_ceiling() {
        let mut limiter = Limiter::new(RATE);
        // Bursts of 12 dB over full scale out of silence are the worst case.
        let mut out: Vec<f32> = (0..96_000)
            .map(|i| {
                if (i / 6000) % 2 == 1 {
                    4.0 * (i as f32 * 0.21).sin()
                } else {
                    0.0
                }
            })
            .collect();
        limiter.process(&mut out);
        let peak = out.iter().fold(0.0f32, |p, x| p.max(x.abs()));
        assert!(peak <= CEILING + 1e-3, "{peak}");
        assert!(peak > 0.8, "limits far too much: {peak}");
    }

    #[test]
    fn the_gain_recovers() {
        let mut limiter = Limiter::new(RATE);
        limiter.process(&mut vec![5.0; 2000]);
        limiter.process(&mut vec![0.0; RATE as usize * 2 * 2]);
        let mut out = vec![0.5; 2000];
        limiter.process(&mut out);
        assert!((out[1999] - 0.5).abs() < 1e-3);
    }

    #[test]
    fn broken_samples_do_not_stick() {
        let mut limiter = Limiter::new(RATE);
        limiter.process(&mut [f32::NAN, f32::INFINITY, 0.1, 0.1]);
        let mut out = vec![0.25; 4000];
        limiter.process(&mut out);
        assert!((out[3999] - 0.25).abs() < 1e-3);
    }
}
