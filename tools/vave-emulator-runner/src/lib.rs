//! Boots the device images of vave-breaker in the FM-1 emulator and checks what
//! they emit.
//!
//! [`record`] runs an image without a display and returns its [`Recording`],
//! which holds the audio and the log. [`check_tone`] and [`check_results`] judge
//! a recording. [`check_recovery`] and [`check_block`] judge the recovery core,
//! the switch of the clock, and the status message. [`check_ram_reader`] judges
//! the program that reads RAM in download mode, without booting an image.
//! [`check_ram_timing`] does the same for the timing program, and
//! [`check_prototype`] plays a script on the interface of the image for the emulator.
//! [`report_ram_timing`] sets its results against the estimate.
//! [`Package`] unpacks the application from a package for M-Flasher.
//! [`emulator_package`] writes a package that only the emulator opens.
//! [`measure_cost`] estimates the cycles of the kernels, by stage for those that render a
//! part of the full load, and [`compare_cost_table`] sets them beside the table with which
//! the engine plans.
//! The crate runs on the host only. It is a workspace of its own, so that the
//! firmware never depends on the emulator.
//!
//! The emulator computes `f32` with the processor of the host. A check that
//! passes therefore shows that the compiler generated the right code, and says
//! nothing about the arithmetic of the chip. An estimate of cycles counts what the
//! instructions take from RAM. Only a measurement on the chip shows its speed.
//!
//! # Features
//!
//! The crate has no Cargo features.

#![forbid(unsafe_code)]

mod block;
mod board;
mod bridge;
mod bus;
mod clock;
mod clock_and_status;
mod cost;
mod cost_table;
mod cpu1;
mod emulator_package;
mod hold;
mod host_reads;
mod load;
mod machine;
mod package;
mod prototype;
mod ram_reader;
mod ram_timing;
mod ram_timing_report;
mod recovery;
mod results;
mod tone;
mod unit;

pub use block::{BlockError, check_block};
pub use cost::{Cost, Meter};
pub use cost_table::{CostFigure, CostTableError, KernelCycles, compare_cost_table};
pub use emulator_package::emulator_package;
pub use load::{BlockCost, CallCost, CostError, ImageCost, largest_stages, measure_cost};
pub use machine::{RecordError, Recording, StopAt, describe_log, holds_log_register, record};
pub use package::{Package, PackageError};
pub use prototype::{PrototypeError, check_prototype};
pub use ram_reader::{RamReaderError, check_ram_reader};
pub use ram_timing::{CommandCycles, RamTimingCheck, RamTimingError, check_ram_timing};
pub use ram_timing_report::{TimingReport, report_ram_timing};
pub use recovery::{RecoveryError, check_recovery};
pub use results::{ResultsError, check_results};
pub use tone::{SILENT_FRAMES, TONE_FRAMES, Tone, ToneError, check_tone};
