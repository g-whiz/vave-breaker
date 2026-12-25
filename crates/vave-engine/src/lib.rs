//! Turns the notes of a track into sound.
//!
//! The crate holds what the instruments and effects of a track share. [`SAMPLER`],
//! [`KIT`], and [`SYNTHESIZER`] describe the parameters of the instruments, [`FILTER`],
//! [`DISTORTION`], [`EQ`], [`COMPRESSOR`], [`GATE`], and [`RING_MODULATOR`] those of the
//! insert effects, and [`CHANNEL`] and [`MIXER`] those of the mixer. [`voices`] finds a
//! voice for each note and lets a replaced chop of a sampler fade out. [`note`] holds the values and the pan of a note, and [`context`] what an
//! instrument or an insert reads in a tick. A [`Recording`] is a checked sample of a break
//! or a drum. A [`TrackReport`] counts what went wrong in the audio path, which returns no
//! errors.
//!
//! [`sampler`], [`kit`], and [`synthesizer`] hold the instruments. [`chops`] says which part
//! of which recording each note of the sampler plays, and [`waveform`] turns a part of a
//! recording into the columns of a picture. [`slot`] holds an insert effect of a track and
//! changes it without a click.
//!
//! [`channel`] sets the level, the pan, and the sends of a track, and [`mixer`] adds the
//! tracks. A [`TrackAudio`] goes from the one to the other.
//!
//! [`overload`] decides which voices end if a core has too much to do. Nothing calls it yet.
//!
//! The crate is portable. It builds on `vave-dsp`, `vave-mod`, and `vave-seq`, uses only
//! `core`, allocates nothing, and holds no unsafe code. It is meant for the firmware.
//!
//! # Features
//!
//! The crate has no Cargo features.

#![no_std]
#![forbid(unsafe_code)]

mod audio;
pub mod channel;
pub mod chops;
pub mod context;
mod counts;
mod insert;
pub mod kit;
pub mod mixer;
pub mod note;
pub mod overload;
mod recording;
mod report;
pub mod sampler;
pub mod slot;
pub mod synthesizer;
mod tables;
pub mod voices;
pub mod waveform;

pub use audio::{StereoBlock, TickAudio, TrackAudio};
pub use counts::{
    DRUM_TRACKS, InstrumentLimit, SAMPLER_TRACKS, SHOWN_PARAMETERS, SOUNDING_HITS,
    SYNTHESIZER_VOICES, check_instruments,
};
pub(crate) use counts::{INSERT_SLOT_BYTES, INSTRUMENT_BYTES};
pub use recording::{Recording, RecordingError, SampleFormat};
pub use report::{Fault, TrackReport};
pub use tables::{
    CHANNEL, COMPRESSOR, DISTORTION, EQ, FILTER, GATE, KIT, MIXER, RING_MODULATOR, SAMPLER,
    SYNTHESIZER,
};

/// The samples of one channel for a control tick.
pub type TickBuffer = [f32; vave_dsp::TICK_FRAMES as usize];
