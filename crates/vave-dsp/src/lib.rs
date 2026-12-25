//! Processes audio and control signals for the vave-breaker firmware.
//!
//! The crate uses only `core` and holds no unsafe code, so the same code runs
//! in the firmware and in tests on the host. [`Ramp`] moves a parameter to a
//! new value in a straight line, which avoids the click of a sudden change, and
//! [`StereoGain`] does so with the level and the pan of a voice.
//! [`sine`] turns a phase into a sine, [`tan`] an angle into its tangent,
//! [`log2`] a level into octaves, [`exp2`] octaves into a ratio, and
//! [`decibels_to_gain`] decibels into a factor.
//!
//! Each public module covers one component of the sound engine. Its parameters
//! are types that refuse a value out of range, so a component never has to check
//! them. Every component runs at the [`SAMPLE_RATE`].
//!
//! ```
//! use vave_dsp::Ramp;
//!
//! let mut gain = Ramp::new(0.0);
//! gain.set_target(1.0, 4);
//!
//! let mut block = [1.0_f32; 6];
//! for sample in &mut block {
//!     *sample *= gain.advance();
//! }
//! assert_eq!(block, [0.25, 0.5, 0.75, 1.0, 1.0, 1.0]);
//! ```
//!
//! # Features
//!
//! The crate has no Cargo features.

#![no_std]
#![forbid(unsafe_code)]

pub mod compressor;
mod decibels;
pub mod decoder;
pub mod delay;
pub mod distortion;
pub mod drums;
mod dynamics;
pub mod envelope;
pub mod eq;
mod exp2;
pub mod filter;
pub mod fm;
mod gain;
pub mod gate;
mod half_rate;
pub mod limiter;
mod log2;
pub mod noise;
pub mod oscillator;
mod parameter;
mod ramp;
pub mod reverb;
mod ring_down;
pub mod ring_modulator;
mod sine;
mod switch;
mod tan;
pub mod three_bit;
mod unrolled;

pub use decibels::decibels_to_gain;
pub use exp2::exp2;
pub use gain::{Crossfade, FadeOut, StereoGain};
pub use log2::log2;
pub use parameter::{Frequency, RangeError};
pub use ramp::Ramp;
pub use ring_down::RingDown;
pub use sine::{SteadySine, sine};
pub use switch::Switch;
pub use tan::tan;

/// The number of frames in each second of audio, about 44,117.647 Hz.
///
/// The FM-1 divides a clock of 24 MHz by 544 to make it.
pub const SAMPLE_RATE: f32 = 24_000_000.0 / 544.0;

/// The number of frames in a control tick, which is the time from one set of
/// parameters to the next.
///
/// A component takes this time to move to new parameters, so that it arrives when the
/// next ones come.
pub const TICK_FRAMES: u16 = 32;
