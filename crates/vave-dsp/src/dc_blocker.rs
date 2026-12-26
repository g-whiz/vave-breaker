//! A DC blocker, which is a high-pass filter that takes the DC offset out of a signal.

use core::f32::consts::PI;

use crate::SAMPLE_RATE;

/// The part of the distance to the input that the estimate of the offset covers in each
/// frame.
const FOLLOW: f32 = 2.0 * PI * DcBlocker::CUTOFF / SAMPLE_RATE;

/// Removes the DC offset of a stereo signal, which is what remains at 0 Hz.
///
/// A pulse whose two halves differ in length has such an offset. Nobody hears it, but it
/// takes up headroom ahead of a [`Limiter`](crate::limiter::Limiter).
///
/// The filter is of the first order. It takes 0.1 dB from a tone of 30 Hz and moves its
/// phase by 9 degrees, and higher tones change less. An offset that begins at once is
/// down to a hundredth after 150 ms. Rounding leaves up to a ten-thousandth of it.
///
/// # Examples
///
/// ```
/// use vave_dsp::dc_blocker::DcBlocker;
///
/// let mut blocker = DcBlocker::new();
/// let (mut left, mut right) = ([0.5; 128], [-0.25; 128]);
/// for _ in 0..200 {
///     (left, right) = ([0.5; 128], [-0.25; 128]);
///     blocker.process(&mut left, &mut right);
/// }
/// assert!(left.iter().chain(&right).all(|sample| sample.abs() < 0.001));
/// ```
#[derive(Clone, Copy, Debug)]
pub struct DcBlocker {
    /// The estimated offset of each channel.
    offsets: [f32; 2],
}

impl DcBlocker {
    /// The frequency in hertz at which a tone loses 3 dB.
    pub const CUTOFF: f32 = 5.0;

    /// The largest offset that the filter follows from one slice to the next.
    ///
    /// It bounds how long a single broken sample is heard. A caller keeps the offsets of its
    /// signals well below it.
    pub const LARGEST_OFFSET: f32 = 32.0;

    /// Creates a filter that has seen only silence.
    #[must_use]
    pub const fn new() -> Self {
        Self { offsets: [0.0; 2] }
    }

    /// Filters one slice of each channel in place.
    ///
    /// Both slices have the same length, and the frames that only one of them has stay as
    /// they are. After an input that is not finite, or that moves the estimate of the offset
    /// above [`LARGEST_OFFSET`](Self::LARGEST_OFFSET), the rest of the slice can be anything,
    /// and the next slice starts with a new estimate. The function is safe to call in the
    /// audio path.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        let [mut left_offset, mut right_offset] = self.offsets;
        let (lefts, left) = left[..frames].as_chunks_mut::<4>();
        let (rights, right) = right[..frames].as_chunks_mut::<4>();
        for (left, right) in lefts.iter_mut().zip(rights) {
            for (left, right) in left.iter_mut().zip(right) {
                block(&mut left_offset, left);
                block(&mut right_offset, right);
            }
        }
        for (left, right) in left.iter_mut().zip(right) {
            block(&mut left_offset, left);
            block(&mut right_offset, right);
        }
        self.offsets = [left_offset, right_offset].map(usable_or_zero);
    }
}

impl Default for DcBlocker {
    fn default() -> Self {
        Self::new()
    }
}

#[inline]
fn block(offset: &mut f32, sample: &mut f32) {
    *sample -= *offset;
    *offset += FOLLOW * *sample;
}

/// Returns 0 for an estimate that a broken input has left, and for one so small that its
/// decay would end in subnormal numbers.
#[inline]
fn usable_or_zero(offset: f32) -> f32 {
    if (1e-20..=DcBlocker::LARGEST_OFFSET).contains(&offset.abs()) {
        offset
    } else {
        0.0
    }
}
