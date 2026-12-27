//! The electromagnet, the lift, the kitchen timer, the robot cat and the mirror,
//! made from several short sounds each. Tones and noises come from tono, and what is
//! struck is a sum of partials that die away.

use super::Sfx;
use super::synth::{RATE, chain, gain, glide, highpass, hit, lowpass, mix, noise, perform};
use std::f32::consts::{FRAC_PI_2, TAU};
use tono_core::dsl::{Adsr, DriveShape, Modulator, Node, NoiseColor, Shape, Value};
use tono_core::dsp::Rng;

/// Length of a loop. Whatever repeats in it has to fit a whole number of times.
const CYCLE: f32 = 2.0;
/// Noise fits by fading its end into its start over this time.
const BLEND: f32 = 0.25;

/// Something that is heard within a sound.
enum Layer {
    /// Begins at a time, lasts so long and has a level. In a loop its end is heard
    /// at the start.
    Once(f32, f32, f32, Node),
    /// The same for something that is struck.
    Hit(f32, f32, Struck),
    /// All the time, with frequencies that fit the loop.
    Tone(Node),
    /// All the time, without any rhythm or pitch that could be cut.
    Noise(Node),
}

use Layer::{Hit, Noise, Once, Tone};

/// Renders one take of a sound, or nothing if it is not one of these.
pub(super) fn render(sfx: Sfx, take: u8) -> Option<Vec<f32>> {
    let vary = [1.0, 0.94, 1.07][usize::from(take) % 3];
    let (secs, layers) = match sfx {
        Sfx::MagnetOn => magnet_on(vary),
        Sfx::MagnetOff => magnet_off(vary),
        Sfx::MagnetHum => (CYCLE, magnet_hum()),
        Sfx::MagnetCatch => magnet_catch(vary),
        Sfx::Lift => (CYCLE, lift()),
        Sfx::LiftStop => lift_stop(vary),
        Sfx::TimerStart => timer_start(vary),
        Sfx::TimerTick => timer_tick(take),
        Sfx::TimerRing => timer_ring(),
        Sfx::CatRun => (CYCLE, cat_run()),
        Sfx::CatPurr => (CYCLE, cat_purr()),
        Sfx::CatChirp => cat_chirp(vary),
        Sfx::CatMeow => cat_meow(vary),
        Sfx::CatHiss => cat_hiss(vary),
        Sfx::Glint => glint(vary),
        _ => return None,
    };
    let length = (secs * RATE as f32) as usize;
    let mut out = vec![0.0; length];
    for (index, layer) in layers.into_iter().enumerate() {
        let mut add = |at: f32, level: f32, samples: Vec<f32>| {
            let start = (at * RATE as f32) as usize;
            for (i, x) in samples.into_iter().enumerate() {
                if sfx.is_loop() {
                    out[(start + i) % length] += level * x;
                } else if let Some(place) = out.get_mut(start + i) {
                    *place += level * x;
                }
            }
        };
        let seed = 31 + 7 * index as u64 + u64::from(take);
        match layer {
            Once(at, secs, level, root) => add(at, level, perform(root, secs, seed)),
            Hit(at, level, struck) => add(at, level, struck.ring(seed)),
            Tone(root) => {
                // The second time around everything has settled.
                let samples = perform(root, 2.0 * secs, seed);
                let settled = samples.iter().skip(length);
                out.iter_mut().zip(settled).for_each(|(o, x)| *o += x);
            }
            Noise(root) => {
                let blend = (BLEND * RATE as f32) as usize;
                let samples = perform(root, secs + BLEND, seed);
                for (i, place) in out.iter_mut().enumerate() {
                    let x = samples.get(i).copied().unwrap_or_default();
                    let angle = i as f32 / blend as f32 * FRAC_PI_2;
                    *place += match samples.get(length + i) {
                        Some(rest) if i < blend => x * angle.sin() + rest * angle.cos(),
                        _ => x,
                    };
                }
            }
        }
    }
    Some(out)
}

fn sine(freq: impl Into<Value>, level: f32) -> Node {
    chain([Node::Sine { freq: freq.into() }, gain(level)])
}

fn bandpass(cutoff: impl Into<Value>, q: f32) -> Node {
    Node::Bandpass {
        cutoff: cutoff.into(),
        q,
    }
}

fn sway(center: f32, depth: f32, rate: f32) -> Value {
    Modulator::Lfo {
        shape: Shape::Sine,
        rate,
        depth,
        center,
    }
    .into()
}

/// Rises from `low` to `high` and falls back again.
fn arch(low: f32, high: f32, rise: f32, fall: f32) -> Value {
    Modulator::EnvMod {
        adsr: Adsr::new(rise, fall, 0.0, 0.01),
        from: low,
        to: high,
    }
    .into()
}

/// Something hard that is struck.
struct Struck {
    base: f32,
    /// Multiple of the base, seconds until it has fallen by 20 dB, and level.
    partials: &'static [(f32, f32, f32)],
    /// Seconds that the blow takes. The shorter, the brighter.
    contact: f32,
    /// Level of the scratch of the contact itself.
    scratch: f32,
}

impl Struck {
    fn ring(&self, seed: u64) -> Vec<f32> {
        let longest = self.partials.iter().map(|p| p.1).fold(0.0, f32::max);
        let length = (3.0 * longest * RATE as f32) as usize;
        let mut rng = Rng::new(seed);
        let mut dull = 0.0;
        (0..length)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                let tones = self.partials.iter().map(|(ratio, decay, level)| {
                    let tone = (TAU * self.base * ratio * t).sin();
                    level * tone * 10f32.powf(-t / decay)
                });
                dull += 0.35 * (rng.bi() - dull);
                let scratch = self.scratch * dull * (-t / 0.0025).exp();
                (tones.sum::<f32>() + scratch) * (t / self.contact).min(1.0)
            })
            .collect()
    }
}

/// The contacts of a heavy relay.
fn relay(pitch: f32) -> Struck {
    Struck {
        base: 215.0 * pitch,
        partials: &[
            (1.0, 0.06, 1.0),
            (2.3, 0.045, 0.7),
            (5.1, 0.025, 0.45),
            (9.4, 0.012, 0.25),
        ],
        contact: 0.0006,
        scratch: 0.5,
    }
}

fn magnet_on(vary: f32) -> (f32, Vec<Layer>) {
    let coil = mix([
        hit(Node::Sine { freq: 100.0.into() }, 0.05, 0.3, 0.3),
        hit(Node::Sine { freq: 200.0.into() }, 0.06, 0.32, 0.35),
        hit(Node::Sine { freq: 400.0.into() }, 0.07, 0.26, 0.25),
    ]);
    let layers = vec![Hit(0.0, 0.6, relay(vary)), Once(0.012, 0.45, 1.0, coil)];
    (0.46, layers)
}

/// The field breaks down: the tone sinks and is gone.
fn magnet_off(vary: f32) -> (f32, Vec<Layer>) {
    let tone = |from: f32, to: f32, level| {
        let freq = glide(from, to, 0.22);
        hit(Node::Sine { freq }, 0.004, 0.2, level)
    };
    let coil = mix([tone(200.0, 90.0, 0.4), tone(400.0, 170.0, 0.3)]);
    let layers = vec![Once(0.0, 0.3, 1.0, coil), Hit(0.02, 0.5, relay(0.8 * vary))];
    (0.32, layers)
}

/// Twice the frequency of the mains, with a little of what a loose sheet adds.
fn magnet_hum() -> Vec<Layer> {
    let hum = mix([
        sine(100.0, 0.25),
        sine(200.0, 0.5),
        sine(300.0, 0.18),
        sine(400.0, 0.28),
        sine(600.0, 0.1),
    ]);
    let sheet = chain([
        Node::Sawtooth { freq: 100.0.into() },
        bandpass(1100.0, 1.4),
        gain(0.1),
    ]);
    let amount = sway(0.9, 0.1, 0.5);
    vec![Tone(chain([mix([hum, sheet]), Node::Gain { amount }]))]
}

/// Iron on iron, held so tightly that it hardly rings. It knocks twice before it
/// lies flat.
fn magnet_catch(vary: f32) -> (f32, Vec<Layer>) {
    let knock = |pitch: f32| Struck {
        base: 390.0 * vary * pitch,
        partials: &[
            (1.0, 0.09, 1.0),
            (1.73, 0.08, 0.7),
            (2.76, 0.06, 0.6),
            (4.1, 0.045, 0.4),
            (6.3, 0.025, 0.25),
        ],
        contact: 0.0003,
        scratch: 0.8,
    };
    let layers = vec![
        Hit(0.0, 1.0, knock(1.0)),
        Hit(0.045, 0.35, knock(1.06)),
        Hit(0.075, 0.16, knock(1.1)),
    ];
    (0.34, layers)
}

/// A link of the chain falling onto the wheel.
fn link(pitch: f32) -> Struck {
    Struck {
        base: 1750.0 * pitch,
        partials: &[
            (1.0, 0.03, 1.0),
            (1.47, 0.022, 0.7),
            (2.2, 0.016, 0.4),
            (0.31, 0.03, 0.8),
        ],
        contact: 0.0005,
        scratch: 0.4,
    }
}

/// A small winch: a motor that hums under a chain that ticks along.
fn lift() -> Vec<Layer> {
    const LINKS: usize = 14;
    let motor = chain([
        Node::Sawtooth { freq: 62.0.into() },
        lowpass(520.0),
        highpass(110.0),
        gain(0.32),
    ]);
    let gears = mix([
        sine(sway(248.0, 2.0, 1.0), 0.12),
        sine(sway(496.0, 5.0, 1.5), 0.05),
    ]);
    let mut layers = vec![
        Tone(mix([motor, gears])),
        Noise(chain([
            noise(NoiseColor::Pink),
            bandpass(850.0, 0.8),
            gain(0.1),
        ])),
    ];
    for i in 0..LINKS {
        // No link is quite like another one.
        let odd = ((i * 5) % LINKS) as f32 / LINKS as f32;
        let at = CYCLE * (i as f32 + 0.06 * odd) / LINKS as f32;
        let level = if i % 2 == 0 { 0.085 } else { 0.05 } * (0.8 + 0.4 * odd);
        layers.push(Hit(at, level, link(0.94 + 0.12 * odd)));
    }
    layers
}

fn lift_stop(vary: f32) -> (f32, Vec<Layer>) {
    let clunk = Struck {
        base: 158.0 * vary,
        partials: &[
            (1.0, 0.13, 1.0),
            (2.1, 0.1, 0.9),
            (3.7, 0.06, 0.6),
            (6.2, 0.035, 0.3),
        ],
        contact: 0.0015,
        scratch: 0.6,
    };
    let layers = vec![
        Hit(0.0, 1.0, clunk),
        Hit(0.05, 0.2, link(vary)),
        Hit(0.1, 0.12, link(0.93 * vary)),
        Hit(0.17, 0.06, link(1.04 * vary)),
    ];
    (0.36, layers)
}

/// The escapement in its case of sheet metal.
fn click(pitch: f32) -> Struck {
    Struck {
        base: 1500.0 * pitch,
        partials: &[
            (1.0, 0.016, 1.0),
            (1.83, 0.012, 0.6),
            (2.9, 0.008, 0.3),
            (0.29, 0.03, 0.6),
        ],
        contact: 0.0004,
        scratch: 0.4,
    }
}

fn timer_start(vary: f32) -> (f32, Vec<Layer>) {
    // As long as the hand needs to get to the start of the dial.
    let mut layers: Vec<Layer> = (0..8)
        .map(|i| {
            let t = i as f32 / 8.0;
            Hit(0.25 * t, 0.6 + 0.4 * t, click(vary * (0.8 + 0.5 * t)))
        })
        .collect();
    layers.push(Hit(0.27, 0.9, click(0.7 * vary)));
    (0.38, layers)
}

fn timer_tick(take: u8) -> (f32, Vec<Layer>) {
    let pitch = if take == 0 { 1.0 } else { 0.84 };
    (0.09, vec![Hit(0.0, 1.0, click(pitch))])
}

/// A clapper that shivers against a small bell and runs down.
fn timer_ring() -> (f32, Vec<Layer>) {
    const STROKES: usize = 11;
    let layers = (0..STROKES)
        .map(|i| {
            let t = i as f32 / STROKES as f32;
            let at = 0.055 * i as f32 * (1.0 + 0.35 * t);
            let bell = Struck {
                base: 1568.0,
                partials: &[
                    (1.0, 0.5, 1.0),
                    (1.51, 0.3, 0.25),
                    (2.37, 0.2, 0.3),
                    (3.42, 0.08, 0.12),
                ],
                contact: 0.001,
                scratch: 0.15,
            };
            Hit(at, 0.5 * (1.0 - 0.6 * t * t), bell)
        })
        .collect();
    (1.5, layers)
}

/// Two small servos that work against each other, and the patter of the tyres.
fn cat_run() -> Vec<Layer> {
    const STEPS: usize = 18;
    let servo = |pitch: f32, sweep: f32, rate: f32, level: f32| {
        chain([
            Node::Triangle {
                freq: sway(pitch, sweep, rate),
            },
            gain(level),
        ])
    };
    let whirr = chain([
        mix([
            servo(330.0, 26.0, 4.5, 0.3),
            servo(495.0, 34.0, 3.0, 0.16),
            servo(990.0, 60.0, 4.5, 0.05),
        ]),
        Node::Gain {
            amount: sway(0.8, 0.2, 9.0),
        },
        lowpass(2400.0),
    ]);
    let mut layers = vec![Tone(whirr)];
    for i in 0..STEPS {
        let odd = ((i * 7) % STEPS) as f32 / STEPS as f32;
        let step = Struck {
            base: 260.0 + 90.0 * odd,
            partials: &[(1.0, 0.03, 1.0), (1.9, 0.02, 0.5)],
            contact: 0.002,
            scratch: 0.3,
        };
        let at = CYCLE * (i as f32 + 0.25 * odd) / STEPS as f32;
        layers.push(Hit(at, 0.12 + 0.08 * odd, step));
    }
    layers
}

/// Twenty-five beats a second, deeper on the way out than on the way in.
fn cat_purr() -> Vec<Layer> {
    let beat = |cutoff: Value, level| {
        chain([
            Node::Sawtooth { freq: 25.0.into() },
            bandpass(cutoff, 1.3),
            gain(level),
        ])
    };
    let breath = || Node::Gain {
        amount: sway(0.72, 0.28, 1.0),
    };
    let purr = chain([
        mix([
            beat(sway(230.0, 40.0, 0.5), 0.7),
            beat(sway(620.0, 120.0, 0.5), 0.8),
        ]),
        highpass(120.0),
        breath(),
    ]);
    let air = chain([
        noise(NoiseColor::Pink),
        bandpass(900.0, 0.8),
        Node::Tremolo {
            rate: 25.0,
            depth: 0.9,
        },
        gain(0.16),
    ]);
    // What gives the machine away.
    let servo = chain([sine(sway(400.0, 12.0, 0.5), 0.018), breath()]);
    vec![Tone(purr), Tone(servo), Noise(air)]
}

/// The voice: a buzzer behind a mouth that opens and closes.
fn voice(freq: Value, open: [Value; 2]) -> Node {
    let buzzer = || Node::Sawtooth { freq: freq.clone() };
    let [first, second] = open;
    chain([
        mix([
            chain([buzzer(), bandpass(first, 2.2), gain(1.0)]),
            chain([buzzer(), bandpass(second, 3.0), gain(0.6)]),
            chain([buzzer(), lowpass(500.0), gain(0.2)]),
        ]),
        Node::Drive {
            amount: 1.6.into(),
            shape: DriveShape::Tanh,
            aa: None,
        },
        lowpass(4200.0),
    ])
}

fn cat_chirp(vary: f32) -> (f32, Vec<Layer>) {
    let open = [glide(500.0, 850.0, 0.2), glide(1100.0, 1900.0, 0.2)];
    let purring = chain([
        voice(glide(390.0 * vary, 660.0 * vary, 0.22), open),
        Node::Tremolo {
            rate: 30.0,
            depth: 0.65,
        },
    ]);
    (
        0.3,
        vec![Once(0.0, 0.3, 1.0, hit(purring, 0.03, 0.24, 1.0))],
    )
}

fn cat_meow(vary: f32) -> (f32, Vec<Layer>) {
    let open = [
        arch(420.0, 1000.0, 0.16, 0.42),
        arch(950.0, 2300.0, 0.1, 0.4),
    ];
    let meow = voice(arch(440.0 * vary, 690.0 * vary, 0.13, 0.5), open);
    let toy = Node::Tremolo {
        rate: 55.0,
        depth: 0.2,
    };
    let body = hit(chain([meow, toy]), 0.06, 0.5, 1.0);
    (0.58, vec![Once(0.0, 0.58, 1.0, body)])
}

fn cat_hiss(vary: f32) -> (f32, Vec<Layer>) {
    let hiss = chain([
        noise(NoiseColor::White),
        bandpass(glide(3600.0 * vary, 5200.0 * vary, 0.3), 0.9),
        highpass(1800.0),
        lowpass(8000.0),
    ]);
    let valve = chain([noise(NoiseColor::White), bandpass(1500.0 * vary, 1.5)]);
    let layers = vec![
        Once(0.0, 0.55, 1.0, hit(hiss, 0.05, 0.45, 1.0)),
        Once(0.0, 0.1, 0.5, hit(valve, 0.002, 0.05, 1.0)),
    ];
    (0.55, layers)
}

/// Two tiny glasses, one after the other.
fn glint(vary: f32) -> (f32, Vec<Layer>) {
    let glass = |pitch: f32| Struck {
        base: 2090.0 * vary * pitch,
        partials: &[(1.0, 0.3, 1.0), (2.76, 0.12, 0.15)],
        contact: 0.004,
        scratch: 0.0,
    };
    let layers = vec![Hit(0.0, 0.7, glass(1.0)), Hit(0.07, 0.6, glass(1.5))];
    (0.8, layers)
}
