//! Writes a picture of each screen as a PNG file into the directory that is the only
//! argument.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use vave_mod::Patch;
use vave_seq::{BlockOutput, TRACKS, TrackIndex};
use vave_ui::{Button, Control, Event, Interface, Key, Knob, Picture, Session, Time};

const SIZE: usize = 240;

struct Device {
    interface: Interface,
    session: Session,
    picture: Picture,
    now: u32,
    directory: PathBuf,
}

impl Device {
    fn event(&mut self, event: Event) {
        let now = Time::from_millis(self.now);
        self.interface.handle(event, &mut self.session, now);
    }

    fn tap(&mut self, control: Control) {
        self.event(Event::Press(control));
        self.event(Event::Release(control));
    }

    fn open(&mut self, clip: Control) {
        self.event(Event::Press(clip));
        self.tap(Control::Button(Button::Edit));
        self.event(Event::Release(clip));
    }

    fn play(&mut self, blocks: u32) {
        let patches = [const { Patch::new() }; TRACKS];
        let mut output = BlockOutput::new();
        for _ in 0..blocks {
            self.session.next_block(&patches, &mut output);
        }
        for (track, peak) in TrackIndex::all().zip([0.7, 0.5, 0.62, 0.3]) {
            self.session.set_peak(track, peak);
        }
        self.now += blocks * 128 / 44;
    }

    fn save(&mut self, name: &str) -> io::Result<()> {
        let now = Time::from_millis(self.now);
        let mut pixels = Vec::with_capacity(SIZE * SIZE * 3);
        for _ in 0..Picture::STRIPS {
            self.picture.draw_next(
                |canvas| self.interface.draw(canvas, &self.session, now),
                |region| {
                    for pixel in region.bytes().as_chunks().0 {
                        let pixel = u16::from_be_bytes(*pixel);
                        let part = |shift: u16, bits: u16| {
                            let highest = (1 << bits) - 1;
                            let value = (pixel >> shift & highest) * 255 / highest;
                            u8::try_from(value).unwrap_or(u8::MAX)
                        };
                        pixels.extend([part(11, 5), part(5, 6), part(0, 5)]);
                    }
                },
            );
        }
        self.picture = Picture::new();
        write_png(&self.directory.join(name).with_extension("png"), &pixels)
    }
}

/// Writes a square picture with 8 bits for each of red, green, and blue, without
/// compression.
fn write_png(path: &Path, pixels: &[u8]) -> io::Result<()> {
    let mut data = vec![0x78, 0x01];
    let rows = pixels.chunks(SIZE * 3).enumerate();
    let mut raw = Vec::new();
    for (number, row) in rows {
        let length = u16::try_from(row.len() + 1).map_err(io::Error::other)?;
        data.push(u8::from(number == SIZE - 1));
        data.extend(length.to_le_bytes());
        data.extend((!length).to_le_bytes());
        data.push(0);
        data.extend(row);
        raw.push(0);
        raw.extend(row);
    }
    let (low, high) = raw.iter().fold((1_u32, 0_u32), |(low, high), byte| {
        let low = (low + u32::from(*byte)) % 65_521;
        (low, (high + low) % 65_521)
    });
    data.extend((high << 16 | low).to_be_bytes());

    let size = u32::try_from(SIZE).map_err(io::Error::other)?.to_be_bytes();
    let header = [&size[..], &size, &[8, 2, 0, 0, 0]].concat();
    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, content) in [(b"IHDR", header), (b"IDAT", data), (b"IEND", Vec::new())] {
        let length = u32::try_from(content.len()).map_err(io::Error::other)?;
        let chunk = [&kind[..], &content].concat();
        file.extend(length.to_be_bytes());
        file.extend(&chunk);
        file.extend(checksum(&chunk).to_be_bytes());
    }
    fs::write(path, file)
}

fn checksum(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |sum, byte| {
        (0..8).fold(sum ^ u32::from(*byte), |sum, _| {
            (sum >> 1) ^ ((sum & 1) * 0xedb8_8320)
        })
    })
}

fn main() -> Result<(), Box<dyn core::error::Error>> {
    let directory = env::args_os().nth(1).ok_or("usage: screens DIRECTORY")?;
    fs::create_dir_all(&directory)?;
    let mut device = Device {
        interface: Interface::new(),
        session: Session::new(),
        picture: Picture::new(),
        now: 1_000,
        directory: directory.into(),
    };
    vave_ui::fill_with_demo(&mut device.session)?;
    let white = |number| Key::white(number).map(Control::Key).ok_or("no such key");
    let black = |number| Key::black(number).map(Control::Key).ok_or("no such key");
    let home = Control::Button(Button::Home);

    device.tap(black(6)?);
    device.play(340);
    device.event(Event::Turn(Knob::Select, 1));
    device.tap(white(1)?);
    device.now = 2_000;
    device.save("overview")?;

    device.tap(black(1)?);
    device.event(Event::Turn(Knob::Two, -8));
    device.save("mixer")?;
    device.tap(white(4)?);
    device.event(Event::Turn(Knob::Select, 1));
    device.event(Event::Turn(Knob::Four, 12));
    device.save("mixer-mute")?;
    device.tap(white(4)?);
    for (number, name) in [(2, "effects"), (3, "macros"), (4, "free")] {
        device.tap(black(number)?);
        device.save(name)?;
    }

    device.tap(home);
    device.open(white(0)?);
    device.event(Event::Turn(Knob::Select, 1));
    device.save("steps-drums")?;
    device.event(Event::Press(white(7)?));
    device.save("steps-drums-held")?;
    device.event(Event::Turn(Knob::Presets, 1));
    device.save("steps-drums-held-2")?;
    device.event(Event::Release(white(7)?));
    device.tap(Control::Button(Button::Seq));
    device.save("track-drums")?;

    device.tap(home);
    device.open(white(5)?);
    device.save("steps-sampler")?;
    device.tap(Control::Button(Button::Seq));
    device.save("track-sampler")?;

    device.tap(home);
    device.open(white(8)?);
    device.event(Event::Turn(Knob::Select, 7));
    device.save("steps-melody")?;
    device.event(Event::Press(black(1)?));
    device.event(Event::Turn(Knob::Select, 3));
    device.event(Event::Turn(Knob::One, -12));
    device.event(Event::Turn(Knob::Two, 9));
    device.save("steps-melody-held")?;
    device.event(Event::Release(black(1)?));
    device.tap(Control::Button(Button::Seq));
    device.event(Event::Press(white(3)?));
    device.save("track-synth")?;

    device.tap(home);
    device.open(white(7)?);
    for number in 0..16 {
        device.tap(white(number)?);
        device.event(Event::Turn(Knob::Select, 1));
    }
    device.save("chops-all")?;
    Ok(())
}
