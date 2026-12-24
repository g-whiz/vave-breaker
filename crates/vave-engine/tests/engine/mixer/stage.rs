use vave_dsp::reverb::Reverb;
use vave_engine::{
    StereoBlock, TrackAudio,
    mixer::{DELAY_SAMPLES, Lines, Mixer, MixerChange, Performance},
};
use vave_mod::{Norm, Patch};
use vave_seq::{BlockOutput, Command, Sequencer, Song, TRACKS, Tempo, TrackIndex};

pub(super) const BLOCK: usize = vave_seq::BLOCK_FRAMES as usize;

pub(super) fn track(number: u8) -> TrackIndex {
    TrackIndex::new(number).unwrap()
}

/// Returns a block whose samples and sends come from functions of the frame. Its right
/// channel is half as loud as the left one.
pub(super) fn audio(sample: impl Fn(usize) -> f32, sends: [f32; 2]) -> TrackAudio {
    let mut audio = TrackAudio::SILENT;
    let mut frame = 0;
    for (_, mut tick) in audio.ticks_mut() {
        tick.set_sends(sends);
        let [left, right] = tick.channels();
        for (left, right) in left.iter_mut().zip(right) {
            *left = sample(frame);
            *right = 0.5 * *left;
            frame += 1;
        }
    }
    audio
}

/// A mixer with a sequencer that gives the tempo, and what they have rendered.
pub(super) struct Stage {
    pub(super) mixer: Mixer,
    pub(super) performance: Performance,
    pub(super) sequencer: Sequencer,
    song: Box<Song>,
    events: Box<BlockOutput>,
    delay: Box<[i16; DELAY_SAMPLES]>,
    reverb: Box<[i16; Reverb::LINE_SAMPLES]>,
    output: StereoBlock,
}

impl Stage {
    pub(super) fn new() -> Self {
        Self {
            mixer: Mixer::new(),
            performance: Performance::NONE,
            sequencer: Sequencer::new(),
            song: Box::new(Song::new()),
            events: Box::new(BlockOutput::new()),
            delay: vec![0; DELAY_SAMPLES].try_into().unwrap(),
            reverb: vec![0; Reverb::LINE_SAMPLES].try_into().unwrap(),
            output: StereoBlock::SILENT,
        }
    }

    pub(super) fn set(&mut self, number: u8, value: Norm) {
        self.mixer.apply(MixerChange::new(number, value)).unwrap();
    }

    pub(super) fn set_tempo(&mut self, beats_per_minute: u16) {
        let tempo = Tempo::new(100 * beats_per_minute).unwrap();
        self.sequencer.command(Command::Tempo(tempo));
    }

    pub(super) fn render(&mut self, tracks: [&TrackAudio; TRACKS]) -> &StereoBlock {
        let patches = [const { Patch::new() }; TRACKS];
        self.sequencer
            .next_block(&self.song, &patches, &mut self.events);
        let mut lines = Lines::new(&mut self.delay, &mut self.reverb);
        self.mixer.mix(
            tracks,
            &self.performance,
            &self.events,
            &mut lines,
            &mut self.output,
        );
        &self.output
    }

    /// Renders until the output has risen to its full level.
    pub(super) fn warm_up(&mut self) {
        for _ in 0..32 {
            self.render([&TrackAudio::SILENT; TRACKS]);
        }
    }
}
