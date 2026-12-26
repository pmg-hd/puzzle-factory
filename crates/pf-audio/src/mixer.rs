//! Plays samples: one-shots with voice stealing, and keyed loops.

use crate::sfx::bank::{Bank, Sound};
use crate::sfx::{Play, Sfx};

/// One-shots sounding at once. More would only blur into noise.
const VOICES: usize = 40;
/// The same effect may sound this often at once...
const VOICES_PER_SFX: usize = 6;
/// ...and start this often within [`BURST_SECS`]. A tumbling heap of parts
/// otherwise adds up to a wall of identical clicks.
const BURST: u8 = 3;
const BURST_SECS: f32 = 0.03;
/// Loops wanted at once, and slots including those that are fading out.
pub const LOOPS: usize = 32;
const LOOP_SLOTS: usize = 48;
/// Time constant of loop gain, pan and pitch changes, including start and stop.
const GLIDE_SECS: f32 = 0.05;
/// Time constant that hides the cut when a voice is taken away.
const DECLICK_SECS: f32 = 0.0025;
/// Largest span between updates of the loop parameters, in frames.
const SPAN: usize = 256;

#[derive(Clone, Copy)]
struct Voice {
    sfx: Sfx,
    take: usize,
    position: f64,
    step: f64,
    left: f32,
    right: f32,
    /// Last output, continued by the declicker if the voice is cut.
    last: [f32; 2],
}

#[derive(Clone, Copy)]
struct Loop {
    /// `None` once the loop is fading out for good.
    key: Option<u64>,
    sfx: Sfx,
    position: f64,
    left: f32,
    right: f32,
    step: f32,
    /// Pan gains and speed to glide to.
    target: (f32, f32, f32),
}

/// Mixes sound effects at the rate of the device.
pub struct Mixer {
    rate: f32,
    voices: [Option<Voice>; VOICES],
    loops: [Option<Loop>; LOOP_SLOTS],
    residue: [f32; 2],
    declick: f32,
    /// Last take per effect, to avoid immediate repeats.
    last_take: Vec<u8>,
    /// Frames left in the current burst window and starts within it.
    bursts: Vec<(u32, u8)>,
    rng: u32,
}

impl Mixer {
    pub fn new(rate: u32) -> Self {
        Self {
            rate: rate as f32,
            voices: [None; VOICES],
            loops: [None; LOOP_SLOTS],
            residue: [0.0; 2],
            declick: (-1.0 / (DECLICK_SECS * rate as f32)).exp(),
            last_take: vec![u8::MAX; Sfx::COUNT],
            bursts: vec![(0, 0); Sfx::COUNT],
            rng: 0x9e37_79b9,
        }
    }

    /// Uniform in 0..1.
    fn random(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Starts a one-shot. Loops are ignored, they need a key.
    pub fn play(&mut self, bank: &Bank, sfx: Sfx, play: Play) {
        let takes = bank.takes(sfx).len();
        let play = play.sanitised();
        if takes == 0 || sfx.is_loop() || play.gain < 1e-3 {
            return;
        }
        let index = sfx.index();
        let (left_in_window, starts) = self.bursts[index];
        if left_in_window > 0 && starts >= BURST {
            return;
        }
        self.bursts[index] = if left_in_window > 0 {
            (left_in_window, starts + 1)
        } else {
            ((BURST_SECS * self.rate) as u32, 1)
        };

        let previous = usize::from(self.last_take[index]);
        let take = match takes {
            1 => 0,
            n if previous >= n => (self.random() * n as f32) as usize % n,
            n => (previous + 1 + (self.random() * (n - 1) as f32) as usize % (n - 1)) % n,
        };
        self.last_take[index] = take as u8;

        let detune = 1.0 + sfx.detune() * (2.0 * self.random() - 1.0);
        let loudness = 1.0 - 0.15 * self.random();
        let gain = play.gain * sfx.gain() * loudness;
        let (left, right) = pan_gains(play.pan, gain);
        let slot = self.free_voice(bank, sfx);
        self.voices[slot] = Some(Voice {
            sfx,
            take,
            position: 0.0,
            step: f64::from(play.pitch * detune) * f64::from(bank.takes(sfx)[take].rate)
                / f64::from(self.rate),
            left,
            right,
            last: [0.0; 2],
        });
    }

    /// Finds a slot, cutting the least important voice if there is none.
    fn free_voice(&mut self, bank: &Bank, sfx: Sfx) -> usize {
        // What a voice still has to say: its level, less the part already heard.
        let worth = |voice: &Voice| {
            let length = bank.takes(voice.sfx)[voice.take].data.len() as f64;
            (voice.left + voice.right) * (1.02 - voice.position / length) as f32
        };
        let same = |voice: &Option<Voice>| voice.as_ref().is_some_and(|v| v.sfx == sfx);
        let crowded = self.voices.iter().filter(|v| same(v)).count() >= VOICES_PER_SFX;
        if !crowded && let Some(free) = self.voices.iter().position(Option::is_none) {
            return free;
        }
        let victim = self
            .voices
            .iter()
            .enumerate()
            .filter(|(_, v)| !crowded || same(v))
            .filter_map(|(slot, v)| Some((slot, worth(v.as_ref()?))))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(0, |(slot, _)| slot);
        if let Some(voice) = self.voices[victim].take() {
            self.residue[0] += voice.last[0];
            self.residue[1] += voice.last[1];
        }
        victim
    }

    /// Makes the sounding loops match the wanted ones. Everything else fades.
    pub fn sync_loops(&mut self, bank: &Bank, wanted: &[(u64, Sfx, Play)]) {
        for slot in self.loops.iter_mut().flatten() {
            let Some(key) = slot.key else { continue };
            match wanted
                .iter()
                .find(|(k, sfx, _)| *k == key && *sfx == slot.sfx)
            {
                Some((_, sfx, play)) => slot.target = loop_target(bank, *sfx, *play, self.rate),
                None => slot.key = None,
            }
        }
        for &(key, sfx, play) in wanted {
            let known = self.loops.iter().flatten().any(|l| l.key == Some(key));
            if known || !sfx.is_loop() {
                continue;
            }
            let Some(sound) = bank.takes(sfx).first() else {
                continue;
            };
            let Some(slot) = self.loops.iter_mut().find(|l| l.is_none()) else {
                return;
            };
            let target = loop_target(bank, sfx, play, self.rate);
            // Equal machines side by side must not run in lockstep.
            let offset = key.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40;
            let position = offset as f64 / (1u64 << 24) as f64 * sound.data.len() as f64;
            *slot = Some(Loop {
                key: Some(key),
                sfx,
                position,
                left: 0.0,
                right: 0.0,
                step: target.2,
                target,
            });
        }
    }

    /// Whether nothing can be heard anymore.
    #[cfg(test)]
    pub fn is_silent(&self) -> bool {
        self.voices.iter().all(Option::is_none)
            && self.loops.iter().all(Option::is_none)
            && self.residue.iter().all(|x| x.abs() < 1e-5)
    }

    /// Adds all sounds to `out`.
    pub fn mix_into(&mut self, bank: &Bank, out: &mut [f32]) {
        for window in &mut self.bursts {
            window.0 = window.0.saturating_sub(out.len() as u32 / 2);
        }
        for slot in &mut self.voices {
            if let Some(voice) = slot
                && !voice.render(&bank.takes(voice.sfx)[voice.take], out)
            {
                *slot = None;
            }
        }
        for slot in &mut self.loops {
            if let Some(playing) = slot
                && !playing.render(&bank.takes(playing.sfx)[0], out, self.rate)
            {
                *slot = None;
            }
        }
        if self.residue.iter().any(|x| x.abs() > 1e-6) {
            for frame in out.as_chunks_mut::<2>().0 {
                for (x, residue) in frame.iter_mut().zip(&mut self.residue) {
                    *residue *= self.declick;
                    *x += *residue;
                }
            }
        }
    }
}

/// Equal-power panning with unity gain in the centre.
fn pan_gains(pan: f32, gain: f32) -> (f32, f32) {
    let angle = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
    let gain = gain * std::f32::consts::SQRT_2;
    (angle.cos() * gain, angle.sin() * gain)
}

fn loop_target(bank: &Bank, sfx: Sfx, play: Play, rate: f32) -> (f32, f32, f32) {
    let play = play.sanitised();
    let (left, right) = pan_gains(play.pan, play.gain * sfx.gain());
    let own_rate = bank
        .takes(sfx)
        .first()
        .map_or(rate, |sound| sound.rate as f32);
    (left, right, play.pitch * own_rate / rate)
}

/// Cubic Hermite interpolation through four neighbouring samples.
fn interpolate([a, b, c, d]: [f32; 4], t: f32) -> f32 {
    let slope_b = 0.5 * (c - a);
    let slope_c = 0.5 * (d - b);
    let bend = b - c;
    let cubic = slope_b + 2.0 * bend + slope_c;
    let square = -3.0 * bend - 2.0 * slope_b - slope_c;
    ((cubic * t + square) * t + slope_b) * t + b
}

impl Voice {
    /// Returns false when the sound has ended.
    fn render(&mut self, sound: &Sound, out: &mut [f32]) -> bool {
        let data = &sound.data;
        let at = |i: usize| data.get(i).map_or(0.0, |&x| f32::from(x) / 32768.0);
        for frame in out.as_chunks_mut::<2>().0 {
            let index = self.position as usize;
            if index >= data.len() {
                return false;
            }
            let before = if index == 0 { 0.0 } else { at(index - 1) };
            let t = (self.position - index as f64) as f32;
            let x = interpolate([before, at(index), at(index + 1), at(index + 2)], t);
            self.last = [x * self.left, x * self.right];
            frame[0] += self.last[0];
            frame[1] += self.last[1];
            self.position += self.step;
        }
        true
    }
}

impl Loop {
    /// Returns false when a stopped loop has faded out.
    fn render(&mut self, sound: &Sound, out: &mut [f32], rate: f32) -> bool {
        let data = &sound.data;
        let length = data.len();
        let at = |i: usize| f32::from(data[if i >= length { i - length } else { i }]) / 32768.0;
        for span in out.chunks_mut(SPAN * 2) {
            let frames = (span.len() / 2) as f32;
            let ease = 1.0 - (-frames / (GLIDE_SECS * rate)).exp();
            let (left, right, step) = match self.key {
                Some(_) => self.target,
                None => (0.0, 0.0, self.target.2),
            };
            let slope_left = (left - self.left) * ease / frames;
            let slope_right = (right - self.right) * ease / frames;
            self.step += (step - self.step) * ease;
            for frame in span.as_chunks_mut::<2>().0 {
                let index = (self.position as usize).min(length - 1);
                let t = (self.position - index as f64) as f32;
                let before = at(if index == 0 { length - 1 } else { index - 1 });
                let x = interpolate([before, at(index), at(index + 1), at(index + 2)], t);
                self.left += slope_left;
                self.right += slope_right;
                frame[0] += x * self.left;
                frame[1] += x * self.right;
                self.position += f64::from(self.step);
                while self.position >= length as f64 {
                    self.position -= length as f64;
                }
            }
        }
        self.key.is_some() || self.left.abs() + self.right.abs() > 1e-4
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sfx::{Material, Size};

    const RATE: u32 = 48_000;
    const HIT: Sfx = Sfx::Impact(Material::Wood, Size::Light);

    fn constant(level: f32, frames: usize) -> Sound {
        Sound::from_f32(RATE, &vec![level; frames])
    }

    fn bank() -> Bank {
        Bank::from_takes(vec![
            (HIT, constant(0.5, 4800)),
            (HIT, constant(0.4, 4800)),
            (HIT, constant(0.3, 4800)),
            (Sfx::Bell, constant(0.5, 48_000)),
            (Sfx::Fan, constant(0.5, 9600)),
            (Sfx::Motor, constant(0.5, 9600)),
        ])
    }

    fn render(mixer: &mut Mixer, bank: &Bank, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; frames * 2];
        for block in out.chunks_mut(1024) {
            mixer.mix_into(bank, block);
        }
        out
    }

    /// Largest jump between neighbouring samples of the left channel.
    fn roughness(out: &[f32]) -> f32 {
        let left: Vec<f32> = out.iter().step_by(2).copied().collect();
        left.windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max)
    }

    #[test]
    fn interpolation_is_exact_on_lines_and_samples() {
        assert_eq!(interpolate([1.0, 2.0, 5.0, 3.0], 0.0), 2.0);
        assert!((interpolate([1.0, 2.0, 5.0, 3.0], 1.0) - 5.0).abs() < 1e-6);
        assert!((interpolate([0.0, 1.0, 2.0, 3.0], 0.3) - 1.3).abs() < 1e-6);
    }

    #[test]
    fn panning_keeps_the_power() {
        for pan in [-1.0, -0.4, 0.0, 0.7, 1.0] {
            let (left, right) = pan_gains(pan, 1.0);
            assert!((left * left + right * right - 2.0).abs() < 1e-5);
        }
        assert!(pan_gains(-1.0, 1.0).1.abs() < 1e-6);
    }

    #[test]
    fn a_voice_plays_once_at_its_level() {
        let (bank, mut mixer) = (bank(), Mixer::new(RATE));
        mixer.play(&bank, Sfx::Bell, Play::gain(0.5));
        let out = render(&mut mixer, &bank, 60_000);
        let level = 0.5 * 0.5 * Sfx::Bell.gain();
        assert!(
            out[20_000] <= level * 1.01 && out[20_000] >= level * 0.8,
            "{} vs {level}",
            out[20_000]
        );
        assert_eq!(out[119_000], 0.0);
        assert!(mixer.is_silent());
    }

    #[test]
    fn takes_never_repeat_immediately() {
        let (bank, mut mixer) = (bank(), Mixer::new(RATE));
        let mut previous = u8::MAX;
        let mut seen = [false; 3];
        for _ in 0..60 {
            mixer.play(&bank, HIT, Play::default());
            render(&mut mixer, &bank, 6000);
            let take = mixer.last_take[HIT.index()];
            assert_ne!(take, previous);
            seen[usize::from(take)] = true;
            previous = take;
        }
        assert_eq!(seen, [true; 3]);
    }

    #[test]
    fn bursts_and_crowds_are_limited() {
        let (bank, mut mixer) = (bank(), Mixer::new(RATE));
        for _ in 0..50 {
            mixer.play(&bank, HIT, Play::default());
        }
        assert_eq!(mixer.voices.iter().flatten().count(), usize::from(BURST));
        for _ in 0..20 {
            render(&mut mixer, &bank, (BURST_SECS * 1.1 * RATE as f32) as usize);
            mixer.play(&bank, Sfx::Bell, Play::default());
        }
        assert_eq!(
            mixer
                .voices
                .iter()
                .flatten()
                .filter(|v| v.sfx == Sfx::Bell)
                .count(),
            VOICES_PER_SFX
        );
    }

    #[test]
    fn stealing_takes_the_quietest_voice_without_a_click() {
        let bank = Bank::from_takes(Sfx::all().map(|sfx| (sfx, constant(0.5, 48_000))).collect());
        let mut mixer = Mixer::new(RATE);
        let one_shots: Vec<Sfx> = Sfx::all()
            .filter(|s| !s.is_loop())
            .take(VOICES + 1)
            .collect();
        assert_eq!(one_shots.len(), VOICES + 1);
        for (i, &sfx) in one_shots[..VOICES].iter().enumerate() {
            mixer.play(&bank, sfx, Play::gain(if i == 7 { 0.02 } else { 0.05 }));
        }
        let before = render(&mut mixer, &bank, 1000);
        mixer.play(&bank, one_shots[VOICES], Play::gain(0.002));
        let after = render(&mut mixer, &bank, 1000);
        assert!(!mixer.voices.iter().flatten().any(|v| v.sfx == one_shots[7]));
        let jump = (after[0] - before[1998]).abs();
        assert!(jump < 0.002, "{jump}");
    }

    #[test]
    fn loops_fade_in_change_and_fade_out_without_clicks() {
        let (bank, mut mixer) = (bank(), Mixer::new(RATE));
        mixer.sync_loops(&bank, &[(1, Sfx::Fan, Play::default())]);
        let mut out = render(&mut mixer, &bank, 24_000);
        mixer.sync_loops(
            &bank,
            &[(
                1,
                Sfx::Fan,
                Play {
                    gain: 0.3,
                    pan: -1.0,
                    pitch: 1.4,
                },
            )],
        );
        out.extend(render(&mut mixer, &bank, 24_000));
        // The same key with another sound cross-fades.
        mixer.sync_loops(&bank, &[(1, Sfx::Motor, Play::default())]);
        out.extend(render(&mut mixer, &bank, 24_000));
        mixer.sync_loops(&bank, &[]);
        out.extend(render(&mut mixer, &bank, 48_000));
        assert!(out[0].abs() < 1e-3);
        assert!((out[46_000] - 0.5 * Sfx::Fan.gain()).abs() < 1e-3);
        assert!(roughness(&out) < 1e-3, "{}", roughness(&out));
        assert!(mixer.is_silent(), "a stopped loop never ends");
    }

    #[test]
    fn too_many_loops_are_harmless() {
        let (bank, mut mixer) = (bank(), Mixer::new(RATE));
        let wanted: Vec<_> = (0..200)
            .map(|key| (key, Sfx::Fan, Play::gain(0.01)))
            .collect();
        mixer.sync_loops(&bank, &wanted);
        render(&mut mixer, &bank, 1000);
        assert_eq!(mixer.loops.iter().flatten().count(), LOOP_SLOTS);
    }

    #[test]
    fn equal_input_gives_equal_output() {
        let run = || {
            let (bank, mut mixer) = (bank(), Mixer::new(44_100));
            let mut out = Vec::new();
            for i in 0..30 {
                mixer.play(&bank, HIT, Play::default().panned((i % 5) as f32 / 5.0));
                mixer.sync_loops(&bank, &[(i / 10, Sfx::Fan, Play::default())]);
                out.extend(render(&mut mixer, &bank, 2000));
            }
            out
        };
        assert!(run() == run());
    }
}
