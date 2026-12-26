use crate::{TICK_FRAMES, ramp::Ramps, unrolled::each_with};

/// The gains with which a signal of one channel goes to the left and to the right.
///
/// It sets the level and the pan of a voice in one pass over the samples.
///
/// # Examples
///
/// ```
/// use vave_dsp::StereoGain;
///
/// let mut gain = StereoGain::new(0.0, 0.5);
/// let (mut left, mut right) = ([1.0; 32], [1.0; 32]);
/// gain.set(1.0, 0.5);
/// gain.add(&[2.0; 32], &mut left, &mut right);
/// assert_eq!((left[15], left[31]), (2.0, 3.0));
/// assert_eq!(right, [2.0; 32]);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct StereoGain(Ramps<2, TICK_FRAMES>);

impl StereoGain {
    /// Creates gains that rest at `left` and `right`, which are finite factors.
    #[must_use]
    pub const fn new(left: f32, right: f32) -> Self {
        Self(Ramps::new([left, right]))
    }

    /// Changes the gains, which have to be finite.
    ///
    /// They move there in a straight line over the next [`TICK_FRAMES`] frames, so that the
    /// change does not click. The function is safe to call in the audio path.
    pub fn set(&mut self, left: f32, right: f32) {
        self.0.set_target([left, right]);
    }

    /// Multiplies the present gains by `factor` at once, and those to which they move.
    ///
    /// When a sounding voice takes over a note with another gain,
    /// [`Envelope::scale`](crate::envelope::Envelope::scale) with the inverse ratio keeps
    /// the loudness, so the change does not click. `factor` is finite. The function is safe
    /// to call in the audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_dsp::StereoGain;
    ///
    /// let mut gain = StereoGain::new(1.0, 0.5);
    /// gain.scale(2.0);
    /// let (mut left, mut right) = ([0.0], [0.0]);
    /// gain.render(&[1.0], &mut left, &mut right);
    /// assert_eq!((left, right), ([2.0], [1.0]));
    /// ```
    pub fn scale(&mut self, factor: f32) {
        self.0.scale(factor);
    }

    /// Writes `input` over both channels.
    ///
    /// The slices have the same length, and the frames that only some of them have
    /// stay as they are. The function is safe to call in the audio path.
    pub fn render(&mut self, input: &[f32], left: &mut [f32], right: &mut [f32]) {
        run(&mut self.0, input, left, right, |output, sample| {
            *output = sample;
        });
    }

    /// Adds `input` to both channels.
    ///
    /// The lengths follow the same rule as in [`render`](Self::render). The function
    /// is safe to call in the audio path.
    #[inline(never)]
    pub fn add(&mut self, input: &[f32], left: &mut [f32], right: &mut [f32]) {
        add(&mut self.0, input, left, right);
    }

    /// Multiplies both channels by their gains in place.
    ///
    /// The lengths follow the same rule as in [`render`](Self::render). The function
    /// is safe to call in the audio path.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        let moving = self.0.moving_frames(frames);
        let (moving_left, left) = left[..frames].split_at_mut(moving);
        let (moving_right, right) = right[..frames].split_at_mut(moving);
        let mut line = self.0.line();
        multiply(moving_left, moving_right, || line.advance());
        self.0.skip(frames);
        let gains = self.0.values();
        multiply(left, right, || gains);
    }

    /// Writes what [`add`](Self::add) would give on two silent channels, which saves the time
    /// to silence them.
    ///
    /// The function is safe to call in the audio path.
    #[inline(never)]
    pub fn add_to_silence(&mut self, input: &[f32], left: &mut [f32], right: &mut [f32]) {
        run(&mut self.0, input, left, right, |output, sample| {
            *output = 0.0 + sample;
        });
    }

    /// Multiplies `output` by the left gain and adds `other` multiplied by the right one.
    ///
    /// The frames that only one of the slices has stay as they are, and the function is safe
    /// to call in the audio path.
    pub fn mix(&mut self, output: &mut [f32], other: &[f32]) {
        let frames = output.len().min(other.len());
        let moving = self.0.moving_frames(frames);
        let (moving_output, output) = output[..frames].split_at_mut(moving);
        let (moving_other, other) = other[..frames].split_at(moving);
        let mut line = self.0.line();
        mix(moving_output, moving_other, || line.advance());
        self.0.skip(frames);
        let gains = self.0.values();
        mix(output, other, || gains);
    }

    /// Returns the gains of the last frame.
    pub(crate) fn present(&self) -> [f32; 2] {
        self.0.values()
    }

    /// Returns gains that fall from the present ones to 0.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn fade_out(&self) -> FadeOut {
        let from = self.0.values();
        FadeOut {
            gains: Ramps::new(from),
            from,
            points: 0,
        }
    }
}

const TICK: usize = TICK_FRAMES as usize;

/// The number of frames from one point of [`FADE_SHAPE`] to the next.
pub(crate) const POINT_FRAMES: u16 = 32;

const _: () = assert!(
    TICK_FRAMES.is_multiple_of(POINT_FRAMES) && FadeOut::FRAMES.is_multiple_of(TICK),
    "the ticks of a fade end at its points"
);

/// Half a period of a cosine from 1 to 0.
pub(crate) const FADE_SHAPE: [f32; FadeOut::FRAMES / POINT_FRAMES as usize] = [
    0.961_939_8,
    0.853_553_4,
    0.691_341_7,
    0.5,
    0.308_658_3,
    0.146_446_6,
    0.038_060_2,
    0.0,
];

/// The end of a voice that gives way to another one: its gains fall to 0 along half a
/// period of a cosine.
///
/// The curve starts and ends nearly flat, so a loud, low tone clicks far less than with a
/// straight line of one control tick. It consists of straight parts of 32 frames, whatever
/// the length of a control tick is.
///
/// # Examples
///
/// ```
/// use vave_dsp::StereoGain;
///
/// let mut fade = StereoGain::new(1.0, 0.5).fade_out();
/// let (mut left, mut right) = ([0.0; 32], [0.0; 32]);
/// for _ in 0..4 {
///     (left, right) = ([0.0; 32], [0.0; 32]);
///     fade.add(&[1.0; 32], &mut left, &mut right);
/// }
/// assert_eq!((left[31], right[31]), (0.5, 0.25));
/// assert!(!fade.is_over());
/// ```
#[derive(Clone, Copy, Debug)]
pub struct FadeOut {
    gains: Ramps<2, POINT_FRAMES>,
    from: [f32; 2],
    points: usize,
}

impl FadeOut {
    /// The length of the fade in frames, which is 5.8 ms at 44,100 Hz.
    pub const FRAMES: usize = 256;

    /// Adds the next [`TICK_FRAMES`] frames of `input` to both channels.
    ///
    /// After the end of the fade, it adds nothing. The function is safe to call in the
    /// audio path.
    pub fn add(&mut self, input: &[f32; TICK], left: &mut [f32; TICK], right: &mut [f32; TICK]) {
        const POINT: usize = POINT_FRAMES as usize;
        let (inputs, _) = input.as_chunks::<POINT>();
        let (lefts, _) = left.as_chunks_mut::<POINT>();
        let (rights, _) = right.as_chunks_mut::<POINT>();
        for ((input, left), right) in inputs.iter().zip(lefts).zip(rights) {
            let Some(factor) = FADE_SHAPE.get(self.points) else {
                return;
            };
            self.points += 1;
            self.gains.set_target(self.from.map(|gain| factor * gain));
            add(&mut self.gains, input, left, right);
        }
    }

    /// Makes the fade end within `frames` frames, or as soon as it can.
    ///
    /// If the rest of the fade fits, nothing changes. Otherwise the next call of
    /// [`add`](Self::add) goes further along the curve, so a caller that knows its number of
    /// frames before each call divides the rest over them. The shortest end takes 32 frames.
    /// The function is safe to call in the audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_dsp::StereoGain;
    ///
    /// let mut fade = StereoGain::new(1.0, 1.0).fade_out();
    /// let (mut left, mut right) = ([0.0; 32], [0.0; 32]);
    /// for frames in [64, 32] {
    ///     fade.end_within(frames);
    ///     fade.add(&[1.0; 32], &mut left, &mut right);
    /// }
    /// assert!(fade.is_over());
    /// ```
    pub const fn end_within(&mut self, frames: usize) {
        let calls = match frames / TICK {
            0 => 1,
            calls => calls,
        };
        let left = self.frames_left() / TICK;
        if left > calls {
            self.points += left.div_ceil(calls) - 1;
        }
    }

    /// Returns the present gains, as gains that stay where they are.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn gain(&self) -> StereoGain {
        let [left, right] = self.gains.values();
        StereoGain::new(left, right)
    }

    /// Returns the number of frames until the gains reach 0.
    #[must_use]
    pub const fn frames_left(&self) -> usize {
        FADE_SHAPE.len().saturating_sub(self.points) * TICK
    }

    /// Returns whether the gains have reached 0.
    #[must_use]
    pub const fn is_over(&self) -> bool {
        self.points >= FADE_SHAPE.len()
    }
}

/// The change from one stereo signal to another one, along half a period of a cosine.
///
/// The gains of both signals add up to 1 in each frame. Two signals that are alike, such as
/// one input ahead of an effect and after it, therefore keep their level. The curve and its
/// length are those of [`FadeOut`].
///
/// # Examples
///
/// ```
/// use vave_dsp::Crossfade;
///
/// let mut fade = Crossfade::new();
/// let old = [[1.0; 32]; 2];
/// let mut frames = 0;
/// while !fade.is_over() {
///     let (mut left, mut right) = ([0.0; 32], [0.5; 32]);
///     fade.process(&old, &mut left, &mut right);
///     frames += 32;
///     if frames == 128 {
///         assert_eq!((left[31], right[31]), (0.5, 0.75));
///     }
/// }
/// assert_eq!(frames, Crossfade::FRAMES);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Crossfade {
    /// The gain of the old signal.
    gain: Ramps<1, POINT_FRAMES>,
    points: usize,
}

impl Default for Crossfade {
    fn default() -> Self {
        Self::new()
    }
}

impl Crossfade {
    /// The length of the change in frames.
    pub const FRAMES: usize = FadeOut::FRAMES;

    /// Creates a change that starts with only the old signal.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            gain: Ramps::new([1.0]),
            points: 0,
        }
    }

    /// Mixes the next [`TICK_FRAMES`] frames of `old` into the new signal, which `left` and
    /// `right` hold.
    ///
    /// After the end of the change, it leaves the new signal as it is. The function is safe
    /// to call in the audio path.
    pub fn process(
        &mut self,
        [old_left, old_right]: &[[f32; TICK]; 2],
        left: &mut [f32; TICK],
        right: &mut [f32; TICK],
    ) {
        const POINT: usize = POINT_FRAMES as usize;
        let (old_lefts, _) = old_left.as_chunks::<POINT>();
        let (old_rights, _) = old_right.as_chunks::<POINT>();
        let (lefts, _) = left.as_chunks_mut::<POINT>();
        let (rights, _) = right.as_chunks_mut::<POINT>();
        let old = old_lefts.iter().zip(old_rights);
        for ((old_left, old_right), (left, right)) in old.zip(lefts.iter_mut().zip(rights)) {
            let Some(factor) = FADE_SHAPE.get(self.points) else {
                return;
            };
            self.points += 1;
            self.gain.set_target([*factor]);
            let mut line = self.gain.line();
            let old = old_left.iter().zip(old_right);
            for ((old_left, old_right), (left, right)) in old.zip(left.iter_mut().zip(right)) {
                let [gain] = line.advance();
                *left += gain * (old_left - *left);
                *right += gain * (old_right - *right);
            }
            self.gain.skip(POINT);
        }
    }

    /// Returns whether only the new signal is left.
    #[must_use]
    pub const fn is_over(&self) -> bool {
        self.points >= FADE_SHAPE.len()
    }
}

fn add<const FRAMES: u16>(
    gains: &mut Ramps<2, FRAMES>,
    input: &[f32],
    left: &mut [f32],
    right: &mut [f32],
) {
    run(gains, input, left, right, |output, sample| {
        *output += sample;
    });
}

#[inline]
fn run<const FRAMES: u16>(
    ramps: &mut Ramps<2, FRAMES>,
    input: &[f32],
    left: &mut [f32],
    right: &mut [f32],
    put: impl Fn(&mut f32, f32),
) {
    let frames = input.len().min(left.len()).min(right.len());
    let moving = ramps.moving_frames(frames);
    let (moving_input, input) = input[..frames].split_at(moving);
    let (moving_left, left) = left[..frames].split_at_mut(moving);
    let (moving_right, right) = right[..frames].split_at_mut(moving);
    let mut line = ramps.line();
    run_with(moving_input, moving_left, moving_right, &put, || {
        line.advance()
    });
    ramps.skip(frames);
    let gains = ramps.values();
    run_with(input, left, right, &put, || gains);
}

#[inline]
fn run_with(
    input: &[f32],
    left: &mut [f32],
    right: &mut [f32],
    put: impl Fn(&mut f32, f32),
    mut gains: impl FnMut() -> [f32; 2],
) {
    let mut put_frame = |input: f32, left: &mut f32, right: &mut f32| {
        let [left_gain, right_gain] = gains();
        put(left, input * left_gain);
        put(right, input * right_gain);
    };
    let (inputs, input) = input.as_chunks::<4>();
    let (lefts, left) = left.as_chunks_mut::<4>();
    let (rights, right) = right.as_chunks_mut::<4>();
    for (([a, b, c, d], [e, f, g, h]), [i, j, k, l]) in inputs.iter().zip(lefts).zip(rights) {
        put_frame(*a, e, i);
        put_frame(*b, f, j);
        put_frame(*c, g, k);
        put_frame(*d, h, l);
    }
    for ((input, left), right) in input.iter().zip(left).zip(right) {
        put_frame(*input, left, right);
    }
}

#[inline]
fn multiply(left: &mut [f32], right: &mut [f32], mut gains: impl FnMut() -> [f32; 2]) {
    let mut multiply_frame = |left: &mut f32, right: &mut f32| {
        let [left_gain, right_gain] = gains();
        *left *= left_gain;
        *right *= right_gain;
    };
    let (lefts, left) = left.as_chunks_mut::<4>();
    let (rights, right) = right.as_chunks_mut::<4>();
    for ([a, b, c, d], [e, f, g, h]) in lefts.iter_mut().zip(rights) {
        multiply_frame(a, e);
        multiply_frame(b, f);
        multiply_frame(c, g);
        multiply_frame(d, h);
    }
    for (left, right) in left.iter_mut().zip(right) {
        multiply_frame(left, right);
    }
}

#[inline]
fn mix(output: &mut [f32], other: &[f32], mut gains: impl FnMut() -> [f32; 2]) {
    each_with(output, other, |output, other| {
        let [output_gain, other_gain] = gains();
        *output = *output * output_gain + other * other_gain;
    });
}
