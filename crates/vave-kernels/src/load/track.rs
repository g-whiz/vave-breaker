use core::slice;

use vave_dsp::{
    StereoGain,
    compressor::Compressor,
    distortion::{Distortion, Drive},
    eq::Eq,
};
use vave_mod::{ParameterIndex, Place, SongPosition, TrackModulation, VoiceIndex};

use super::{
    BLOCKS_PER_START, Stage, TICK_FRAMES,
    busy::Reading,
    chain,
    kit::Kit,
    patch::{self, FULL, TICK_ADVANCE},
    voices::{Break, Fading, Mixed, Slice, Synth, Voice, VoiceValues},
};
use crate::BLOCK_FRAMES;

/// What a track plays.
#[derive(Clone, Copy, Debug)]
pub(super) enum Instrument {
    /// One voice of the sampler, which replaces one that still sounds.
    Breaks(Reading),
    /// 4 hits of the drum kit, of which this number replace others that still sound.
    Drums(usize),
    /// 4 voices of a synthesizer.
    Synthesizer,
}

/// One track of the load: its modulation, its voices, its inserts, and its
/// channel.
///
/// Nothing in it refers to another track.
#[derive(Clone, Debug)]
pub struct Track {
    pub(super) modulation: TrackModulation,
    pub(super) position: SongPosition,
    voices: Option<Voices>,
    sound: Option<Sound>,
    blocks: u8,
    left: [f32; BLOCK_FRAMES],
    right: [f32; BLOCK_FRAMES],
}

#[derive(Clone, Debug)]
struct Sound {
    /// Memory for the samples of one voice.
    samples: Slice,
    of_voice: [Option<ParameterIndex>; 7],
    of_track: [Option<ParameterIndex>; 13],
    distortion: Distortion,
    compressor: Compressor,
    eq: Eq,
    gain: StereoGain,
}

#[expect(
    clippy::large_enum_variant,
    reason = "every track has the memory for the largest instrument, and there is no heap"
)]
#[derive(Clone, Debug)]
enum Voices {
    Breaks {
        slice: Mixed<Break>,
        replaced: Option<Fading<Break>>,
    },
    Drums(Kit),
    Synthesizer([Mixed<Synth>; 4]),
}

impl Track {
    pub(super) const fn new() -> Self {
        Self {
            modulation: TrackModulation::new(),
            position: SongPosition::START,
            voices: None,
            sound: None,
            blocks: 0,
            left: [0.0; BLOCK_FRAMES],
            right: [0.0; BLOCK_FRAMES],
        }
    }

    pub(super) fn start(&mut self, instrument: Instrument, number: u8) {
        self.start_modulation(number);
        patch::set_up(&mut self.modulation, FULL);
        self.blocks = 0;
        self.sound = Some(Sound::new(&self.modulation));
        self.voices = Some(Voices::new(instrument));
    }

    /// Empties the modulation of the track, whose seed depends on `number`.
    pub(super) fn start_modulation(&mut self, number: u8) {
        const EMPTY: TrackModulation = TrackModulation::new();
        self.modulation = EMPTY;
        self.position = SongPosition::START;
        patch::set_seed(&mut self.modulation, number);
    }

    /// Renders the next block and calls `observe` after each stage of each control
    /// tick.
    ///
    /// The function is for the audio path, whose limit it measures.
    pub fn render(&mut self, observe: &mut dyn FnMut(Stage)) {
        let (Some(voices), Some(sound)) = (&mut self.voices, &mut self.sound) else {
            return;
        };
        let starts = self.blocks == 0;
        self.blocks = (self.blocks + 1) % BLOCKS_PER_START;
        let (left, _) = self.left.as_chunks_mut::<TICK_FRAMES>();
        let (right, _) = self.right.as_chunks_mut::<TICK_FRAMES>();
        for (tick, (left, right)) in left.iter_mut().zip(right).enumerate() {
            if starts && tick == 0 {
                patch::start_notes(&mut self.modulation, voices.count(), self.position);
                voices.start();
            }
            self.position = self.position.advanced(TICK_ADVANCE);
            self.modulation.tick(self.position);
            observe(Stage::Modulation);
            sound.render(voices, &self.modulation, left, right, observe);
        }
    }

    /// Returns both channels of the last block.
    #[must_use]
    pub const fn output(&self) -> (&[f32; BLOCK_FRAMES], &[f32; BLOCK_FRAMES]) {
        (&self.left, &self.right)
    }
}

impl Sound {
    fn new(modulation: &TrackModulation) -> Self {
        let find = |number| modulation.patch().parameter(Place::Instrument, number);
        Self {
            samples: [0.0; TICK_FRAMES],
            of_voice: [64, 68, 72, 65, 69, 73, 66].map(find),
            of_track: [0, 4, 8, 12, 1, 5, 9, 13, 2, 6, 10, 14, 3].map(find),
            distortion: Distortion::new(Drive::MIN),
            compressor: chain::compressor(0.0, 1.0),
            eq: chain::equalizer([1000.0; 4], [0.0; 4]),
            gain: StereoGain::new(0.0, 0.0),
        }
    }

    /// Renders one control tick over `left` and `right`.
    fn render(
        &mut self,
        voices: &mut Voices,
        modulation: &TrackModulation,
        left: &mut Slice,
        right: &mut Slice,
        observe: &mut dyn FnMut(Stage),
    ) {
        let numbers = &self.of_voice;
        let values = |voice| voice_values(modulation, numbers, voice);
        observe(match voices {
            Voices::Breaks { slice, replaced } => {
                let samples = &mut self.samples;
                mix_voices(slice::from_mut(slice), values, samples, left, right);
                if let Some(voice) = replaced {
                    voice.add_to(samples, left, right);
                    if voice.is_over() {
                        *replaced = None;
                    }
                }
                Stage::Sampler
            }
            Voices::Drums(kit) => {
                kit.render(values, left, right);
                Stage::Drums
            }
            Voices::Synthesizer(voices) => {
                mix_voices(voices, values, &mut self.samples, left, right);
                Stage::Synthesizer
            }
        });

        let value = |place: usize| {
            self.of_track[place].map_or(0.0, |parameter| modulation.track_value(parameter))
        };
        let drive = Drive::new(18.0 + 18.0 * value(4)).unwrap_or(Drive::MIN);
        self.distortion.set(drive);
        self.distortion.process(left, right);
        observe(Stage::Distortion);

        let (threshold, ratio) = (-30.0 + 30.0 * value(5), 4.0 + 3.0 * value(6));
        chain::set_compressor(&mut self.compressor, threshold, ratio);
        self.compressor.process(left, right);
        observe(Stage::Compressor);

        let frequencies = [value(0), value(1), value(2), value(3)];
        let gains = [
            12.0 * value(5),
            12.0 * value(6),
            12.0 * value(8) - 6.0,
            12.0 * value(9) - 6.0,
        ];
        chain::set_equalizer(&mut self.eq, frequencies, gains);
        self.eq.process(left, right);
        observe(Stage::Eq);

        let (level, pan) = (value(10), value(7));
        let level = 0.5 * level;
        self.gain.set(level * (1.0 - pan), level * (1.0 + pan));
        self.gain.process(left, right);
        observe(Stage::Channel);
    }
}

impl Voices {
    fn new(instrument: Instrument) -> Self {
        match instrument {
            Instrument::Breaks(reading) => Self::Breaks {
                slice: Mixed::new(Break::new(reading)),
                replaced: None,
            },
            Instrument::Drums(replacing) => Self::Drums(Kit::new(replacing)),
            Instrument::Synthesizer => {
                Self::Synthesizer([(); 4].map(|()| Mixed::new(Synth::new())))
            }
        }
    }

    const fn count(&self) -> usize {
        match self {
            Self::Breaks { .. } => 1,
            Self::Drums(kit) => kit.count(),
            Self::Synthesizer(voices) => voices.len(),
        }
    }

    fn start(&mut self) {
        match self {
            Self::Breaks { slice, replaced } => {
                *replaced = Some(slice.fading());
                slice.start();
            }
            Self::Drums(kit) => kit.start(),
            Self::Synthesizer(voices) => voices.iter_mut().for_each(Mixed::start),
        }
    }
}

/// Writes the sum of `voices` over both channels. What `samples` holds has no effect.
fn mix_voices<V: Voice>(
    voices: &mut [Mixed<V>],
    values: impl Fn(VoiceIndex) -> VoiceValues,
    samples: &mut Slice,
    left: &mut Slice,
    right: &mut Slice,
) {
    for (voice, index) in voices.iter_mut().zip(VoiceIndex::all()) {
        let gain = voice.render(&values(index), samples);
        if index.number() == 0 {
            gain.render(samples, left, right);
        } else {
            gain.add(samples, left, right);
        }
    }
}

fn voice_values(
    modulation: &TrackModulation,
    parameters: &[Option<ParameterIndex>; 7],
    voice: VoiceIndex,
) -> VoiceValues {
    let value = |parameter: &Option<ParameterIndex>| match parameter {
        Some(parameter) => modulation.voice_value(*parameter, voice),
        None => 0.0,
    };
    let [cutoff, first, second, width, resonance, pan, level] = parameters;
    VoiceValues {
        frequencies: [value(cutoff), value(first), value(second)],
        positions: [value(width), value(resonance), value(pan)],
        level: value(level),
    }
}
