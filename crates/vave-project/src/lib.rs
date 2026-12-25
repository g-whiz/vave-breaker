//! Turns a project into the bytes that flash stores, and reads them back after
//! every check.
//!
//! A [`Project`] holds the open project: its [`Song`](vave_seq::Song), the
//! [`Patch`](vave_mod::Patch) and the [`Chops`](vave_engine::chops::Chops) of each track, the [`Settings`] of the sequencer,
//! and the modules that all tracks share. A [`StoredCopy`] is a project in the
//! bytes of a flash place. A load finds the modules in a [`Catalogue`], and refuses
//! a project with any fault as a whole. A [`LoadError`] says where the fault lies.
//! [`CATALOGUE`] holds the modules of the sound engine, so that every program reads
//! the same projects.
//!
//! A [`Store`] keeps 4 projects in 5 flash places, which it reaches through the
//! trait [`ProjectFlash`]. A [`Save`] or a [`Delete`] writes in small steps, so
//! that the firmware can do other work between them, and a power cut in any step
//! leaves the old version or the new one.
//!
//! The stored bytes are untrusted, so every length, index, number, and version is
//! checked before its use.
//!
//! The crate is portable. It builds on `vave-engine`, `vave-mod`, and `vave-seq`, uses only
//! `core`, allocates nothing, and holds no unsafe code. It is meant for the
//! firmware. No function belongs in the audio path.
//!
//! # Features
//!
//! The crate has no Cargo features.

#![no_std]
#![forbid(unsafe_code)]

mod catalogue;
mod code;
mod counts;
mod crc;
mod error;
mod flash;
mod header;
mod image;
mod modules;
mod number;
mod project;
mod read;
mod store;
mod value;
mod write;
mod writer;

pub use catalogue::{Catalogue, CatalogueError, Instrument, ModuleLists};
pub use counts::{
    BODY_BYTES, NAME_BYTES, PAGE_BYTES, PLACE_BYTES, PLACE_PAGES, PLACE_SECTORS, PLACES, PROJECTS,
    SECTOR_BYTES, SHARED_PARAMETERS, SHARED_PLACES,
};
pub use error::{DamagedCopy, DeleteError, LoadError, LoadFault, SaveError};
pub use flash::{FlashError, ProjectFlash};
pub use header::FORMAT_VERSION;
pub use image::{StoredCopy, write_copy};
pub use modules::CATALOGUE;
pub use number::{FlashPlace, PageIndex, ProjectSlot, RangeError, SectorIndex, SharedPlace};
pub use project::{NameError, Project, ProjectName, Settings, SharedModule, SharedModuleError};
pub use store::{SlotContent, SlotState, Store};
pub use writer::{Delete, Progress, Save, SaveStart};
