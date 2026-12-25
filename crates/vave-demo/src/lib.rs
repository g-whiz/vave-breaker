//! The simple sounds with which the interface is tried out.
//!
//! [`Sound`] plays the four tracks of a [`Session`](vave_ui::Session): a bass and
//! pads with the synthesizer of `vave-engine`, and drums and breaks that a sine and
//! a noise stand in for. A mixer with a delay and a reverb adds them. Every sound is
//! computed, so the crate holds no samples.
//!
//! The crate is portable. It uses only `core`, allocates nothing, and holds no
//! unsafe code. [`Memory`] holds everything that is too large for a stack.
//!
//! # Features
//!
//! The crate has no Cargo features.

#![no_std]
#![forbid(unsafe_code)]

mod bus;
mod drums;
mod sound;

pub use sound::{Frame, Memory, Sound};
