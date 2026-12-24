use vave_dsp::{SAMPLE_RATE, decoder::Speed, three_bit::Decoder};
use vave_engine::{
    Fault, Recording, SAMPLER, SampleFormat, TrackReport,
    chops::{Chop, Chops},
    context::TickContext,
    sampler::Sampler,
    voices::{Placement, Previous},
};
use vave_mod::{Norm, Patch, PatchChange, Place, TICK_FRAMES, TrackModulation};
use vave_seq::{
    BLOCK_FRAMES, BlockOutput, Event, FineOffset, Frame, Frames, Key, Level, LiveNote, NoteId,
    NoteNumber, NoteSource, NoteStart, Pitch, Sequencer, Song, TRACKS, TickIndex, TrackIndex,
    Tuning,
};

use crate::random::Random;

pub(super) const TICK: usize = TICK_FRAMES as usize;
const BLOCK: u32 = BLOCK_FRAMES as u32;

/// The gain of a chop in the middle, on each side.
pub(super) const MIDDLE: f32 = core::f32::consts::FRAC_1_SQRT_2;

/// The numbers of the parameters.
pub(super) mod number {
    pub(in super::super) const SPEED: u8 = 0;
    pub(in super::super) const PITCH: u8 = 1;
    pub(in super::super) const ATTACK: u8 = 2;
    pub(in super::super) const RELEASE: u8 = 3;
    pub(in super::super) const LEVEL: u8 = 4;
    pub(in super::super) const PAN: u8 = 5;
}

/// The settings for the shortest attack and release.
pub(super) const PLAIN: [(u8, Norm); 2] =
    [(number::ATTACK, Norm::ZERO), (number::RELEASE, Norm::ZERO)];

pub(super) fn chop(recording: u8, start: u32, end: u32) -> Chop {
    Chop::new(recording, start, end).unwrap()
}

/// Returns the first 16 of `count` equal parts of the first recording.
pub(super) fn parts(samples: u32, count: u32) -> Vec<Chop> {
    (0..count.min(16))
        .map(|number| chop(0, samples * number / count, samples * (number + 1) / count))
        .collect()
}

/// Returns blocks of 3-bit samples that sound like noise.
pub(super) fn noise(blocks: usize) -> Vec<u8> {
    let mut random = Random::new(11);
    let mut data = vec![0; 192 * blocks];
    data.fill_with(|| random.byte_below(256));
    for block in data.as_chunks_mut::<192>().0 {
        block[2] = random.byte_below(80);
    }
    data
}

/// Returns a recording at the sample rate of the output, whose samples therefore play one
/// by one.
pub(super) fn recording(data: &[u8], samples: u32, bars: u8) -> Recording<'_> {
    Recording::new(SampleFormat::ThreeBit, data, SAMPLE_RATE, samples, bars).unwrap()
}

/// Returns the samples of `recording` from `first` on, at their original speed.
pub(super) fn reference(recording: &Recording<'_>, first: u32, frames: usize) -> Vec<f32> {
    let mut decoder = Decoder::new(Speed::new(1.0).unwrap());
    decoder.start_at(first);
    let mut output = vec![0.0; frames];
    recording
        .render_three_bit(&mut decoder, &mut output)
        .unwrap();
    output
}

/// A key that goes down or up at a frame of the song.
#[derive(Clone, Copy, Debug)]
pub(super) struct Press {
    pub(super) frame: u32,
    pub(super) key: u8,
    /// The number and the level of the note, or `None` when the key goes up.
    pub(super) note: Option<(u8, u8)>,
}

/// Returns the press of the key that has the number of its note.
pub(super) fn down(frame: u32, number: u8) -> Press {
    let note = Some((number, 128));
    Press {
        frame,
        key: number,
        note,
    }
}

pub(super) fn up(frame: u32, key: u8) -> Press {
    let note = None;
    Press { frame, key, note }
}

/// A sampler that a real sequencer plays with live notes.
pub(super) struct Stage<'a> {
    pub(super) modulation: TrackModulation,
    pub(super) recordings: Vec<Recording<'a>>,
    pub(super) quarter_notes_per_frame: f32,
    pub(super) audio: [Vec<f32>; 2],
    pub(super) dropped: usize,
    pub(super) report: TrackReport,
    /// Returns the pitch in semitones for a frame, if it moves.
    pub(super) pitch: Option<Box<dyn Fn(u32) -> f32>>,
    /// Changes each note before the sampler gets it.
    pub(super) change: fn(NoteStart) -> NoteStart,
    /// Whether all recordings disappear between the start of a note and its tick.
    pub(super) loses_recordings: bool,
    pub(super) sampler: Sampler,
    patches: [Patch; TRACKS],
    song: Song,
    sequencer: Sequencer,
    output: BlockOutput,
    presses: Vec<Press>,
    frame: u32,
}

impl<'a> Stage<'a> {
    pub(super) fn new(
        recordings: &[Recording<'a>],
        chops: &[Chop],
        settings: &[(u8, Norm)],
    ) -> Self {
        let mut stage = Self {
            modulation: TrackModulation::new(),
            recordings: recordings.to_vec(),
            quarter_notes_per_frame: 0.0,
            audio: [Vec::new(), Vec::new()],
            dropped: 0,
            report: TrackReport::new(),
            pitch: None,
            change: |note| note,
            loses_recordings: false,
            sampler: Sampler::new(&Patch::new()),
            patches: [const { Patch::new() }; TRACKS],
            song: Song::new(),
            sequencer: Sequencer::new(),
            output: BlockOutput::new(),
            presses: Vec::new(),
            frame: 0,
        };
        stage.apply(PatchChange::Module(Place::Instrument, Some(&SAMPLER)));
        for (number, value) in settings {
            stage.set(*number, *value);
        }
        stage.sampler = Sampler::new(stage.modulation.patch());
        for (number, chop) in (0..).zip(chops) {
            stage.sampler.chops_mut().set(number, Some(*chop)).unwrap();
        }
        stage
    }

    /// Renders `presses` until `frames` have passed, and returns the left channel.
    pub(super) fn play(
        recordings: &[Recording<'a>],
        chops: &[Chop],
        settings: &[(u8, Norm)],
        presses: &[Press],
        frames: u32,
    ) -> Vec<f32> {
        let mut stage = Self::new(recordings, chops, settings);
        stage.press(presses);
        stage.run(frames);
        assert_eq!(stage.dropped, 0);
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

    pub(super) fn press(&mut self, presses: &[Press]) {
        self.presses.extend(presses);
    }

    /// Renders whole blocks until at least `frames` have passed since the start.
    pub(super) fn run(&mut self, frames: u32) {
        while self.frame < frames {
            self.block();
        }
    }

    /// Returns whether the voice is free, which a note shows that starts on a copy.
    pub(super) fn is_idle(&self) -> bool {
        let data = [0; 192];
        let (mut sampler, mut modulation) = (self.sampler.clone(), self.modulation.clone());
        *sampler.chops_mut() = Chops::new();
        let chops = sampler.chops_mut();
        chops.set(0, Some(chop(0, 0, 505))).unwrap();
        let number = NoteNumber::new(0).unwrap();
        let tuned = Tuning::EQUAL.pitch(number, FineOffset::ZERO, Key::C);
        let frame = Frame::new(0).unwrap();
        let note = NoteStart::new(frame, NoteId::new(0), number, tuned, 0);
        let placement = sampler.note_on(note, &[recording(&data, 505, 1)], &mut modulation);
        let previous = Previous::Nothing;
        matches!(placement, Placement::Started { previous: found, .. } if found == previous)
    }

    pub(super) fn silent_recordings(&self) -> u32 {
        self.report.count(Fault::SilentRecording)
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
                        let start = (self.change)(start);
                        let placement =
                            self.sampler
                                .note_on(start, &self.recordings, &mut self.modulation);
                        if self.loses_recordings {
                            self.recordings.clear();
                        }
                        self.dropped += usize::from(placement.has_lost_note());
                    }
                    Event::NoteEnd(end) => self.sampler.note_off(end, &mut self.modulation),
                    Event::Patch(change) => self.modulation.apply(&change).unwrap(),
                    Event::Jump(position) => self.modulation.set_position(position),
                    Event::ClipStart(start) => self.modulation.start_clip(start.origin()),
                    Event::Segment(lane, segment) => self.modulation.set_segment(lane, segment),
                }
            }
            if let Some(pitch) = &self.pitch {
                let frame = u32::try_from(self.audio[0].len()).unwrap();
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "a pitch from -32 to 32 semitones gives a step of a norm"
                )]
                let steps = ((pitch(frame) + 32.0) * 512.0) as u16;
                self.set(number::PITCH, Norm::new(steps).unwrap());
            }
            self.modulation.tick(self.output.position(tick));
            let (mut left, mut right) = ([f32::NAN; TICK], [f32::NAN; TICK]);
            let context = TickContext::new(
                &self.modulation,
                &self.recordings,
                self.quarter_notes_per_frame,
            );
            self.sampler
                .render(&context, &mut self.report, &mut left, &mut right);
            self.sampler.finish_tick(&mut self.modulation);
            self.audio[0].extend(left);
            self.audio[1].extend(right);
        }
        self.frame += BLOCK;
    }
}

/// Asserts that `output` holds `expected` in the middle of the stereo field.
#[track_caller]
pub(super) fn assert_plays(output: &[f32], expected: &[f32]) {
    assert!(expected.iter().any(|sample| sample.abs() > 0.01));
    for (frame, (output, expected)) in output.iter().zip(expected).enumerate() {
        assert!(
            (output - MIDDLE * expected).abs() < 1e-6,
            "{frame}: {output} is not {expected}"
        );
    }
}
