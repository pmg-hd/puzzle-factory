//! Loads, decodes and prepares the samples.

use super::{Origin, Sfx, synth};
use anyhow::{Context, Result, ensure};
use lewton::inside_ogg::OggStreamReader;
use pf_scene::AssetSource;
use std::io::Cursor;

/// The end of a loop is blended into its start over this time.
const BLEND_SECS: f32 = 0.25;
/// No sound of the game is anywhere near this long.
const MAX_SECS: u32 = 30;

/// One mono take.
pub struct Sound {
    pub rate: u32,
    pub data: Vec<i16>,
}

impl Sound {
    pub fn from_f32(rate: u32, samples: &[f32]) -> Self {
        let data = samples
            .iter()
            .map(|x| (x.clamp(-1.0, 1.0) * 32767.0).round() as i16)
            .collect();
        Self { rate, data }
    }

    /// Makes the sound repeat without a seam: the last part fades out over the
    /// first while that fades in. The two are unrelated, hence equal power.
    fn looped(mut self) -> Self {
        let blend = ((BLEND_SECS * self.rate as f32) as usize).min(self.data.len() / 2);
        let length = self.data.len() - blend;
        for i in 0..blend {
            let angle = (i as f32 + 0.5) / blend as f32 * std::f32::consts::FRAC_PI_2;
            let mixed = f32::from(self.data[i]) * angle.sin()
                + f32::from(self.data[length + i]) * angle.cos();
            self.data[i] = mixed.clamp(-32768.0, 32767.0) as i16;
        }
        self.data.truncate(length);
        self
    }
}

/// The compressed files, read up front because the asset source is borrowed.
pub struct Files {
    entries: Vec<(Sfx, u8, Vec<u8>)>,
}

impl Files {
    /// Reads every recording. A missing file only silences that take, but if
    /// none can be read the asset source is broken.
    pub fn read(assets: &dyn AssetSource) -> Result<Self> {
        let mut entries = Vec::new();
        let mut last_error = None;
        for sfx in Sfx::all() {
            for (take, path) in paths(sfx).into_iter().enumerate() {
                match assets.read(&path) {
                    Ok(bytes) => entries.push((sfx, take as u8, bytes)),
                    Err(error) => {
                        log::warn!("sound effect {path}: {error:#}");
                        last_error = Some(error);
                    }
                }
            }
        }
        match last_error {
            Some(error) if entries.is_empty() => {
                Err(error).context("no sound effect could be read")
            }
            _ => Ok(Self { entries }),
        }
    }
}

/// The files of a sound effect, relative to the asset directory.
pub fn paths(sfx: Sfx) -> Vec<String> {
    let name = sfx.name();
    match sfx.entry().origin {
        Origin::Recorded(takes) => (1..=takes).map(|n| format!("sfx/{name}_{n}.ogg")).collect(),
        Origin::Loop => vec![format!("sfx/loop_{name}.ogg")],
        Origin::Synth(_) | Origin::SynthLoop | Origin::SynthCycle => Vec::new(),
    }
}

/// Everything the mixer can play.
pub struct Bank {
    /// Takes by [`Sfx::index`]; empty if a sound could not be prepared.
    takes: Vec<Vec<Sound>>,
}

impl Bank {
    /// Decodes the files and synthesises the rest. Slow, so it runs on the
    /// loader thread.
    pub fn build(files: Files) -> Self {
        let mut takes: Vec<Vec<Sound>> = (0..Sfx::COUNT).map(|_| Vec::new()).collect();
        for (sfx, take, bytes) in files.entries {
            match decode(&bytes) {
                Ok(sound) => {
                    takes[sfx.index()].push(if sfx.is_loop() { sound.looped() } else { sound })
                }
                Err(error) => {
                    log::warn!("sound effect {} take {}: {error:#}", sfx.name(), take + 1)
                }
            }
        }
        for sfx in Sfx::all() {
            let (count, looped) = match sfx.entry().origin {
                Origin::Synth(count) => (count, false),
                Origin::SynthLoop => (1, true),
                Origin::SynthCycle => (1, false),
                _ => continue,
            };
            for take in 0..count {
                if let Some(sound) = synth::render(sfx, take) {
                    takes[sfx.index()].push(if looped { sound.looped() } else { sound });
                }
            }
        }
        Self { takes }
    }

    #[cfg(test)]
    pub fn from_takes(sounds: Vec<(Sfx, Sound)>) -> Self {
        let mut takes: Vec<Vec<Sound>> = (0..Sfx::COUNT).map(|_| Vec::new()).collect();
        for (sfx, sound) in sounds {
            takes[sfx.index()].push(sound);
        }
        Self { takes }
    }

    pub fn takes(&self, sfx: Sfx) -> &[Sound] {
        &self.takes[sfx.index()]
    }
}

/// Decodes Ogg Vorbis and mixes it down to mono. Any malformed input is an error.
pub fn decode(bytes: &[u8]) -> Result<Sound> {
    let mut reader = OggStreamReader::new(Cursor::new(bytes)).context("not a Vorbis file")?;
    let rate = reader.ident_hdr.audio_sample_rate;
    let channels = usize::from(reader.ident_hdr.audio_channels);
    ensure!(
        (8_000..=192_000).contains(&rate) && channels > 0,
        "unsupported format: {rate} Hz, {channels} channels"
    );
    let mut data = Vec::new();
    while let Some(packet) = reader
        .read_dec_packet_itl()
        .context("damaged Vorbis data")?
    {
        if channels == 1 {
            data.extend_from_slice(&packet);
        } else {
            data.extend(packet.chunks_exact(channels).map(|frame| {
                (frame.iter().map(|&x| i32::from(x)).sum::<i32>() / channels as i32) as i16
            }));
        }
        ensure!(
            data.len() <= (MAX_SECS * rate) as usize,
            "longer than {MAX_SECS} seconds"
        );
    }
    ensure!(!data.is_empty(), "no audio");
    data.shrink_to_fit();
    Ok(Sound { rate, data })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pf_scene::assets::DirAssets;

    fn assets() -> DirAssets {
        DirAssets::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets"))
    }

    #[test]
    fn every_effect_has_all_its_takes() {
        let bank = Bank::build(Files::read(&assets()).unwrap());
        for sfx in Sfx::all() {
            let takes = bank.takes(sfx);
            let wanted = match sfx.entry().origin {
                Origin::Recorded(n) | Origin::Synth(n) => usize::from(n),
                _ => 1,
            };
            assert_eq!(takes.len(), wanted, "{sfx:?}");
            for take in takes {
                let peak = take.data.iter().map(|x| x.unsigned_abs()).max().unwrap();
                assert!(peak > 3_000, "{sfx:?} is almost silent");
                let seconds = take.data.len() as f32 / take.rate as f32;
                assert!(seconds > 0.02 && seconds < 7.0, "{sfx:?} lasts {seconds} s");
            }
        }
    }

    #[test]
    fn no_file_is_left_over() {
        let known: std::collections::HashSet<String> = Sfx::all().flat_map(paths).collect();
        let directory = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/sfx");
        for entry in std::fs::read_dir(directory).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            assert!(known.contains(&format!("sfx/{name}")), "{name} is not used");
        }
    }

    #[test]
    fn damaged_files_are_errors_and_never_panic() {
        let good = assets().read("sfx/wood_light_1.ogg").unwrap();
        assert!(decode(&good).is_ok());
        assert!(decode(b"").is_err());
        assert!(decode(b"OggS but not really").is_err());
        assert!(decode(&vec![0xff; 5000]).is_err());
        for cut in (0..good.len()).step_by(211) {
            let _ = decode(&good[..cut]);
        }
        let mut noise = tono_core::dsp::Rng::new(5);
        for _ in 0..300 {
            let mut bad = good.clone();
            for _ in 0..4 {
                let at = ((noise.bi() * 0.5 + 0.5) * (bad.len() - 1) as f32) as usize;
                bad[at] = bad[at].wrapping_add(1 + (noise.bi().abs() * 200.0) as u8);
            }
            let _ = decode(&bad);
        }
    }

    #[test]
    fn missing_files_are_tolerated_unless_nothing_is_there() {
        struct Only;
        impl AssetSource for Only {
            fn read(&self, path: &str) -> Result<Vec<u8>> {
                ensure!(path.contains("wood_light"), "missing");
                Ok(vec![1, 2, 3])
            }
        }
        let bank = Bank::build(Files::read(&Only).unwrap());
        assert!(bank.takes(Sfx::Bell).is_empty());
        assert!(Files::read(&DirAssets::new("/nonexistent")).is_err());
    }

    #[test]
    fn cycles_have_no_seam() {
        for sfx in Sfx::all().filter(|s| s.entry().origin == Origin::SynthCycle) {
            let data = synth::render(sfx, 0).unwrap().data;
            let step = |a: i16, b: i16| (i32::from(a) - i32::from(b)).abs();
            let mut steps: Vec<i32> = data.windows(2).map(|w| step(w[0], w[1])).collect();
            steps.sort_unstable();
            let usual = steps[steps.len() * 99 / 100].max(40);
            let seam = step(data[0], data[data.len() - 1]);
            assert!(seam <= 2 * usual, "{sfx:?}: {seam} against {usual}");
        }
    }

    #[test]
    fn loops_have_no_seam() {
        let rate = 44_100;
        // A ramp jumps at the wrap; blending has to remove the jump.
        let ramp: Vec<f32> = (0..rate).map(|i| i as f32 / rate as f32 - 0.5).collect();
        let looped = Sound::from_f32(rate, &ramp).looped();
        let (first, last) = (looped.data[0], *looped.data.last().unwrap());
        assert!(
            (i32::from(first) - i32::from(last)).abs() < 60,
            "{last} -> {first}"
        );
    }
}
