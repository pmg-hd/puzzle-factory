//! Sound effects without a suitable free recording, made with tono.

use super::bank::Sound;
use super::{Material, Sfx, Size, gadgets};
use tono_core::dsl::{Adsr, Curve, DriveShape, Mode, Modulator, Node, NoiseColor, SoundDoc, Value};

pub(super) const RATE: u32 = 44_100;
/// Levels of the recorded effects, see tools/pack_sfx.py: loudest 40 ms of a
/// one-shot and overall level of a loop, in dBFS.
const LOUDNESS_DB: f32 = -15.0;
const LOOP_LOUDNESS_DB: f32 = -21.0;
const CEILING: f32 = 0.89;

/// Renders one take, or nothing for effects that are recordings.
pub fn render(sfx: Sfx, take: u8) -> Option<Sound> {
    // Spreads the takes of an effect around its nominal pitch.
    let vary = [1.0, 0.93, 1.08][usize::from(take) % 3];
    if let Some(mut samples) = gadgets::render(sfx, take) {
        finish(&mut samples, sfx.is_loop());
        return Some(Sound::from_f32(RATE, &samples));
    }
    let (secs, root) = match sfx {
        Sfx::Impact(Material::Rubber, size) => rubber(size, vary),
        Sfx::BalloonPop => balloon_pop(vary),
        Sfx::RopeTaut => rope_taut(vary),
        Sfx::Explosion => explosion(vary),
        Sfx::Cannon => cannon(vary),
        Sfx::Fuse => fuse(),
        Sfx::Rocket => rocket(),
        _ => return None,
    };
    let mut samples = perform(root, secs, 11 + u64::from(take));
    finish(&mut samples, sfx.is_loop());
    Some(Sound::from_f32(RATE, &samples))
}

/// Plays a graph for some seconds, in mono.
pub(super) fn perform(root: Node, secs: f32, seed: u64) -> Vec<f32> {
    let mut doc = SoundDoc::new("effect".to_owned(), root);
    doc.duration = secs;
    doc.sample_rate = RATE;
    doc.seed = seed;
    let (left, right) = tono_core::player::render_stereo(&doc);
    let both = left.iter().zip(&right);
    both.map(|(l, r)| 0.5 * (l + r)).collect()
}

/// Brings the sound to the common loudness, rounds off its peaks and fades out.
fn finish(samples: &mut [f32], looped: bool) {
    let (window, target) = if looped {
        (samples.len(), LOOP_LOUDNESS_DB)
    } else {
        (RATE as usize / 25, LOUDNESS_DB)
    };
    // The ear hardly counts the lowest octaves.
    let mut low = 0.0f32;
    let power: Vec<f32> = samples
        .iter()
        .map(|&x| {
            low += 0.014 * (x - low);
            (x - low) * (x - low)
        })
        .collect();
    let loudest = power
        .chunks(window.max(1))
        .map(|c| c.iter().sum::<f32>() / window as f32)
        .fold(1e-12f32, f32::max);
    let gain = 10f32.powf(target / 20.0) / loudest.sqrt();
    let fade = if looped {
        0
    } else {
        (RATE as usize / 25).min(samples.len())
    };
    let start = samples.len() - fade;
    for (i, x) in samples.iter_mut().enumerate() {
        let tail = i.saturating_sub(start) as f32 / fade.max(1) as f32;
        *x = CEILING * (*x * gain / CEILING).tanh() * (1.0 - tail);
    }
}

pub(crate) fn chain(stages: impl Into<Vec<Node>>) -> Node {
    Node::Chain {
        stages: stages.into(),
    }
}

pub(crate) fn mix(inputs: impl Into<Vec<Node>>) -> Node {
    Node::Mix {
        inputs: inputs.into(),
    }
}

pub(crate) fn noise(color: NoiseColor) -> Node {
    Node::Noise { color }
}

/// Shapes a source with an attack and a decay, at a level.
pub(crate) fn hit(source: Node, attack: f32, decay: f32, level: f32) -> Node {
    let envelope = Node::Env {
        adsr: Adsr::new(attack, decay, 0.0, 0.01),
    };
    chain([
        Node::Mul {
            inputs: vec![source, envelope],
        },
        gain(level),
    ])
}

pub(crate) fn gain(amount: f32) -> Node {
    Node::Gain {
        amount: amount.into(),
    }
}

pub(crate) fn lowpass(cutoff: impl Into<Value>) -> Node {
    Node::Lowpass {
        cutoff: cutoff.into(),
        q: 0.7,
    }
}

pub(crate) fn highpass(cutoff: impl Into<Value>) -> Node {
    Node::Highpass {
        cutoff: cutoff.into(),
        q: 0.7,
    }
}

pub(super) fn glide(from: f32, to: f32, secs: f32) -> Value {
    Modulator::Slide {
        from,
        to,
        secs,
        curve: Curve::Exp,
    }
    .into()
}

fn wander(from: f32, to: f32, rate: f32, seed: u64) -> Value {
    Modulator::Rand {
        from,
        to,
        rate,
        seed,
    }
    .into()
}

pub(crate) fn modes(base: f32, partials: &[(f32, f32, f32)]) -> Node {
    let modes = partials
        .iter()
        .map(|&(ratio, decay, gain)| Mode {
            freq: base * ratio,
            decay,
            gain,
        })
        .collect();
    Node::Modal { modes, mix: 1.0 }
}

/// A hollow ball: the air inside rings briefly while the skin slaps.
fn rubber(size: Size, vary: f32) -> (f32, Node) {
    let (base, ring) = [(330.0, 0.13), (190.0, 0.2), (115.0, 0.28)][size as usize];
    let body = chain([
        Node::Impact {
            hardness: 0.35,
            velocity: 1.0,
        },
        modes(
            base * vary,
            &[
                (1.0, ring, 1.0),
                (1.62, ring * 0.7, 0.5),
                (2.41, ring * 0.45, 0.35),
                (3.7, ring * 0.3, 0.15),
            ],
        ),
        gain(3.0),
    ]);
    let thump = hit(
        Node::Sine {
            freq: glide(base * vary * 1.5, base * vary * 0.75, 0.05),
        },
        0.001,
        ring * 0.6,
        0.5,
    );
    let slap = chain([
        hit(noise(NoiseColor::Pink), 0.0005, 0.018, 0.5),
        lowpass(base * 9.0),
    ]);
    (0.12 + ring, mix([body, thump, slap]))
}

fn balloon_pop(vary: f32) -> (f32, Node) {
    let crack = chain([
        hit(noise(NoiseColor::White), 0.0003, 0.02, 1.0),
        lowpass(9000.0 * vary),
    ]);
    let burst = chain([
        hit(noise(NoiseColor::Pink), 0.0005, 0.07, 0.9),
        lowpass(glide(5000.0 * vary, 700.0, 0.08)),
    ]);
    let thump = hit(
        Node::Sine {
            freq: glide(520.0 * vary, 110.0, 0.05),
        },
        0.0005,
        0.07,
        0.7,
    );
    let flutter = chain([
        hit(noise(NoiseColor::White), 0.02, 0.12, 0.1),
        highpass(1500.0),
        lowpass(6000.0),
    ]);
    (
        0.24,
        chain([
            mix([crack, burst, thump, flutter]),
            Node::Drive {
                amount: 2.0.into(),
                shape: DriveShape::Tanh,
                aa: None,
            },
        ]),
    )
}

/// A thick string plucked by its own weight, plus the fibres stretching.
fn rope_taut(vary: f32) -> (f32, Node) {
    let string = chain([
        Node::Impact {
            hardness: 0.5,
            velocity: 1.0,
        },
        modes(
            118.0 * vary,
            &[
                (1.0, 0.3, 1.0),
                (2.01, 0.24, 0.8),
                (3.04, 0.18, 0.55),
                (4.09, 0.14, 0.4),
                (5.2, 0.1, 0.25),
                (6.3, 0.08, 0.2),
            ],
        ),
        gain(3.0),
    ]);
    let fibres = chain([
        hit(noise(NoiseColor::Pink), 0.004, 0.11, 1.6),
        Node::Bandpass {
            cutoff: glide(900.0 * vary, 2100.0 * vary, 0.08),
            q: 2.5,
        },
        Node::Gain {
            amount: wander(0.2, 1.0, 90.0, 3),
        },
    ]);
    (0.38, mix([string, fibres]))
}

/// A crack, a pressure wave that falls into the bass, and falling grit.
fn explosion(vary: f32) -> (f32, Node) {
    let crack = hit(noise(NoiseColor::White), 0.0005, 0.03, 0.8);
    let blast = chain([
        hit(noise(NoiseColor::Pink), 0.002, 0.5, 1.3),
        lowpass(glide(7000.0 * vary, 260.0, 0.45)),
    ]);
    let wave = hit(
        Node::Sine {
            freq: glide(150.0 * vary, 38.0, 0.3),
        },
        0.001,
        0.5,
        1.2,
    );
    let rumble = chain([
        hit(noise(NoiseColor::Brown), 0.05, 1.3, 1.1),
        lowpass(420.0),
    ]);
    let grit = chain([
        Node::Mul {
            inputs: vec![
                Node::Dust {
                    density: 45.0,
                    decay: 0.006,
                },
                Node::Env {
                    adsr: Adsr::new(0.25, 1.1, 0.0, 0.05),
                },
            ],
        },
        Node::Bandpass {
            cutoff: wander(900.0, 3200.0, 25.0, 8),
            q: 1.2,
        },
        gain(0.5),
    ]);
    let body = chain([
        mix([crack, blast, wave, rumble]),
        Node::Drive {
            amount: 2.2.into(),
            shape: DriveShape::Tanh,
            aa: None,
        },
    ]);
    (
        1.7,
        chain([
            mix([body, grit]),
            Node::Reverb {
                room: 0.5,
                mix: 0.16,
            },
        ]),
    )
}

/// Tighter than an explosion, with the ring of the barrel.
fn cannon(vary: f32) -> (f32, Node) {
    let crack = hit(noise(NoiseColor::White), 0.0005, 0.02, 0.8);
    let blast = chain([
        hit(noise(NoiseColor::Pink), 0.001, 0.16, 1.2),
        lowpass(glide(5200.0 * vary, 320.0, 0.16)),
    ]);
    let wave = hit(
        Node::Sine {
            freq: glide(210.0 * vary, 52.0, 0.12),
        },
        0.001,
        0.26,
        1.3,
    );
    let barrel = chain([
        Node::Impact {
            hardness: 0.6,
            velocity: 1.0,
        },
        modes(
            305.0 * vary,
            &[(1.0, 0.35, 0.6), (2.32, 0.22, 0.4), (3.9, 0.14, 0.25)],
        ),
    ]);
    let smoke = chain([
        hit(noise(NoiseColor::Pink), 0.06, 0.5, 0.35),
        lowpass(1100.0),
    ]);
    let body = chain([
        mix([crack, blast, wave, barrel, smoke]),
        Node::Drive {
            amount: 2.0.into(),
            shape: DriveShape::Tanh,
            aa: None,
        },
    ]);
    (
        0.95,
        chain([
            body,
            Node::Reverb {
                room: 0.4,
                mix: 0.14,
            },
        ]),
    )
}

/// Sparks over a steady hiss.
fn fuse() -> (f32, Node) {
    let hiss = chain([
        noise(NoiseColor::White),
        highpass(1800.0),
        lowpass(7500.0),
        Node::Gain {
            amount: wander(0.12, 0.3, 22.0, 1),
        },
    ]);
    let sparks = chain([
        Node::Dust {
            density: 38.0,
            decay: 0.004,
        },
        Node::Bandpass {
            cutoff: wander(1800.0, 5200.0, 40.0, 2),
            q: 0.9,
        },
        gain(0.9),
    ]);
    let glow = chain([
        noise(NoiseColor::Pink),
        Node::Bandpass {
            cutoff: wander(500.0, 1100.0, 9.0, 4),
            q: 0.8,
        },
        gain(0.12),
    ]);
    (3.25, mix([hiss, sparks, glow]))
}

/// A small solid-fuel motor: a torn roar with a hollow nozzle tone.
fn rocket() -> (f32, Node) {
    let roar = chain([
        noise(NoiseColor::Pink),
        lowpass(wander(1700.0, 3000.0, 14.0, 5)),
        Node::Gain {
            amount: wander(0.65, 1.0, 26.0, 6),
        },
    ]);
    let nozzle = chain([
        noise(NoiseColor::White),
        Node::Bandpass {
            cutoff: wander(430.0, 560.0, 7.0, 7),
            q: 3.0,
        },
        gain(0.6),
    ]);
    let rumble = chain([noise(NoiseColor::Brown), lowpass(200.0), gain(0.8)]);
    (
        3.25,
        chain([
            mix([roar, nozzle, rumble]),
            Node::Drive {
                amount: 1.8.into(),
                shape: DriveShape::Tanh,
                aa: None,
            },
            highpass(55.0),
        ]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_differ_but_renders_repeat() {
        for sfx in [
            Sfx::BalloonPop,
            Sfx::Impact(Material::Rubber, Size::Light),
            Sfx::RopeTaut,
        ] {
            let (a, b, again) = (
                render(sfx, 0).unwrap(),
                render(sfx, 1).unwrap(),
                render(sfx, 0).unwrap(),
            );
            assert!(a.data == again.data, "{sfx:?} is not deterministic");
            assert!(a.data != b.data, "{sfx:?} repeats itself");
        }
        assert!(render(Sfx::Bell, 0).is_none());
    }

    #[test]
    fn one_shots_start_and_end_quietly() {
        for sfx in [Sfx::Explosion, Sfx::Cannon, Sfx::BalloonPop] {
            let data = render(sfx, 0).unwrap().data;
            assert!(
                data[0].abs() < 3_000 && data.last().unwrap().abs() < 100,
                "{sfx:?}"
            );
        }
    }
}
