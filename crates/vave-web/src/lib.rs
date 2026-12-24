//! The interface as a WebAssembly module for a web page.
//!
//! [`Device`] stands in for the hardware. It takes presses and turns, renders the
//! sound in blocks, and keeps a picture of the display that a page can show. Between
//! two blocks it draws a part of the picture, as the main loop of the firmware does,
//! so no block has to wait for a whole picture.
//!
//! The module [`exports`] offers one device to JavaScript through numbers and
//! addresses, so the page needs no generated bindings.
//!
//! # Features
//!
//! The crate has no Cargo features.

mod device;
pub mod exports;

pub use device::{Device, FRAMES, PICTURE_BYTES};
