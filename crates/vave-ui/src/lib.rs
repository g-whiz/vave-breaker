//! Turns the controls of the device into changes of a song, and a song into
//! pictures.
//!
//! An [`Interface`] knows which screen shows and what each held control means.
//! It takes an [`Event`] for each press, release, and turn, and changes the
//! [`Session`], which holds the song, the sequencer, and the mixer. It also says
//! which [`Lights`] are on.
//!
//! [`Interface::draw`] draws the present screen on a [`canvas::Canvas`], which
//! holds a strip of the display. A [`Picture`] goes through the strips and returns
//! only the [`Region`]s that differ from what the display already shows, so no
//! memory holds a whole picture.
//!
//! The crate is portable. It builds on `vave-seq` and `vave-mod`, uses only
//! `core`, allocates nothing, and holds no unsafe code. Nothing in it is meant for
//! the audio path except [`Session::next_block`], [`Session::mixer`], and
//! [`Session::set_peak`].
//!
//! # Features
//!
//! The crate has no Cargo features.

#![no_std]
#![forbid(unsafe_code)]

pub mod canvas;
mod control;
mod demo;
mod draw;
mod interface;
mod mixer;
mod notes;
mod picture;
mod session;
mod shapes;
mod theme;

pub use control::{Button, Control, Event, Key, Knob, Lights, Time};
pub use demo::fill_with_demo;
pub use interface::{Interface, Screen};
pub use mixer::{Mixer, MixerRow, Send, Strip};
pub use picture::{Picture, Region, SIZE};
pub use session::{Session, TrackKind};
