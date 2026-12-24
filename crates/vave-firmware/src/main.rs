//! The firmware image of vave-breaker for the M-VAVE FM-1.
//!
//! The image starts silent, then plays a sine of 1,000 Hz at -40 dB relative to
//! full scale on both channels for as long as it runs. It is a hardware crate
//! that builds on the board support crate `fm1`. On the host it only compiles,
//! and starting it there panics.
//!
//! The image embeds the recovery core, a program linked on its own, which it
//! starts before anything else. An interrupt calls the core once a millisecond
//! and passes it what the USB host sends. The core feeds the watchdog while the
//! main loop, the audio path, and the USB poll all run. A panic or a processor
//! exception stops the image with interrupts masked, so the watchdog resets it.
//!
//! Directly after the core, the image brings the clock from 360 MHz to 320 MHz,
//! or stops when it cannot. A record in RAM then tells why. The main loop answers
//! a status request with the measured clock, the battery count, and the supply
//! flags.
//!
//! The package holds two more binaries. `vave-dsp-check` emits the results of
//! `vave-kernels`, and `vave-prototype` runs the interface for the emulator only.
//!
//! # Features
//!
//! - `emulator-log`: Writes a line at start-up, and one when the audio output
//!   does not start or the image panics, to the log of the emulator. Off by
//!   default, because the register that the emulator reads its log from records
//!   faults on the chip. The binary `vave-dsp-check` needs this feature.
//! - `emulator-prototype`: Builds the binary `vave-prototype`, which has no
//!   recovery core and must never be flashed. Turns on `emulator-log`. Off by
//!   default.
//! - `recovery-test`: Makes a test build. It takes messages that make the image
//!   fail on purpose, gives the recovery core the limits of a test build, and
//!   replaces every sample of the audio output with silence. Off by default.

#![cfg_attr(target_os = "none", no_std, no_main, feature(asm_experimental_arch))]

mod clock;
#[cfg(feature = "emulator-log")]
mod emulator_log;
mod recovery;
mod service;
mod status;
mod stop;
#[cfg(feature = "recovery-test")]
mod test_commands;
mod tone;
mod vector;

use fm1::{
    Board,
    audio::{BLOCK_FRAMES, Block, Refill, StartError, Stream},
};
use vave_recovery::{Path, SysExReader, sysex_bytes};

use crate::status::Status;

#[expect(
    unsafe_code,
    reason = "the start-up code calls the program by its name"
)]
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
extern "C" fn main() -> ! {
    run()
}

#[cfg(not(target_os = "none"))]
fn main() {
    run()
}

/// Starts the recovery core, then the board, then everything else, so that the
/// watchdog covers all of it.
#[expect(
    unsafe_code,
    reason = "the core and the board are taken over only once"
)]
fn run() -> ! {
    // SAFETY: The start-up code calls the program once, with interrupts masked.
    let core = unsafe { recovery::Core::start() };
    // SAFETY: Interrupts are still masked, and the core has started the watchdog
    // and TIMER4. No peripheral that needs a clock is in use yet.
    let clock = unsafe { clock::set_up() };
    #[cfg(feature = "recovery-test")]
    let without_usb = test_commands::fail_start_if_told();
    // SAFETY: The start-up code has set up RAM and runs on CPU0 with interrupts
    // masked. The recovery core has used the timer, the bridge to the power
    // domain, and the pins of one key, all of which the board sets up again, and
    // has released the write limit of the processor, which the board leaves off.
    let board = unsafe { Board::from_reset() };
    vector::enable_exceptions();
    let usb = board.take_usb();
    let power = board.take_power();
    #[cfg(feature = "recovery-test")]
    let usb = usb.filter(|_| !without_usb);
    // SAFETY: The board has just cleared the interrupt configuration, and only
    // the entry of exceptions, which never returns, has been added. The
    // confinement of USB writes is a property of the chip that no source proves.
    // Nothing in the image uses the memory-copy unit but the driver.
    unsafe { service::start(board.timer2, usb, core) };

    let status = Status::new(clock, board.panel, power);

    #[cfg(feature = "emulator-log")]
    emulator_log::write_line(vave_kernels::TONE_LINE);

    match board.audio.into_stream() {
        Ok(stream) => play(stream, status),
        Err(error) => report(error),
    }
    stop::halt()
}

/// Plays the tone after a muted start.
///
/// `fm1` holds the data line of the converter low and fills its two buffers with
/// silence before it starts the output. The first block handed over is silent
/// too, so no sample sounds before this loop runs on time.
fn play(mut stream: Stream, mut status: Status) -> ! {
    #[cfg(feature = "recovery-test")]
    let mut commands = test_commands::TestCommands::new();
    let mut reader = SysExReader::new();
    let mut block: Block = [[0; 2]; BLOCK_FRAMES];
    let mut phase = 0;
    loop {
        recovery::report(Path::MainLoop);
        status.update();
        while let Some(packet) = service::RECEIVED.pop() {
            for &byte in sysex_bytes(&packet) {
                if let Some(message) = reader.push(byte) {
                    status.take(message);
                    #[cfg(feature = "recovery-test")]
                    commands.take(message);
                }
            }
        }
        if stream.try_write(&block) != Refill::WouldBlock {
            #[cfg(feature = "recovery-test")]
            let reports = commands.audio_reports();
            #[cfg(not(feature = "recovery-test"))]
            let reports = true;
            if reports {
                recovery::report(Path::Audio);
            }
            phase = tone::render(&mut block, phase);
            #[cfg(feature = "recovery-test")]
            silence(&mut block);
        }
    }
}

/// Replaces the finished block with silence, after the work to render it.
#[cfg(feature = "recovery-test")]
fn silence(block: &mut Block) {
    core::hint::black_box(&*block);
    *block = [[0; 2]; BLOCK_FRAMES];
}

fn report(error: StartError) {
    let line = match error {
        StartError::Clock => "vave-firmware: no audio output, unknown clock settings",
        StartError::Busy => "vave-firmware: no audio output, already running",
    };
    #[cfg(feature = "emulator-log")]
    emulator_log::write_line(line);
    #[cfg(not(feature = "emulator-log"))]
    let _ = line;
}
