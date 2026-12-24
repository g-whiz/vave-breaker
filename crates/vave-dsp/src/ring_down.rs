use crate::StereoGain;

/// What remains of voices that were stopped: one signal for each channel, which goes on
/// from their last samples and falls to 0 without a click.
///
/// It lets a new note take the place of a sounding one at once. One ring-down serves all
/// voices of an instrument, however many stop and whenever they do, because it only holds
/// the sum of what they leave. This costs far less than a [`FadeOut`](crate::FadeOut),
/// for which each stopped voice goes on for a while.
///
/// A tone up to 200 Hz goes on with its value and its slope and dies away over a few
/// milliseconds. The rest, such as the noise of a cymbal, starts from its last value and is
/// gone after about 1 ms, because its slope would swing far out and thump. Sines from
/// 235 Hz up belong to the rest. Other tones from about 200 to 400 Hz can have flanks as
/// long and straight as those of a low tone, such as a triangle or an FM tone with a small
/// index. They then go on like one and thump.
///
/// The output can be louder than the last samples of a voice. After a low tone that
/// stops while it rises, it reaches 2.5 times their peak, but stays within 1.2 times the
/// amplitude of a sine. A tone with long straight flanks reaches 1.7 times its amplitude.
///
/// # Examples
///
/// ```
/// use vave_dsp::{RingDown, StereoGain};
///
/// let mut ring_down = RingDown::new();
/// ring_down.stop([&[0.5; 32]; 2], &StereoGain::new(1.0, 0.5));
/// let (mut left, mut right) = ([0.0; 128], [0.0; 128]);
/// ring_down.add(&mut left, &mut right);
/// assert!((0.499..0.501).contains(&left[0]) && (0.249..0.251).contains(&right[0]));
/// assert!(left[127] > 0.0 && left[127] < 0.25);
///
/// for _ in 0..RingDown::FRAMES / 128 {
///     (left, right) = ([0.0; 128], [0.0; 128]);
///     ring_down.add(&mut left, &mut right);
/// }
/// assert_eq!((left, right), ([0.0; 128], [0.0; 128]));
/// assert!(ring_down.is_silent());
/// ```
#[derive(Clone, Copy, Debug)]
pub struct RingDown {
    low: Decay,
    rest: Decay,
}

impl RingDown {
    /// The number of samples in each of the two parts that [`stop`](Self::stop) reads.
    /// Both together last 1.5 ms.
    pub const PART_FRAMES: usize = 32;

    /// The number of frames after which nothing is left of a stopped voice, which are
    /// 29 ms.
    pub const FRAMES: usize = LOW.frames;

    /// Creates a ring-down that is silent.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            low: Decay::SILENT,
            rest: Decay::SILENT,
        }
    }

    /// Takes over from a voice whose last samples went through `gain`.
    ///
    /// `last` holds these samples in two parts, the older one first. A voice that renders
    /// each control tick into one of two buffers in turn therefore needs no copy. A voice
    /// that has made fewer samples has zeros before them. The voice itself has to be silent
    /// from the next frame on.
    ///
    /// A sample that is not finite never reaches the output. If finite samples are so large
    /// that the output becomes infinite, the next voice that leaves a sound ends that. The
    /// function is safe to call in the audio path.
    pub fn stop(&mut self, last: [&[f32; Self::PART_FRAMES]; 2], gain: &StereoGain) {
        let Ending {
            value,
            slope,
            brightness,
        } = Ending::of(last);
        let [.., sample] = *last[1];
        let rest = sample - value;
        let gains = gain.present();
        self.low.start(&LOW, value, slope, gains);
        let slope = -2.0 * brightness * REST.rate * rest;
        self.rest.start(&REST, rest, slope, gains);
    }

    /// Returns whether nothing is left of the voices that were stopped.
    #[must_use]
    pub const fn is_silent(&self) -> bool {
        self.low.frames == 0 && self.rest.frames == 0
    }

    /// Adds the next frames to both channels.
    ///
    /// The slices have the same length, and the frames that only one of them has stay as
    /// they are. The function is safe to call in the audio path.
    pub fn add(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.low.add(&LOW, left, right);
        self.rest.add(&REST, left, right);
    }
}

impl Default for RingDown {
    fn default() -> Self {
        Self::new()
    }
}

/// The number of samples whose average is one point of the curve that an [`Ending`]
/// follows.
const GROUP: usize = 8;

/// How strongly the averages of a tone bend from which the low part begins to shrink, and
/// from which nothing is left of it. For a sine at any phase, the bend is
/// `(2 - 2 cos(8 w))^2`, where `w` is the angle that it turns in one frame. The limits
/// belong to 202 and 232 Hz.
const BENDS: [f32; 2] = [0.0028, 0.0048];

/// How a voice ends.
struct Ending {
    /// The value and the slope of the low part in the last frame.
    value: f32,
    slope: f32,
    /// How far the rest is balanced around 0, from 0 to 1. A signal that falls to 0 on one
    /// side of it would thump beside a bright sound. A tone just above the low part keeps
    /// it, because it clicks less.
    brightness: f32,
}

impl Ending {
    fn of(last: [&[f32; RingDown::PART_FRAMES]; 2]) -> Self {
        const GROUPS: usize = 2 * RingDown::PART_FRAMES / GROUP;
        let groups = last
            .into_iter()
            .flat_map(|part| part.as_chunks::<GROUP>().0);
        let mut means = [0.0; GROUPS];
        for (mean, group) in means.iter_mut().zip(groups) {
            *mean = 0.125 * group.iter().sum::<f32>();
        }
        let (mut bends, mut power) = (0.0, 0.0);
        for [before, mean, after] in means.array_windows() {
            let bend = before - 2.0 * mean + after;
            bends += bend * bend;
            power += mean * mean;
        }
        if bends >= 0.25 * power {
            return Self {
                value: 0.0,
                slope: 0.0,
                brightness: 1.0,
            };
        }
        let bend = bends / power;
        let [lower, upper] = BENDS;
        let share = ((upper - bend) / (upper - lower)).clamp(0.0, 1.0);
        let [.., a, b, c, d] = means;
        let slope = 0.0125 * (3.0 * (d - a) + c - b);
        let curve = 0.007_812_5 * (a - b - c + d);
        Self {
            value: share * (0.25 * (a + b + c + d) + 15.5 * slope + 77.5 * curve),
            slope: share * (slope + 15.5 * curve),
            brightness: 4.0 * bend,
        }
    }
}

/// The time that a [`Decay`] takes.
struct Shape {
    /// The part of the signal by which it falls in each frame at first, if nothing else
    /// drives it.
    rate: f32,
    /// The factor of one frame, which is e to the power of `-rate`.
    factor: f32,
    /// The number of frames after which the signal is cut, about 110 dB below its start or
    /// more.
    frames: usize,
}

const LOW: Shape = Shape {
    rate: 1.0 / 72.0,
    factor: 0.986_207_1,
    frames: 1280,
};

const REST: Shape = Shape {
    rate: 1.0 / 6.0,
    factor: 0.846_481_7,
    frames: 96,
};

/// A signal of two channels that falls to 0 like a critically damped filter of the second
/// order.
#[derive(Clone, Copy, Debug)]
struct Decay {
    values: [f32; 2],
    /// The slope plus the value times the rate.
    drives: [f32; 2],
    frames: usize,
}

impl Decay {
    const SILENT: Self = Self {
        values: [0.0; 2],
        drives: [0.0; 2],
        frames: 0,
    };

    fn start(&mut self, shape: &Shape, value: f32, slope: f32, gains: [f32; 2]) {
        let drive = slope + shape.rate * value;
        let parts = gains.map(|gain| [gain * value, gain * drive]);
        if !drive.is_finite() || parts == [[0.0; 2]; 2] {
            return;
        }
        if !self
            .values
            .iter()
            .chain(&self.drives)
            .all(|held| held.is_finite())
        {
            *self = Self::SILENT;
        }
        for ((sum, drives), [value, drive]) in
            self.values.iter_mut().zip(&mut self.drives).zip(parts)
        {
            *sum += value;
            *drives += drive;
        }
        self.frames = shape.frames;
    }

    #[inline]
    fn add(&mut self, shape: &Shape, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len()).min(self.frames);
        if frames == 0 {
            return;
        }
        let ([mut left_value, mut right_value], [mut left_drive, mut right_drive]) =
            (self.values, self.drives);
        let mut add_frame = |left: &mut f32, right: &mut f32| {
            left_value = (left_value + left_drive) * shape.factor;
            right_value = (right_value + right_drive) * shape.factor;
            left_drive *= shape.factor;
            right_drive *= shape.factor;
            *left += left_value;
            *right += right_value;
        };
        let (lefts, left) = left[..frames].as_chunks_mut::<4>();
        let (rights, right) = right[..frames].as_chunks_mut::<4>();
        for ([a, b, c, d], [e, f, g, h]) in lefts.iter_mut().zip(rights) {
            add_frame(a, e);
            add_frame(b, f);
            add_frame(c, g);
            add_frame(d, h);
        }
        for (left, right) in left.iter_mut().zip(right) {
            add_frame(left, right);
        }
        *self = if frames == self.frames {
            Self::SILENT
        } else {
            Self {
                values: [left_value, right_value],
                drives: [left_drive, right_drive],
                frames: self.frames - frames,
            }
        };
    }
}
