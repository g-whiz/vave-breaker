//! The interface with simple sounds, for the emulator only.
//!
//! The image holds no recovery core and starts no watchdog, so it must never be
//! flashed. It says so on its first screen and writes to the log of the emulator.
//! It renders the audio and draws the screen in the main loop, one strip at a time,
//! while an interrupt scans the panel.

#![cfg_attr(target_os = "none", no_std, no_main, feature(asm_experimental_arch))]

#[path = "../emulator_log.rs"]
mod emulator_log;
// The shared interrupt entry calls `service::handle`. The file has a name of its own, so
// that it does not pass for the module of the firmware.
#[path = "panel_scan.rs"]
mod service;
#[path = "../stop.rs"]
mod stop;
#[path = "../vector.rs"]
mod vector;

use fm1::{
    Board,
    audio::{Block, Refill, RefillInterval, Stream},
    display::Display,
    entry,
};
use static_cell::{ConstStaticCell, StaticCell};
use vave_demo::{Memory, Sound};
use vave_ui::{
    Interface, Picture, Session, Time,
    canvas::{Canvas, Colour, SMALL},
};

use crate::service::Input;

entry!(run);

/// The number of frames that the output takes at once.
const FRAMES: usize = 256;
/// The pause after a picture, which leaves the processor idle for most of the time.
const PICTURE_MILLIS: u32 = 40;
/// How long the first screen shows unless a control moves.
const NOTICE_MILLIS: u32 = 4_000;
const NOTICE: [&str; 6] = [
    "vave-breaker",
    "",
    "EMULATOR ONLY",
    "Never flash this image",
    "",
    "Press any key",
];

static SESSION: ConstStaticCell<Session> = ConstStaticCell::new(Session::new());
static PICTURE: ConstStaticCell<Picture> = ConstStaticCell::new(Picture::new());
static INTERFACE: StaticCell<Interface> = StaticCell::new();
static MEMORY: Memory = Memory::new();
static BLOCK: ConstStaticCell<Block<FRAMES>> = ConstStaticCell::new([[0; 2]; FRAMES]);

fn run(board: Board) -> ! {
    set_up(board).run()
}

/// Returns before the main loop starts, so that its temporary values leave the stack.
#[inline(never)]
fn set_up(board: Board) -> Device {
    vector::enable_exceptions();
    let session = SESSION.take();
    if vave_ui::fill_with_demo(session).is_err() {
        emulator_log::write_line("vave-prototype: the demo song does not fit");
    }
    let Ok(display) = board.display.init() else {
        emulator_log::write_line("vave-prototype: no display");
        stop::halt();
    };
    service::start(board.timer2, board.panel.into_controls());
    let Ok(stream) = board.audio.into_stream_with_frames::<FRAMES>() else {
        emulator_log::write_line("vave-prototype: no audio output");
        stop::halt();
    };
    emulator_log::write_line("vave-prototype: started");
    Device {
        session,
        sound: Sound::new(&MEMORY),
        interface: INTERFACE.init_with(Interface::new),
        picture: PICTURE.take(),
        block: BLOCK.take(),
        display,
        stream,
        shows_notice: true,
        last_picture: None,
        last_input: Time::from_millis(0),
    }
}

struct Device {
    session: &'static mut Session,
    sound: Sound,
    interface: &'static mut Interface,
    picture: &'static mut Picture,
    block: &'static mut Block<FRAMES>,
    display: Display,
    stream: Stream<FRAMES>,
    shows_notice: bool,
    /// The end of the last picture, or nothing while one is being drawn.
    last_picture: Option<Time>,
    last_input: Time,
}

impl Device {
    fn run(&mut self) -> ! {
        loop {
            // The stream takes the block that is already there, so a drawing that
            // takes almost a whole period still delays nothing.
            let mut is_late = false;
            let block = &*self.block;
            let refill = self.stream.try_write_with_interval(|interval| {
                is_late = matches!(interval, RefillInterval::Elapsed(periods) if periods.get() > 1);
                block
            });
            if refill == Refill::WouldBlock {
                let now = service::now();
                if self.last_input != now {
                    self.last_input = now;
                    self.take_input(now);
                }
                if self.picture_is_due() {
                    self.draw_strip();
                } else {
                    sleep();
                }
                continue;
            }
            if is_late || refill == Refill::Late {
                emulator_log::write_line("vave-prototype: late audio");
                self.sound.drop_voice();
            }
            self.sound.render(self.session, self.block);
            if self.sound.take_refusal() {
                emulator_log::write_line("vave-prototype: a setting is refused");
            }
        }
    }

    fn picture_is_due(&self) -> bool {
        self.last_picture
            .is_none_or(|then| service::now().millis_since(then) >= PICTURE_MILLIS)
    }

    fn take_input(&mut self, now: Time) {
        self.interface.advance(self.session, now);
        while let Some(input) = service::next_input() {
            match input {
                Input::Volume(volume) => self.sound.set_volume(volume),
                Input::Event(_) if self.shows_notice => self.shows_notice = false,
                Input::Event(event) => self.interface.handle(event, self.session, now),
            }
        }
        if now.millis_since(Time::from_millis(0)) >= NOTICE_MILLIS {
            self.shows_notice = false;
        }
        service::set_lights(self.interface.lights(self.session, now));
    }

    fn draw_strip(&mut self) {
        let now = service::now();
        let draw = |canvas: &mut Canvas<'_>| {
            if self.shows_notice {
                draw_notice(canvas);
            } else {
                self.interface.draw(canvas, self.session, now);
            }
        };
        let display = &mut self.display;
        let mut is_lost = false;
        let is_complete = self.picture.draw_next(draw, |region| {
            let (width, height) = (region.width(), Canvas::HEIGHT.unsigned_abs());
            let written =
                display.write_rect_buffered(region.x(), region.y(), width, height, region.bytes());
            is_lost |= written.is_err();
        });
        self.last_picture = is_complete.then_some(now);
        if self.display.flush().is_err() || is_lost {
            self.picture.forget();
            emulator_log::write_line("vave-prototype: the display does not answer");
        }
    }
}

/// Waits for the next interrupt, of which the timer raises one every 200 us.
#[cfg_attr(
    target_os = "none",
    expect(unsafe_code, reason = "Rust has no other way to stop the processor")
)]
fn sleep() {
    #[cfg(target_os = "none")]
    // SAFETY: The instruction only waits, and changes no register and no memory.
    unsafe {
        core::arch::asm!("idle", options(nomem, nostack, preserves_flags));
    }
}

fn draw_notice(canvas: &mut Canvas<'_>) {
    canvas.clear(Colour::new(12, 14, 20));
    for (line, y) in NOTICE.iter().zip((52..).step_by(24)) {
        let x = (240 - SMALL.width(line)) / 2;
        canvas.text(&SMALL, line, (x, y + 8), Colour::new(255, 197, 61));
    }
}
