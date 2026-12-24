//! Holds the clips of a song and computes when their notes and automation
//! happen.
//!
//! A [`Clock`] counts musical time in pulses, of which a quarter note has
//! [`PULSES_PER_QUARTER`], and tells on which frame of a block each pulse falls.
//! A [`Song`] holds the clips, the scenes, the tunings that the user edited, and
//! the seed of all random values, and accepts only an [`Edit`] that fits. A
//! [`Swing`] delays every second step, and [`LaneView::span`] finds the part of
//! an automation lane that sounds now, as a segment for `vave-mod`. A [`History`]
//! takes edits back and does them again. A
//! [`Tuning`] turns a note into a [`TunedPitch`].
//!
//! A [`Sequencer`] plays the clips and the notes of the user. For each block, it
//! fills a [`BlockOutput`], whose [`events`](BlockOutput::events) an engine
//! applies in their order. Its [`Status`] tells a screen what plays and what
//! waits.
//!
//! The crate is portable. It builds on `vave-mod`, uses only `core`, allocates
//! nothing, and holds no unsafe code. It is meant for the engine, the project
//! format, and the firmware.
//!
//! # Features
//!
//! The crate has no Cargo features.

#![no_std]
#![forbid(unsafe_code)]

mod clip;
mod counts;
mod effects;
mod event;
mod history;
mod list;
mod live;
mod mode;
mod note;
mod number;
mod output;
mod player;
mod playing;
mod pool;
mod reading;
mod repeats;
mod scene;
mod song;
mod sounding;
mod span;
mod status;
mod swing;
mod time;
mod track;
mod tuning;

pub use clip::{ClipSettings, ClipSwing, LaneSettings, PhantomStep, StepLength};
pub use counts::{
    BLOCK_FRAMES, CLIP_CHUNKS, CLIP_NOTES, CLIP_STEPS, CLIPS, GLIDE_NOTES, LANE_PAGES,
    LANE_SEGMENTS, MIDI_CHANNELS, NOTE_CHUNKS, NOTE_ENDS, NOTE_MESSAGES, NOTE_STARTS,
    NOTES_PER_CHUNK, OCTAVE, PAGES_PER_LANE, PULSES_PER_QUARTER, SCENES, SOUNDING_NOTES,
    STEP_NOTES, STEPS_PER_PAGE, TICKS, TRACKS, USER_TUNINGS,
};
pub use effects::MELODIC_EFFECTS;
pub use event::{ClipStart, Glide, LaneSegment, NoteEnd, NoteId, NoteStart, PreviousNote};
pub use history::{Changed, History, HistoryError};
pub use live::{Frames, InboxFull, LiveNote, NoteSource};
pub use mode::{Key, Mode};
pub use note::{
    Balance, Chance, Condition, Degree, FineOffset, Level, Note, NoteLength, NoteNumber, PassCycle,
    Pitch, RepeatLevel, Repeats,
};
pub use number::{
    ClipIndex, ClipStep, Frame, MidiChannel, RangeError, SceneIndex, StepCount, TickIndex,
    TrackIndex, UserTuningIndex,
};
pub use output::{BlockOutput, Event};
pub use player::{Command, LaunchQuantization, Sequencer};
pub use scene::{Launch, Scene};
pub use song::{ClipId, ClipView, Edit, EditError, LaneView, OTHER_BYTES, Other, Song};
pub use span::LaneSpan;
pub use status::{ClipPosition, Status, TrackStatus};
pub use swing::{Swing, SwingGrid};
pub use time::{BlockTime, Clock, SongTime, Tempo, TickTime};
pub use tuning::{BuiltInTuning, TunedPitch, Tuning, TuningOffset};
