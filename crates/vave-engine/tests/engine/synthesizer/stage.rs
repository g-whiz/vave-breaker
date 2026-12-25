use vave_engine::{SYNTHESIZER, TrackReport, context::TickContext, synthesizer::Synthesizer};
use vave_mod::{Norm, Patch, PatchChange, Place, TICK_FRAMES, TrackModulation};
use vave_seq::{
    BLOCK_FRAMES, Balance, BlockOutput, ClipId, ClipIndex, Command, Edit, Event, Frames, Launch,
    Level, LiveNote, MELODIC_EFFECTS, Note, NoteNumber, NoteSource, Pitch, Sequencer, Song, TRACKS,
    TickIndex, TrackIndex,
};

use crate::clicks::SAMPLE_RATE;

pub(super) const TICK: usize = TICK_FRAMES as usize;
pub(super) const BLOCK: u32 = BLOCK_FRAMES as u32;

/// The numbers of the parameters.
pub(super) mod number {
    pub(in super::super) const FIRST_SHAPE: u8 = 0;
    pub(in super::super) const FIRST_WIDTH: u8 = 1;
    pub(in super::super) const SECOND_SHAPE: u8 = 2;
    pub(in super::super) const SECOND_WIDTH: u8 = 3;
    pub(in super::super) const INTERVAL: u8 = 4;
    pub(in super::super) const MIX: u8 = 5;
    pub(in super::super) const PITCH: u8 = 6;
    pub(in super::super) const FILTER: u8 = 7;
    pub(in super::super) const CUTOFF: u8 = 8;
    pub(in super::super) const RESONANCE: u8 = 9;
    pub(in super::super) const ATTACK: u8 = 10;
    pub(in super::super) const DECAY: u8 = 11;
    pub(in super::super) const SUSTAIN: u8 = 12;
    pub(in super::super) const RELEASE: u8 = 13;
    pub(in super::super) const VOICES: u8 = 14;
    pub(in super::super) const RETRIGGER: u8 = 15;
    pub(in super::super) const GLIDE_TIME: u8 = 16;
    pub(in super::super) const GLIDE_CURVE: u8 = 17;
    pub(in super::super) const GLIDE_WHEN: u8 = 18;
    pub(in super::super) const LEVEL: u8 = 19;
    pub(in super::super) const PAN: u8 = 20;
    pub(in super::super) const UNISON: u8 = 21;
    pub(in super::super) const DETUNE: u8 = 22;
    pub(in super::super) const SPREAD: u8 = 23;
}

/// Returns the setting of a share from 0 to 1.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the product lies between 0 and 32,768"
)]
pub(super) fn share(value: f64) -> Norm {
    Norm::new((value.clamp(0.0, 1.0) * 32_768.0).round() as u16).unwrap()
}

/// Returns the setting of a time up to `longest` seconds.
pub(super) fn seconds(value: f64, longest: f64) -> Norm {
    share((value / longest).sqrt())
}

pub(super) fn cutoff(hertz: f64) -> Norm {
    share((hertz / 20.0).log2() / 9.965_784)
}

/// Settings for one oscillator with an open filter, whose level follows the attack at once
/// and stays at 1.
pub(super) fn plain() -> Vec<(u8, Norm)> {
    vec![
        (number::MIX, Norm::ZERO),
        (number::CUTOFF, Norm::ONE),
        (number::ATTACK, Norm::ZERO),
        (number::SUSTAIN, Norm::ONE),
        (number::RELEASE, Norm::ZERO),
        (number::LEVEL, Norm::ONE),
    ]
}

/// A key that goes down or up at a frame of the song.
#[derive(Clone, Copy, Debug)]
pub(super) struct Press {
    pub(super) frame: u32,
    pub(super) key: u8,
    /// The number and the level of the note, or `None` when the key goes up.
    pub(super) note: Option<(u8, u8)>,
}

pub(super) fn down(frame: u32, key: u8, number: u8, level: u8) -> Press {
    let note = Some((number, level));
    Press { frame, key, note }
}

pub(super) fn up(frame: u32, key: u8) -> Press {
    let note = None;
    Press { frame, key, note }
}

/// A synthesizer that a real sequencer plays with live notes.
pub(super) struct Stage {
    pub(super) modulation: TrackModulation,
    pub(super) synthesizer: Synthesizer,
    pub(super) audio: [Vec<f32>; 2],
    pub(super) dropped: usize,
    patches: [Patch; TRACKS],
    song: Song,
    sequencer: Sequencer,
    output: BlockOutput,
    presses: Vec<Press>,
    frame: u32,
    /// The pan of each note that starts.
    pub(super) note_pan: Balance,
}

impl Stage {
    pub(super) fn new(settings: &[(u8, Norm)]) -> Self {
        let mut stage = Self {
            modulation: TrackModulation::new(),
            synthesizer: Synthesizer::new(&Patch::new()),
            audio: [Vec::new(), Vec::new()],
            dropped: 0,
            patches: [const { Patch::new() }; TRACKS],
            song: Song::new(),
            sequencer: Sequencer::new(),
            output: BlockOutput::new(),
            presses: Vec::new(),
            frame: 0,
            note_pan: Balance::CENTRE,
        };
        stage.apply(PatchChange::Module(
            Place::NoteEffects,
            Some(&MELODIC_EFFECTS),
        ));
        stage.apply(PatchChange::Module(Place::Instrument, Some(&SYNTHESIZER)));
        for (number, value) in settings {
            stage.set(*number, *value);
        }
        stage.synthesizer = Synthesizer::new(stage.modulation.patch());
        stage
    }

    /// Renders `presses` until `frames` have passed, and returns the left channel.
    pub(super) fn play(settings: &[(u8, Norm)], presses: &[Press], frames: u32) -> Vec<f32> {
        let mut stage = Self::new(settings);
        stage.press(presses);
        stage.run(frames);
        let [left, _] = stage.audio;
        left
    }

    pub(super) fn apply(&mut self, change: PatchChange) {
        self.modulation.apply(&change).unwrap();
        self.patches[0].apply(&change).unwrap();
    }

    pub(super) fn set(&mut self, number: u8, value: Norm) {
        let patch = self.modulation.patch();
        let parameter = patch.parameter(Place::Instrument, number).unwrap();
        self.apply(PatchChange::Base(parameter, value));
    }

    /// Lets the next block start the song with a clip that holds `note`.
    pub(super) fn start_clip_with(&mut self, note: Note) {
        let (track, clip) = (TrackIndex::new(0).unwrap(), ClipIndex::new(0).unwrap());
        let edit = Edit::Note(ClipId::new(track, clip), note);
        self.song.apply(&edit).unwrap();
        self.sequencer
            .command(Command::Launch(track, Launch::Start(clip)));
        self.sequencer.command(Command::Start);
    }

    pub(super) fn press(&mut self, presses: &[Press]) {
        self.presses.extend(presses);
    }

    /// Renders whole blocks until at least `frames` have passed since the start.
    pub(super) fn run(&mut self, frames: u32) {
        while self.frame < frames {
            self.block();
        }
    }

    fn block(&mut self) {
        let track = TrackIndex::new(0).unwrap();
        let end = self.frame + BLOCK;
        let count = self.presses.partition_point(|press| press.frame < end);
        for press in self.presses.drain(..count) {
            assert!(press.frame >= self.frame, "{press:?} is late");
            let arrival = Frames::new(press.frame.wrapping_sub(BLOCK));
            let source = NoteSource::Key(press.key);
            match press.note {
                Some((number, level)) => {
                    let pitch = Pitch::Note(NoteNumber::new(number).unwrap());
                    let note = LiveNote::new(source, pitch, Level::new(level).unwrap());
                    self.sequencer.note_on(track, note, arrival).unwrap();
                }
                None => self.sequencer.note_off(source, arrival).unwrap(),
            }
        }
        self.sequencer
            .next_block(&self.song, &self.patches, &mut self.output);
        for tick in TickIndex::all() {
            for event in self.output.events(track, tick) {
                match event {
                    Event::NoteStart(start) => {
                        let start = start.with_pan(self.note_pan);
                        let placement = self.synthesizer.note_on(start, &mut self.modulation);
                        self.dropped += usize::from(placement.has_lost_note());
                    }
                    Event::NoteEnd(end) => self.synthesizer.note_off(end, &mut self.modulation),
                    Event::Patch(change) => self.modulation.apply(&change).unwrap(),
                    Event::Jump(position) => self.modulation.set_position(position),
                    Event::ClipStart(start) => self.modulation.start_clip(start.origin()),
                    Event::Segment(lane, segment) => self.modulation.set_segment(lane, segment),
                }
            }
            self.modulation.tick(self.output.position(tick));
            let (mut left, mut right) = ([f32::NAN; TICK], [f32::NAN; TICK]);
            let context = TickContext::new(&self.modulation, &[], 0.0);
            let mut report = TrackReport::new();
            self.synthesizer
                .render(&context, &mut report, &mut left, &mut right);
            self.synthesizer.finish_tick(&mut self.modulation);
            self.audio[0].extend(left);
            self.audio[1].extend(right);
        }
        self.frame += BLOCK;
    }
}

pub(super) fn frames(seconds: f64) -> f64 {
    seconds * SAMPLE_RATE
}

pub(super) fn largest(samples: &[f32]) -> f32 {
    samples
        .iter()
        .fold(0.0, |peak, sample| peak.max(sample.abs()))
}
