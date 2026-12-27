//! Lossless compression of rendered music.
//!
//! Two themes take about 100 MB as plain samples and a third less when packed.
//! That matters on a phone, where Android ends large games first when others need
//! memory. Most layers are quiet or silent for much of the time, so what differs
//! from a simple prediction is small and takes few bits. Blocks stand for
//! themselves, and one is unpacked within microseconds while the music plays.

/// Frames in a block.
pub const BLOCK: usize = 1024;
/// Highest order of the predictors.
const ORDERS: usize = 4;
/// Quotients from here on are written in full instead.
const ESCAPE: u32 = 24;
/// Bits of a sample, and of the difference between two channels.
const FULL: u32 = 17;
/// Bits of a residual that is written in full.
const FULL_RESIDUAL: u32 = 24;

/// A loop of 16-bit frames with one or two channels.
pub struct Packed {
    bits: Vec<u8>,
    /// Where each block begins in `bits`.
    blocks: Vec<u32>,
    frames: usize,
    channels: usize,
}

impl Packed {
    /// Packs `data`, which is interleaved for two channels.
    pub fn new(data: &[i16], channels: usize) -> Self {
        assert!(channels == 1 || channels == 2);
        let mut writer = Writer::default();
        let mut blocks = Vec::with_capacity(data.len() / (channels * BLOCK) + 1);
        let mut samples = [0i32; BLOCK];
        for block in data.chunks(BLOCK * channels) {
            blocks.push(writer.align());
            let count = block.len() / channels;
            let samples = &mut samples[..count];
            for (to, frame) in samples.iter_mut().zip(block.chunks(channels)) {
                *to = i32::from(frame[0]);
            }
            let first = Coding::of(samples);
            first.write(samples, &mut writer);
            if channels == 1 {
                continue;
            }
            for (to, frame) in samples.iter_mut().zip(block.chunks(channels)) {
                *to = i32::from(frame[1]);
            }
            let own = Coding::of(samples);
            // Both channels are often nearly the same.
            for (to, frame) in samples.iter_mut().zip(block.chunks(channels)) {
                *to -= i32::from(frame[0]);
            }
            let difference = Coding::of(samples);
            let is_difference = difference.bits < own.bits;
            writer.put(u32::from(is_difference), 1);
            if is_difference {
                difference.write(samples, &mut writer);
            } else {
                for (to, frame) in samples.iter_mut().zip(block.chunks(channels)) {
                    *to = i32::from(frame[1]);
                }
                own.write(samples, &mut writer);
            }
        }
        writer.align();
        let mut bits = writer.bytes;
        bits.shrink_to_fit();
        Self {
            bits,
            blocks,
            frames: data.len() / channels,
            channels,
        }
    }

    pub fn frames(&self) -> usize {
        self.frames
    }

    pub fn bytes(&self) -> usize {
        self.bits.len() + self.blocks.len() * 4
    }

    /// Unpacks the block with the frame `index` for both ears.
    fn unpack(&self, block: usize, out: &mut [[i16; 2]; BLOCK]) {
        let count = (self.frames - block * BLOCK).min(BLOCK);
        let mut reader = Reader::new(&self.bits, self.blocks[block] as usize);
        let mut samples = [0i32; BLOCK];
        read(&mut reader, &mut samples[..count]);
        for (to, sample) in out.iter_mut().zip(&samples[..count]) {
            *to = [*sample as i16; 2];
        }
        if self.channels == 1 {
            return;
        }
        let is_difference = reader.take(1) == 1;
        read(&mut reader, &mut samples[..count]);
        for (to, sample) in out.iter_mut().zip(&samples[..count]) {
            let base = if is_difference { i32::from(to[0]) } else { 0 };
            to[1] = (base + sample) as i16;
        }
    }
}

/// Reads frames of a [`Packed`] in any order, best one after the other.
pub struct Cursor {
    block: Option<usize>,
    frames: [[i16; 2]; BLOCK],
}

impl Default for Cursor {
    fn default() -> Self {
        Self {
            block: None,
            frames: [[0; 2]; BLOCK],
        }
    }
}

impl Cursor {
    pub fn frame(&mut self, packed: &Packed, index: usize) -> [i16; 2] {
        let block = index / BLOCK;
        if self.block != Some(block) {
            packed.unpack(block, &mut self.frames);
            self.block = Some(block);
        }
        self.frames[index % BLOCK]
    }
}

/// How a block of one channel is written.
#[derive(Clone, Copy)]
struct Coding {
    /// Order of the predictor, or `None` for silence.
    order: Option<usize>,
    /// Low bits of each residual that are written as they are.
    low: u32,
    bits: u64,
}

/// The part of `s[i]` that the samples before it do not tell.
fn residual(order: usize, s: &[i32], i: usize) -> i32 {
    match order {
        0 => s[i],
        1 => s[i] - s[i - 1],
        2 => s[i] - 2 * s[i - 1] + s[i - 2],
        3 => s[i] - 3 * s[i - 1] + 3 * s[i - 2] - s[i - 3],
        _ => s[i] - 4 * s[i - 1] + 6 * s[i - 2] - 4 * s[i - 3] + s[i - 4],
    }
}

/// Small numbers of either sign become small numbers without one.
fn fold(value: i32) -> u32 {
    ((value << 1) ^ (value >> 31)) as u32
}

fn unfold(value: u32) -> i32 {
    (value >> 1) as i32 ^ -((value & 1) as i32)
}

fn cost(value: u32, low: u32) -> u64 {
    let quotient = value >> low;
    u64::from(if quotient < ESCAPE {
        quotient + 1 + low
    } else {
        ESCAPE + FULL_RESIDUAL
    })
}

impl Coding {
    fn of(samples: &[i32]) -> Self {
        if samples.iter().all(|s| *s == 0) {
            return Self {
                order: None,
                low: 0,
                bits: 0,
            };
        }
        let folded =
            |order: usize| (order..samples.len()).map(move |i| fold(residual(order, samples, i)));
        // The smallest numbers take the fewest bits, whatever `low` is.
        let sums = (0..=ORDERS.min(samples.len() - 1))
            .map(|order| (folded(order).map(u64::from).sum::<u64>(), order));
        let (sum, order) = sums.min().expect("there is always the order 0");
        let most = (sum / samples.len() as u64 + 1).ilog2() + 1;
        let (bits, low) = (0..=most)
            .map(|low| (folded(order).map(|v| cost(v, low)).sum::<u64>(), low))
            .min()
            .expect("there is always the range up to 0");
        Self {
            order: Some(order),
            low,
            bits: bits + order as u64 * u64::from(FULL),
        }
    }

    fn write(self, samples: &[i32], writer: &mut Writer) {
        writer.put(self.order.map_or(0, |order| order as u32 + 1), 3);
        let Some(order) = self.order else { return };
        writer.put(self.low, 5);
        for sample in &samples[..order] {
            writer.put(fold(*sample), FULL);
        }
        for i in order..samples.len() {
            let value = fold(residual(order, samples, i));
            let quotient = value >> self.low;
            if quotient < ESCAPE {
                writer.put(1, quotient + 1);
                writer.put(value & ((1 << self.low) - 1), self.low);
            } else {
                writer.put(0, ESCAPE);
                writer.put(value, FULL_RESIDUAL);
            }
        }
    }
}

fn read(reader: &mut Reader, out: &mut [i32]) {
    let Some(order) = reader.take(3).checked_sub(1) else {
        out.fill(0);
        return;
    };
    let low = reader.take(5);
    let order = order as usize;
    for sample in &mut out[..order] {
        *sample = unfold(reader.take(FULL));
    }
    // One loop for each order, so that the compiler can do its best.
    match order {
        0 => out.iter_mut().for_each(|s| *s = reader.residual(low)),
        1 => restore::<1>(reader, low, out, |[a]| a),
        2 => restore::<2>(reader, low, out, |[b, a]| 2 * a - b),
        3 => restore::<3>(reader, low, out, |[c, b, a]| 3 * a - 3 * b + c),
        _ => restore::<4>(reader, low, out, |[d, c, b, a]| 4 * a - 6 * b + 4 * c - d),
    }
}

fn restore<const N: usize>(
    reader: &mut Reader,
    low: u32,
    out: &mut [i32],
    predict: impl Fn([i32; N]) -> i32,
) {
    let mut last: [i32; N] = std::array::from_fn(|i| out[i]);
    for sample in &mut out[N..] {
        *sample = predict(last) + reader.residual(low);
        last.rotate_left(1);
        last[N - 1] = *sample;
    }
}

/// Writes numbers of up to 32 bits, the highest bit first.
#[derive(Default)]
struct Writer {
    bytes: Vec<u8>,
    waiting: u64,
    count: u32,
}

impl Writer {
    fn put(&mut self, value: u32, bits: u32) {
        self.waiting = (self.waiting << bits) | u64::from(value);
        self.count += bits;
        while self.count >= 8 {
            self.count -= 8;
            self.bytes.push((self.waiting >> self.count) as u8);
        }
    }

    /// Fills the current byte and returns where the next one is.
    fn align(&mut self) -> u32 {
        if self.count > 0 {
            self.put(0, 8 - self.count);
        }
        self.bytes.len() as u32
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    /// The next bits, from the highest on.
    window: u64,
    count: u32,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8], at: usize) -> Self {
        Self {
            bytes,
            at,
            window: 0,
            count: 0,
        }
    }

    /// Makes sure that there are at least 56 bits; zeros follow the end.
    fn refill(&mut self) {
        if let Some(next) = self.bytes[self.at..].first_chunk::<8>() {
            self.window |= u64::from_be_bytes(*next) >> self.count;
            let taken = (63 - self.count) / 8;
            self.at += taken as usize;
            self.count += taken * 8;
            return;
        }
        while self.count <= 56 {
            let byte = self.bytes.get(self.at).copied().unwrap_or(0);
            self.at = (self.at + 1).min(self.bytes.len());
            self.window |= u64::from(byte) << (56 - self.count);
            self.count += 8;
        }
    }

    fn skip(&mut self, bits: u32) {
        self.window <<= bits;
        self.count -= bits;
    }

    /// `bits` may be 0 but no more than 32.
    fn take(&mut self, bits: u32) -> u32 {
        if self.count < 32 {
            self.refill();
        }
        let value = (self.window >> 32) >> (32 - bits);
        self.skip(bits);
        value as u32
    }

    fn residual(&mut self, low: u32) -> i32 {
        if self.count < 48 {
            self.refill();
        }
        let zeros = self.window.leading_zeros().min(ESCAPE);
        if zeros == ESCAPE {
            self.skip(ESCAPE);
            return unfold(self.take(FULL_RESIDUAL));
        }
        self.skip(zeros + 1);
        let rest = self.take(low);
        unfold((zeros << low) | rest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(data: &[i16], channels: usize) -> Packed {
        let packed = Packed::new(data, channels);
        assert_eq!(packed.frames(), data.len() / channels);
        let mut cursor = Cursor::default();
        for (index, frame) in data.chunks(channels).enumerate() {
            let wanted = [frame[0], frame[channels - 1]];
            assert_eq!(cursor.frame(&packed, index), wanted, "{index}");
        }
        packed
    }

    fn noise(count: usize, range: i32) -> Vec<i16> {
        let mut state = 0x9e37_79b9u32;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (state % (2 * range as u32 + 1)) as i32 - range
        };
        (0..count)
            .map(|_| next().clamp(-32768, 32767) as i16)
            .collect()
    }

    #[test]
    fn everything_comes_back_unchanged() {
        for channels in [1, 2] {
            for range in [0, 1, 30, 3000, 40000] {
                for frames in [1, 2, 3, 5, BLOCK - 1, BLOCK, BLOCK + 1, 5000] {
                    check(&noise(frames * channels, range), channels);
                }
            }
            // As far from any prediction as it gets.
            let hard = (0..6000).map(|i| if i % 3 == 0 { i16::MAX } else { i16::MIN });
            check(&hard.collect::<Vec<_>>(), channels);
            // A click in silence.
            let mut click = vec![0; 4000];
            click[2100] = i16::MIN;
            assert!(check(&click, channels).bytes() < 600);
        }
    }

    #[test]
    fn a_tone_in_both_ears_takes_little() {
        let tone = |i: i32| (4000.0 * (i as f32 * 0.03).sin()) as i16;
        let data: Vec<i16> = (0..40_000).flat_map(|i| [tone(i), tone(i)]).collect();
        assert!(check(&data, 2).bytes() * 6 < data.len() * 2);
    }

    #[test]
    fn frames_can_be_read_in_any_order() {
        let data = noise(BLOCK * 6, 500);
        let packed = Packed::new(&data, 2);
        let mut cursor = Cursor::default();
        for index in [2500, 0, 3071, 1024, 1023] {
            let wanted = [data[index * 2], data[index * 2 + 1]];
            assert_eq!(cursor.frame(&packed, index), wanted);
        }
    }
}
