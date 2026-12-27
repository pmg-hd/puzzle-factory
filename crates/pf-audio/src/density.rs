//! Keeps the whole in proportion when a machine gets busy.
//!
//! One sound on its own is as loud as it should be. When many follow each other,
//! effects and music both step back a little, so slowly that nobody notices,
//! or the crowd would be much louder than any of them.

/// Level of the effects at which this begins, and at which it is complete, as
/// mean square of both channels in dB.
const FROM_DB: f32 = -27.0;
const TO_DB: f32 = -16.0;
/// Steps back by so much, in dB.
const EFFECTS_DB: f32 = 5.0;
const MUSIC_DB: f32 = 2.5;
/// The end of a crowd takes longer to believe than its beginning.
const ATTACK_SECS: f32 = 0.5;
const RELEASE_SECS: f32 = 2.5;
/// And however sudden it is, the gains take this long.
const GLIDE_SECS: f32 = 0.3;
/// Deep rumble does not count, the ear hardly hears it.
const RUMBLE_HERTZ: f32 = 150.0;

pub struct Density {
    rate: f32,
    rumble: f32,
    low: [f32; 2],
    power: f32,
    amount: f32,
}

impl Density {
    pub fn new(rate: u32) -> Self {
        let rate = rate as f32;
        Self {
            rate,
            rumble: 1.0 - (-std::f32::consts::TAU * RUMBLE_HERTZ / rate).exp(),
            low: [0.0; 2],
            power: 0.0,
            amount: 0.0,
        }
    }

    /// Listens to the effects at `gain` and returns the gains for music and
    /// effects at the end of the block.
    pub fn follow(&mut self, effects: &[f32], gain: f32) -> [f32; 2] {
        let mut sum = 0.0;
        let frames = effects.as_chunks::<2>().0;
        for frame in frames {
            for (x, low) in frame.iter().zip(&mut self.low) {
                *low += self.rumble * (x - *low);
                sum += (x - *low).powi(2);
            }
        }
        let now = sum * gain * gain / frames.len().max(1) as f32;
        let seconds = if now > self.power {
            ATTACK_SECS
        } else {
            RELEASE_SECS
        };
        let part = |seconds: f32| 1.0 - (-(frames.len() as f32) / (seconds * self.rate)).exp();
        self.power += (now - self.power) * part(seconds);
        let level = 10.0 * self.power.max(1e-9).log10();
        let wanted = ((level - FROM_DB) / (TO_DB - FROM_DB)).clamp(0.0, 1.0);
        self.amount += (wanted - self.amount) * part(GLIDE_SECS);
        [MUSIC_DB, EFFECTS_DB].map(|db| 10f32.powf(-db * self.amount / 20.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    /// Bursts of a bright tone, so many a second, and the gains that follow.
    fn gains(level: f32, a_second: usize, seconds: usize) -> Vec<[f32; 2]> {
        let mut density = Density::new(RATE);
        let every = RATE as usize / a_second;
        let effects: Vec<f32> = (0..RATE as usize * seconds)
            .flat_map(|i| {
                let ring = (-((i % every) as f32) / 1_500.0).exp();
                [level * ring * (i as f32 * 0.2).sin(); 2]
            })
            .collect();
        let blocks = effects.chunks(512);
        blocks.map(|block| density.follow(block, 1.0)).collect()
    }

    #[test]
    fn single_sounds_pass_and_a_crowd_steps_back() {
        let single = gains(0.4, 1, 1);
        assert!(single.iter().all(|[_, effects]| *effects > 0.88));
        let crowd = gains(0.5, 12, 4);
        let [music, effects] = crowd[crowd.len() - 1];
        // Both have moved most of the way, and never go beyond it.
        for (gain, db) in [(music, MUSIC_DB), (effects, EFFECTS_DB)] {
            let least = 10f32.powf(-db / 20.0);
            let half = 10f32.powf(-db / 40.0);
            assert!((least - 1e-3..half).contains(&gain), "{gain}, {db} dB");
        }
        // Never quickly: at most a fifth of a dB from one block to the next.
        for pair in crowd.windows(2) {
            assert!((pair[1][1] / pair[0][1]).log10().abs() < 0.01);
        }
    }
}
