//! A small stereo room shared by all parts of a layer.
//!
//! This is the classic Schroeder/Moorer structure (parallel damped combs into
//! all-passes). It runs once per layer over the summed sends, which costs far
//! less than one reverb per instrument.

/// Comb delays in samples at 32 kHz, mutually prime to avoid ringing.
const COMBS: [usize; 6] = [809, 863, 929, 983, 1031, 1087];
const ALL_PASSES: [usize; 3] = [401, 317, 163];
/// Extra delay on the right channel, which decorrelates the two sides.
const SPREAD: usize = 41;
const FEEDBACK: f32 = 0.80;
const DAMPING: f32 = 0.42;
const WET_GAIN: f32 = 0.26;
const PRE_DELAY: usize = 384;

struct Delay {
    buffer: Vec<f32>,
    position: usize,
}

impl Delay {
    fn new(length: usize) -> Self {
        Self {
            buffer: vec![0.0; length],
            position: 0,
        }
    }

    fn read(&self) -> f32 {
        self.buffer[self.position]
    }

    fn write(&mut self, value: f32) {
        self.buffer[self.position] = value;
        self.position += 1;
        if self.position == self.buffer.len() {
            self.position = 0;
        }
    }
}

/// Adds the reverberated `send` to `left` and `right`.
pub fn add_room(send: &[f32], left: &mut [f32], right: &mut [f32]) {
    for (channel, spread) in [(left, 0), (right, SPREAD)] {
        let mut combs: Vec<(Delay, f32)> = COMBS
            .iter()
            .map(|n| (Delay::new(n + spread), 0.0))
            .collect();
        let mut diffusers: Vec<Delay> = ALL_PASSES.iter().map(|n| Delay::new(n + spread)).collect();
        let mut pre = Delay::new(PRE_DELAY + spread);
        // One-pole high-pass at about 180 Hz: a bass-heavy room only adds mud.
        let mut low = 0.0f32;
        for (output, &input) in channel.iter_mut().zip(send) {
            low += 0.035 * (input - low);
            let delayed = pre.read();
            pre.write(input - low);
            let mut wet = 0.0;
            for (delay, filtered) in &mut combs {
                let echo = delay.read();
                *filtered += (1.0 - DAMPING) * (echo - *filtered);
                delay.write(delayed + *filtered * FEEDBACK);
                wet += echo;
            }
            wet *= WET_GAIN;
            for delay in &mut diffusers {
                let echo = delay.read();
                delay.write(wet + echo * 0.5);
                wet = echo - wet * 0.5;
            }
            *output += wet;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tail_decays_and_differs_between_sides() {
        let mut send = vec![0.0f32; 96_000];
        send[0] = 1.0;
        let (mut left, mut right) = (vec![0.0f32; send.len()], vec![0.0f32; send.len()]);
        add_room(&send, &mut left, &mut right);
        let energy = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>();
        assert!(energy(&left[..16_000]) > 1e-3);
        assert!(
            energy(&left[80_000..]) < 1e-6 * energy(&left[..16_000]),
            "tail rings too long"
        );
        assert!(left.iter().zip(&right).any(|(l, r)| (l - r).abs() > 1e-3));
    }
}
