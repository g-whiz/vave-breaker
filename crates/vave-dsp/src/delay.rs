//! A delay, which repeats a signal, and its parameters.

use crate::{
    Ramp,
    half_rate::{Halver, LateDoubler, pack, pairs, unpack},
    parameter::parameter,
};

parameter! {
    /// The time until a delay repeats its input, from 64 to 44,100 frames, which
    /// is almost 1 s.
    ///
    /// The time may lie between two frames.
    Time as frames from 64.0 to 44_100.0
}

parameter! {
    /// The gain from one repeat to the next, from 0 to 0.95.
    ///
    /// At 0, the delay repeats its input once.
    Feedback as value from 0.0 to 0.95
}

/// A delay of one sample of the line.
const ONE: u32 = 1 << 16;

/// The number of samples by which the filters, the pairing of the frames, and the
/// late [`LateDoubler`] delay an impulse.
///
/// The line is read that much earlier. The feedback then takes what was read as
/// many samples ago, which was as far behind the input.
const LATENCY: usize = 3;

/// The number of frames that the interpolation reads on each side of a place.
const REACH: usize = 4;

/// The shortest line, in frames of the line, that holds the shortest delay with
/// its interpolation.
const SHORTEST_LINE: usize = (line_delay(Time::MIN) / ONE) as usize + REACH;

const FEEDBACK_RAMP: u16 = 64;

/// The largest change of the delay in each sample of the line, in samples.
const TOP_SPEED: f32 = 0.5;

/// The number of samples of the line that one pass computes.
const PASS: usize = 24;

/// The number of frames of the line that a sample is made of.
const READ: usize = 2 * REACH;

/// The number of frames of the line that one pass reads: those for its first sample,
/// one more for each further sample, and those that a glide adds.
const WINDOW: usize = READ + PASS + PASS / 2;

const _: () = assert!(
    SHORTEST_LINE - REACH >= LATENCY + REACH + PASS,
    "a pass would read what it writes"
);

/// A stereo delay with feedback, which gives only the repeats.
///
/// The repeats run at half the sample rate in 16-bit memory that the caller
/// lends, so they hold nothing above about 11,000 Hz. They clip at four times the
/// full scale. Without an input, they fall to exactly 0.
///
/// A new time does not click. The delay glides to it like a tape machine and
/// bends the pitch of the repeats meanwhile, by at most a fifth up or an octave
/// down. A change of 1,000 frames takes about 50 ms.
///
/// # Examples
///
/// ```
/// use vave_dsp::delay::{Delay, Feedback, Time};
///
/// let mut delay = Delay::new(Time::new(100.0)?, Feedback::new(0.5)?);
/// let mut line = [0; 1000];
/// let (mut left, mut right) = ([0.0; 128], [0.0; 128]);
/// left[0] = 1.0;
/// delay.process(&mut left, &mut right, &mut line);
/// assert_eq!(left[0], 0.0);
/// assert!(left[100] > 0.3);
/// assert_eq!(right, [0.0; 128]);
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Delay {
    halvers: [Halver; 2],
    doublers: [LateDoubler; 2],
    /// The last samples that were read from the line, the oldest first.
    echoes: [[f32; LATENCY]; 2],
    is_second: bool,
    repeats: Repeats,
}

/// The part of a delay that runs at half the sample rate.
#[derive(Clone, Copy, Debug)]
struct Repeats {
    feedback: Ramp,
    target: u32,
    current: u32,
    speed: f32,
    position: u32,
}

impl Delay {
    /// Creates a delay that has heard nothing yet.
    #[must_use]
    pub fn new(time: Time, feedback: Feedback) -> Self {
        let target = line_delay(time);
        Self {
            halvers: [Halver::new(); 2],
            doublers: [LateDoubler::new(); 2],
            echoes: [[0.0; LATENCY]; 2],
            is_second: false,
            repeats: Repeats {
                feedback: Ramp::new(feedback.value()),
                target,
                current: target,
                speed: 0.0,
                position: 0,
            },
        }
    }

    /// Changes the parameters and keeps the sound in the line.
    ///
    /// The function is safe to call in the audio path. It costs one division.
    pub fn set(&mut self, time: Time, feedback: Feedback) {
        self.repeats.target = line_delay(time);
        self.repeats
            .feedback
            .set_target(feedback.value(), FEEDBACK_RAMP);
    }

    /// Replaces the input in `left` and `right` with its repeats.
    ///
    /// `line` holds the sound of both channels. The caller fills it with zeros
    /// before the first call and then lends the same memory each time. It needs
    /// one sample for each frame of the longest time, and eight more. A shorter
    /// line limits the time. One below 72 samples cannot hold the shortest time and
    /// gives silence. The slices have the same length.
    ///
    /// The function is safe to call in the audio path. Its cost does not depend on
    /// the parameters.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32], line: &mut [i16]) {
        let (line, _) = line.as_chunks_mut::<2>();
        if line.len() < SHORTEST_LINE {
            left.fill(0.0);
            right.fill(0.0);
            return;
        }
        let limit =
            u32::try_from(line.len() - REACH).map_or(u32::MAX, |frames| frames.saturating_mul(ONE));
        self.repeats.fit(line.len(), limit);
        let mut samples = [[0.0; PASS]; 2];
        let mut echoes = [[0.0; LATENCY + PASS]; 2];
        let mut window = [[0.0; 2]; WINDOW];
        let length = left.len().min(right.len());
        let mut start = 0;
        while start < length {
            let end = length.min(start + 2 * PASS);
            let (left, right) = (&mut left[start..end], &mut right[start..end]);
            start = end;
            let frames = left.len();
            let count = pairs(self.is_second, frames);
            let mut channels = [left, right];
            for ((halver, input), samples) in
                self.halvers.iter_mut().zip(&channels).zip(&mut samples)
            {
                halver.process(self.is_second, 0.5, input, samples);
            }
            for (echoes, last) in echoes.iter_mut().zip(&self.echoes) {
                let [first, second, third, ..] = echoes;
                [*first, *second, *third] = *last;
            }
            self.repeats
                .read(line, limit, count, &mut window, &mut echoes);
            self.repeats.write(line, count, &samples, &echoes);
            for (((doubler, echoes), last), output) in self
                .doublers
                .iter_mut()
                .zip(&echoes)
                .zip(&mut self.echoes)
                .zip(&mut channels)
            {
                doubler.process(self.is_second, &echoes[LATENCY - 1..], output);
                if let Some(newest) = echoes.get(count..).and_then(<[_]>::first_chunk) {
                    *last = *newest;
                }
            }
            self.is_second ^= frames % 2 == 1;
        }
    }
}

impl Repeats {
    /// Keeps the delay and the position inside a line of `length` frames.
    fn fit(&mut self, length: usize, limit: u32) {
        self.current = self.current.min(limit);
        if self.position as usize >= length {
            self.position = 0;
        }
    }

    /// Moves the delay by `count` samples and writes what the line holds at each of
    /// them behind the first [`LATENCY`] of `echoes`.
    fn read(
        &mut self,
        line: &[[i16; 2]],
        limit: u32,
        count: usize,
        window: &mut [[f32; 2]; WINDOW],
        [left, right]: &mut [[f32; LATENCY + PASS]; 2],
    ) {
        if count == 0 {
            return;
        }
        let mut delays = [0; PASS];
        let (mut newest, mut oldest) = (usize::MAX, 0);
        for (number, delay) in delays.iter_mut().take(count).enumerate() {
            self.glide(limit);
            *delay = self.current;
            let place = age(self.current, number);
            (newest, oldest) = (newest.min(place), oldest.max(place));
        }
        self.unpack(line, oldest, oldest - newest + READ, window);

        let outputs = left[LATENCY..].iter_mut().zip(&mut right[LATENCY..]);
        for (number, ((left, right), delay)) in outputs.zip(&delays).take(count).enumerate() {
            let frames = window
                .get(oldest - age(*delay, number)..)
                .and_then(<[_]>::first_chunk);
            if let Some(frames) = frames {
                [*left, *right] = interpolate(frames, *delay);
            }
        }
    }

    /// Unpacks `count` frames, of which the first was written `age` frames ago.
    fn unpack(&self, line: &[[i16; 2]], age: usize, count: usize, window: &mut [[f32; 2]; WINDOW]) {
        let position = self.position as usize;
        let start = if position >= age {
            position - age
        } else {
            (position + line.len()).saturating_sub(age)
        };
        let (window, _) = window.split_at_mut(count.min(WINDOW));
        let packed = line.get(start..).unwrap_or_default();
        let (first, second) = window.split_at_mut(packed.len().min(window.len()));
        for (frames, packed) in [(first, packed), (second, line)] {
            for (frame, packed) in frames.iter_mut().zip(packed) {
                *frame = [unpack(packed[0]), unpack(packed[1])];
            }
        }
    }

    /// Writes the first `count` of `samples` to the line, each with the echo that is
    /// due, which is as far back in `echoes`.
    fn write(
        &mut self,
        line: &mut [[i16; 2]],
        count: usize,
        samples: &[[f32; PASS]; 2],
        echoes: &[[f32; LATENCY + PASS]; 2],
    ) {
        let [left, right] = samples;
        let [left_echoes, right_echoes] = echoes;
        let left = left.iter().zip(left_echoes);
        let right = right.iter().zip(right_echoes);
        for ((left, left_echo), (right, right_echo)) in left.zip(right).take(count) {
            let feedback = self.feedback.advance();
            if let Some(frame) = line.get_mut(self.position as usize) {
                *frame = [
                    pack(left + feedback * left_echo),
                    pack(right + feedback * right_echo),
                ];
            }
            self.position += 1;
            if self.position as usize >= line.len() {
                self.position = 0;
            }
        }
    }

    /// Moves the delay towards its target, with a speed that itself changes
    /// smoothly.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "the speed is below 1, and the distance needs no more than the digits of an f32"
    )]
    fn glide(&mut self, limit: u32) {
        const UNIT: f32 = 65_536.0;
        let distance = self.target.min(limit).cast_signed() - self.current.cast_signed();
        let wanted = (distance as f32 / (64.0 * UNIT)).clamp(-TOP_SPEED, TOP_SPEED);
        self.speed += (wanted - self.speed) / 16.0;
        self.current = self
            .current
            .wrapping_add_signed((self.speed * UNIT) as i32)
            .min(limit);
    }
}

/// Returns `time` in samples of the line, with 16 bits after the point.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a time is positive, and the largest one gives less than 2 to the power of 31"
)]
const fn line_delay(time: Time) -> u32 {
    (time.frames() * 32_768.0) as u32
}

/// Returns how many frames before the start of a pass the oldest frame was written
/// that the sample with this `number` in the pass reads for `delay`.
const fn age(delay: u32, number: usize) -> usize {
    (delay / ONE) as usize + REACH - LATENCY - number
}

/// Returns the sum of eight frames, the oldest first, with the weights for the part
/// of `delay` after the point.
///
/// The weights are those of a linear interpolation plus a correction, which is 0
/// at a whole number and does not change the gain at 0 Hz. The constants minimize
/// the largest error up to 8,000 Hz, with more weight on low frequencies, where a
/// gain that varies during a glide would be heard first. The gain is at most 0.01
/// dB, so with the largest feedback every repeat is smaller than the last. The
/// loss is at most 0.04 dB up to 6,000 Hz and 0.93 dB at 8,000 Hz.
#[expect(
    clippy::cast_precision_loss,
    reason = "16 bits fit into an f32 without loss"
)]
#[inline]
fn interpolate(frames: &[[f32; 2]; READ], delay: u32) -> [f32; 2] {
    const EVEN: [f32; REACH] = [-0.010_875_73, 0.051_085_16, -0.154_446_42, 0.114_236_99];
    const ODD: [f32; REACH] = [-0.008_023_885, 0.044_235_76, -0.050_413_73, -0.006_505_917];
    let fraction = (delay % ONE) as f32 / ONE as f32;
    let centred = fraction - 0.5;
    let correction = 4.0 * fraction * (1.0 - fraction);
    let slope = correction * centred;
    let mut weights = [0.0; READ];
    for place in 0..REACH {
        let (even, odd) = (correction * EVEN[place], slope * ODD[place]);
        weights[place] = even + odd;
        weights[READ - 1 - place] = even - odd;
    }
    weights[REACH - 1] += 1.0 - fraction;
    weights[REACH] += fraction;

    let mut sums = [0.0; 2];
    for (weight, frame) in weights.iter().zip(frames.iter().rev()) {
        sums[0] += weight * frame[0];
        sums[1] += weight * frame[1];
    }
    sums
}
