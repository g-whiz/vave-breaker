//! Models of the sounds of two analogue drum machines, and their parameters.
//!
//! Each model follows the circuit of one group of sounds, and a kind selects the
//! constants of one machine:
//!
//! - [`kick`]: bass drums, toms, and congas, which are one sine with a click.
//! - [`snare`]: snares, toms, rim shots, and claves, which are two sines and a noise.
//! - [`metal`]: hi-hats, cymbals, and cowbells, which are filtered square waves.
//! - [`clap`]: claps, which are bursts of noise with a tail.
//!
//! The constants come from fits of these models to recordings of the machines.
//!
//! A model works in segments of [`TICK_FRAMES`] frames, counted from its start. New
//! settings apply from the next segment on, in which the levels and the pitch move in a
//! straight line, so that a change does not click.

use crate::{
    Frequency, SAMPLE_RATE, TICK_FRAMES, exp2, filter::Cutoff, oscillator::increment,
    parameter::parameter,
};

pub mod clap;
pub mod kick;
pub mod metal;
pub mod presets;
pub mod snare;

parameter! {
    /// The interval by which the pitch of a drum starts above its end, from 0 to 48
    /// semitones.
    Sweep as semitones from 0.0 to 48.0
}

parameter! {
    /// The time in which a part of a drum sound falls by 60 dB, from 0 to 8 seconds.
    ///
    /// Times below 2 ms sound like 2 ms.
    FallTime as seconds from 0.0 to 8.0
}

parameter! {
    /// The time before the level of a drum starts to fall, from 0 to 0.25 seconds.
    Hold as seconds from 0.0 to 0.25
}

parameter! {
    /// A level as a factor, or how strongly a model does something, from 0 to 1.
    Amount as value from 0.0 to 1.0
}

parameter! {
    /// The interval by which a filter of a model lies above the one of its machine,
    /// from -64 to 64 semitones.
    Shift as semitones from -64.0 to 64.0
}

/// The level of -80 dB, below which a fall ends.
const END: f32 = 0.000_1;

/// The shortest time of a fall in seconds.
const SHORTEST_FALL: f32 = 0.002;

const PER_FRAME: f32 = 1.0 / SAMPLE_RATE;

/// The factor that turns a random word into a number from -1 to 1.
const WORD: f32 = 1.0 / 2_147_483_648.0;

/// The settings that have changed since the last segment and need a slow conversion, with one
/// bit for each.
#[derive(Clone, Copy, Debug)]
struct Changes(u8);

impl Changes {
    const NONE: Self = Self(0);

    /// Returns `bits` if `has_changed` is true, and nothing otherwise.
    fn of(bits: u8, has_changed: bool) -> u8 {
        if has_changed { bits } else { 0 }
    }

    const fn contains(self, bits: u8) -> bool {
        self.0 & bits != 0
    }
}

/// Counts the frames of the present segment.
#[derive(Clone, Copy, Debug)]
struct Segment {
    left: u16,
}

impl Segment {
    /// Stands ahead of the first segment.
    const NEW: Self = Self { left: 0 };

    /// Returns the number of the next frames, `wanted` at most, that lie in one segment,
    /// and whether they start it.
    #[inline]
    fn advance(&mut self, wanted: usize) -> (usize, bool) {
        let starts = self.left == 0;
        if starts {
            self.left = TICK_FRAMES;
        }
        let frames = u16::try_from(wanted).unwrap_or(u16::MAX).min(self.left);
        self.left -= frames;
        (frames.into(), starts)
    }
}

/// A value that moves in a straight line in each segment.
#[derive(Clone, Copy, Debug)]
struct Line {
    value: f32,
    step: f32,
    target: f32,
}

impl Line {
    const fn new(value: f32) -> Self {
        Self {
            value,
            step: 0.0,
            target: value,
        }
    }

    /// Starts a segment that ends at `target`.
    fn start(&mut self, target: f32) {
        self.value = self.target;
        self.step = (target - self.value) * (1.0 / f32::from(TICK_FRAMES));
        self.target = target;
    }

    #[inline]
    fn advance(&mut self) -> f32 {
        let value = self.value;
        self.value += self.step;
        value
    }

    /// Returns whether the line has come to rest at 0.
    fn is_silent(&self) -> bool {
        self.step == 0.0 && self.target == 0.0
    }
}

/// A level that falls from 1 by 60 dB in a set time.
#[derive(Clone, Copy, Debug)]
struct Fall(f32);

impl Fall {
    /// Returns the level at the end of the next segment, for a factor of
    /// [`segment_factor`]. Below -80 dB, it is 0.
    fn advance(&mut self, factor: f32) -> f32 {
        self.0 *= factor;
        if self.0 < END {
            self.0 = 0.0;
        }
        self.0
    }
}

/// Returns the factor by which a level that falls by 60 dB in `seconds` falls in `frames`
/// frames.
fn factor(seconds: f32, frames: f32) -> f32 {
    const OCTAVES_OF_60_DB: f32 = 9.965_784;
    exp2(-OCTAVES_OF_60_DB * PER_FRAME * frames / seconds.max(SHORTEST_FALL))
}

/// Returns the factor by which a level that falls by 60 dB in `seconds` falls in a segment.
fn segment_factor(seconds: f32) -> f32 {
    factor(seconds, f32::from(TICK_FRAMES))
}

/// Lowers a level from 0 to 1 by `cut` and stretches it back to 1, so that it falls
/// slowly at first and then ends soon.
fn cut_off(level: f32, cut: f32) -> f32 {
    ((level - cut) / (1.0 - cut)).max(0.0)
}

/// Returns the ratio of an interval in semitones.
fn ratio(semitones: f32) -> f32 {
    exp2(semitones * (1.0 / 12.0))
}

/// Returns `hertz` moved by the [`ratio`] of a shift, within the range of a filter.
fn shifted(hertz: f32, ratio: f32) -> Cutoff {
    Cutoff::limited(hertz * ratio)
}

/// Returns the highest pitch of a sweep less its end, as a multiple of its end.
fn sweep_rise(sweep: Sweep) -> f32 {
    ratio(sweep.semitones()) - 1.0
}

/// Returns the phase step of `hertz`, which counts as 20,000 Hz where it is higher.
fn limited_increment(hertz: f32) -> u32 {
    increment(hertz.min(Frequency::MAX.hertz()))
}

/// Returns `phase` after `frames` steps of `increment`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a segment has few frames, and a phase wraps around"
)]
const fn advanced(phase: u32, increment: u32, frames: usize) -> u32 {
    phase.wrapping_add(increment.wrapping_mul(frames as u32))
}

/// Returns by how much a low-pass filter of the first order approaches its input in one
/// frame, where `hertz` is its cutoff. At 0 Hz, it never moves.
fn smoothing(hertz: f32) -> f32 {
    /// Two pi, divided by the natural logarithm of 2.
    const OCTAVES_PER_TURN: f32 = 9.064_72;
    1.0 - exp2(-OCTAVES_PER_TURN * PER_FRAME * hertz)
}

/// Bends a straight line towards -1 and 1, which it reaches at an input of -1 and 1.
#[inline]
fn bend(x: f32) -> f32 {
    let x = x.clamp(-1.0, 1.0);
    x * (1.5 - 0.5 * x * x)
}

/// How far a sine goes into [`bend`], in octaves from -4 for a clean sine to 3.
#[derive(Clone, Copy, Debug)]
struct Drive {
    octaves: f32,
    /// The gain into the bend and the one after it, which keeps the peak of a sine at 1.
    gains: [f32; 2],
}

impl Drive {
    fn new(drive: Amount) -> Self {
        Self::from_octaves(drive_octaves(drive))
    }

    fn from_octaves(octaves: f32) -> Self {
        let gain = exp2(octaves);
        Self {
            octaves,
            gains: [gain, 1.0 / bend(gain)],
        }
    }

    /// Moves towards `drive` by at most one octave, and returns the gains there.
    ///
    /// The gain before the bend rises while the one after it falls. Both move in a
    /// straight line in a segment, so over many octaves their product would swell in
    /// between.
    fn advance(&mut self, drive: Amount) -> [f32; 2] {
        let step = drive_octaves(drive) - self.octaves;
        if step != 0.0 {
            *self = Self::from_octaves(self.octaves + step.clamp(-1.0, 1.0));
        }
        self.gains
    }
}

fn drive_octaves(drive: Amount) -> f32 {
    7.0 * drive.value() - 4.0
}
