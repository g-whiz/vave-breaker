use vave_dsp::{
    decoder::STEP_SIZES,
    drums::metal::{LOOP_SAMPLES, Loops},
};
use vave_engine::{
    Fault, KIT, Recording, SampleFormat, TrackReport, context::TickContext, kit::Kit,
    voices::Placement,
};
use vave_mod::{Norm, PatchChange, Place, SongPosition, TICK_FRAMES, TrackModulation};
use vave_seq::{
    Balance, FineOffset, Frame, Key, Level, NoteEnd, NoteId, NoteNumber, NoteStart, TICKS, Tuning,
};

pub(super) const TICK: usize = TICK_FRAMES as usize;

/// The numbers of the parameters of a hit.
pub(super) mod number {
    pub(in super::super) const SAMPLE: u8 = 0;
    pub(in super::super) const SAMPLE_LEVEL: u8 = 1;
    pub(in super::super) const SAMPLE_PITCH: u8 = 2;
    pub(in super::super) const TONE_LEVEL: u8 = 3;
    pub(in super::super) const TONE_FREQUENCY: u8 = 4;
    pub(in super::super) const SWEEP: u8 = 5;
    pub(in super::super) const SWEEP_TIME: u8 = 6;
    pub(in super::super) const INDEX: u8 = 8;
    pub(in super::super) const DECAY: u8 = 9;
    pub(in super::super) const LEVEL: u8 = 10;
    pub(in super::super) const PAN: u8 = 11;
    pub(in super::super) const SAMPLE_DECAY: u8 = 12;
    /// The numbers of a cymbal that mean something else for the other sounds.
    pub(in super::super) const SWELL: u8 = 5;
    pub(in super::super) const SWELL_TIME: u8 = 13;
    pub(in super::super) const CHOKE: u8 = 14;
}

pub(super) const PITCH: u8 = 15;
pub(super) const NOISE: u8 = 65;
pub(super) const KICK_808: u8 = 66;
pub(super) const SNARE_808: u8 = 70;
pub(super) const RIM_808: u8 = 72;
pub(super) const CLAVES: u8 = 74;
pub(super) const CLOSED_HAT: u8 = 75;
pub(super) const OPEN_HAT: u8 = 76;
pub(super) const CYMBAL: u8 = 77;
pub(super) const COWBELL: u8 = 78;

/// Returns the setting that selects an entry of `Sample`.
pub(super) fn sound(entry: u8) -> Norm {
    Norm::for_choice(entry, 81)
}

pub(super) fn choke(group: u8) -> Norm {
    Norm::for_choice(group, 5)
}

/// Returns the setting of a number whose curve is `Square` up to 4 seconds.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the product lies between 0 and 32,768"
)]
pub(super) fn decay(seconds: f32) -> Norm {
    Norm::new(((seconds / 4.0).sqrt() * 32_768.0).round() as u16).unwrap()
}

/// A note for a frame that is counted from the start of the stage.
#[derive(Clone, Copy, Debug)]
pub(super) struct Hit {
    pub(super) frame: usize,
    pub(super) number: u8,
    pub(super) level: u8,
    pub(super) pan: i8,
    /// The value of the note that moves `Pitch`, in semitones.
    pub(super) pitch: i8,
    /// The distance from the note in cents.
    pub(super) offset: i8,
    /// The count of the note, on which its noise depends.
    pub(super) count: u32,
}

pub(super) fn hit(frame: usize, number: u8) -> Hit {
    Hit {
        frame,
        number,
        level: 128,
        pan: 0,
        pitch: 0,
        offset: 0,
        count: u32::from(number),
    }
}

/// A kit that gets its notes without a sequencer.
pub(super) struct Stage<'a> {
    pub(super) modulation: TrackModulation,
    pub(super) kit: Kit,
    pub(super) report: TrackReport,
    pub(super) placements: Vec<Placement>,
    pub(super) audio: [Vec<f32>; 2],
    recordings: Vec<Recording<'a>>,
    loops: Option<Loops<'a>>,
    hits: Vec<Hit>,
    ticks: usize,
}

/// Returns the memory for the loops of a stage.
pub(super) fn memory() -> Box<[i16; LOOP_SAMPLES]> {
    vec![0; LOOP_SAMPLES].try_into().unwrap()
}

impl<'a> Stage<'a> {
    pub(super) fn new(memory: &'a mut [i16; LOOP_SAMPLES]) -> Self {
        let mut stage = Self {
            modulation: TrackModulation::new(),
            kit: Kit::new(),
            report: TrackReport::new(),
            placements: Vec::new(),
            audio: [Vec::new(), Vec::new()],
            recordings: Vec::new(),
            loops: Some(Loops::new(memory)),
            hits: Vec::new(),
            ticks: 0,
        };
        stage.apply(PatchChange::Module(Place::Instrument, Some(&KIT)));
        stage
    }

    pub(super) fn with_recordings(mut self, recordings: &[Recording<'a>]) -> Self {
        self.replace_recordings(recordings);
        self
    }

    pub(super) fn without_loops(mut self) -> Self {
        self.loops = None;
        self
    }

    pub(super) fn replace_recordings(&mut self, recordings: &[Recording<'a>]) {
        self.recordings = recordings.to_vec();
    }

    pub(super) fn apply(&mut self, change: PatchChange) {
        self.modulation.apply(&change).unwrap();
    }

    /// Sets a parameter of a hit.
    pub(super) fn set(&mut self, hit: u8, number: u8, value: Norm) {
        self.set_number(16 * hit + number, value);
    }

    pub(super) fn set_number(&mut self, number: u8, value: Norm) {
        let patch = self.modulation.patch();
        let parameter = patch.parameter(Place::Instrument, number).unwrap();
        self.apply(PatchChange::Base(parameter, value));
    }

    /// Selects a drum model with its default values.
    pub(super) fn select(&mut self, hit: u8, entry: u8) {
        self.set(hit, number::SAMPLE, sound(entry));
        for number in 1..15 {
            if let Some(parameter) = vave_engine::kit::model_descriptor(entry, number) {
                self.set(hit, number, parameter.default_value());
            }
        }
    }

    pub(super) fn play(&mut self, hits: &[Hit]) {
        self.hits.extend(hits);
    }

    /// Returns the hits that wait for a frame before `end`, in the order of their notes.
    pub(super) fn hits_until(&self, end: usize) -> Vec<Hit> {
        let hits = self.hits.iter().filter(|hit| hit.frame < end);
        hits.copied().collect()
    }

    pub(super) fn frames(&self) -> usize {
        self.ticks * TICK
    }

    /// Renders ticks until at least `frames` have passed since the start.
    pub(super) fn run(&mut self, frames: usize) {
        while self.frames() < frames {
            self.tick();
        }
    }

    pub(super) fn tick(&mut self) {
        let start = self.frames();
        let position = start % (TICKS * TICK);
        let due = start..start + TICK;
        let (due, later) = self.hits.iter().partition(|hit| due.contains(&hit.frame));
        self.hits = later;
        for hit in due {
            let frame = Frame::new(u8::try_from(position + hit.frame - start).unwrap()).unwrap();
            let number = NoteNumber::new(hit.number).unwrap();
            let offset = FineOffset::new(hit.offset).unwrap();
            let pitch = Tuning::EQUAL.pitch(number, offset, Key::C);
            let note = NoteStart::new(
                frame,
                NoteId::new(hit.number.into()),
                number,
                pitch,
                hit.count,
            )
            .with_level(Level::new(hit.level).unwrap())
            .with_pan(Balance::new(hit.pan).unwrap())
            .with_engine_value(Balance::new(hit.pitch).unwrap());
            let placement = self.kit.note_on(note, &mut self.modulation);
            self.placements.push(placement);
        }
        self.modulation.tick(SongPosition::START);
        let mut context = TickContext::new(&self.modulation, &self.recordings, 0.0);
        if let Some(loops) = self.loops {
            context = context.with_loops(loops);
        }
        let (mut left, mut right) = ([f32::NAN; TICK], [f32::NAN; TICK]);
        self.kit
            .render(&context, &mut self.report, &mut left, &mut right);
        self.kit.finish_tick(&mut self.modulation);
        self.audio[0].extend(left);
        self.audio[1].extend(right);
        self.ticks += 1;
    }

    pub(super) fn end_note(&mut self, number: u8) {
        let end = NoteEnd::new(Frame::new(0).unwrap(), NoteId::new(number.into()));
        self.kit.note_off(end, &mut self.modulation);
    }

    pub(super) fn silent_recordings(&self) -> u32 {
        self.report.count(Fault::SilentRecording)
    }
}

/// Renders `hits` after `set_up`, and returns both channels.
pub(super) fn render(
    set_up: impl Fn(&mut Stage<'_>),
    hits: &[Hit],
    frames: usize,
) -> [Vec<f32>; 2] {
    let mut memory = memory();
    let mut stage = Stage::new(&mut memory);
    set_up(&mut stage);
    stage.play(hits);
    stage.run(frames);
    stage.audio
}

pub(super) fn largest(samples: &[f32]) -> f32 {
    let levels = samples.iter().map(|sample| sample.abs());
    levels.fold(0.0, f32::max)
}

/// Returns the data of a recording whose samples all lie near `level`, for `blocks` blocks.
pub(super) fn constant(format: SampleFormat, level: i16, blocks: usize) -> Vec<u8> {
    let bytes = match format {
        SampleFormat::ThreeBit => 192,
        SampleFormat::FourBit => 256,
    };
    assert!(STEP_SIZES[0] < 8);
    let mut data = vec![0; bytes * blocks];
    for block in data.chunks_mut(bytes) {
        block[..2].copy_from_slice(&level.to_le_bytes());
    }
    data
}
