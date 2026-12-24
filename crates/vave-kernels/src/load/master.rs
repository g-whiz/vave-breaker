use core::array;

use vave_dsp::{
    compressor::Compressor,
    delay::{Delay, Feedback, Time},
    eq::Eq,
    reverb::{Decay, Reverb},
};

use super::{DELAY_SAMPLES, Stage, TRACKS, Track, chain};
use crate::{BLOCK_FRAMES, LINE_SAMPLES};

/// The memory of the shared delay and of the shared reverb.
///
/// It holds only zeros before the first block.
#[derive(Debug)]
pub struct Lines<'a> {
    delay: &'a mut [i16; DELAY_SAMPLES],
    pub(super) reverb: &'a mut [i16; LINE_SAMPLES],
}

impl<'a> Lines<'a> {
    /// Creates the pair from the memory of each effect.
    pub const fn new(
        delay: &'a mut [i16; DELAY_SAMPLES],
        reverb: &'a mut [i16; LINE_SAMPLES],
    ) -> Self {
        Self { delay, reverb }
    }
}

/// The effects that all tracks share, and the master chain.
#[derive(Clone, Debug)]
pub struct Master {
    effects: Option<Effects>,
    delay: [[f32; BLOCK_FRAMES]; 2],
    reverb: [[f32; BLOCK_FRAMES]; 2],
}

#[derive(Clone, Debug)]
struct Effects {
    delay: Delay,
    reverb: Reverb,
    eq: Eq,
    compressor: Compressor,
    limiter: Compressor,
}

impl Master {
    pub(super) const fn new() -> Self {
        Self {
            effects: None,
            delay: [[0.0; BLOCK_FRAMES]; 2],
            reverb: [[0.0; BLOCK_FRAMES]; 2],
        }
    }

    pub(super) fn start(&mut self) {
        let time = Time::new(1000.5).unwrap_or(Time::MIN);
        let feedback = Feedback::new(0.5).unwrap_or(Feedback::MIN);
        self.effects = Some(Effects {
            delay: Delay::new(time, feedback),
            reverb: Reverb::new(Decay::new(2.0).unwrap_or(Decay::MIN)),
            eq: chain::equalizer([120.0, 500.0, 2500.0, 8000.0], [3.0, -3.0, 2.0, 1.5]),
            compressor: chain::compressor(-18.0, 2.0),
            limiter: chain::compressor(-3.0, 20.0),
        });
    }

    /// Writes the mix of both groups of `tracks` over `left` and `right`, and calls
    /// `observe` after each stage.
    ///
    /// Each track has rendered its block before. The function is for the audio
    /// path, whose limit it measures.
    pub fn mix(
        &mut self,
        tracks: [&[Track]; 2],
        lines: &mut Lines<'_>,
        left: &mut [f32; BLOCK_FRAMES],
        right: &mut [f32; BLOCK_FRAMES],
        observe: &mut dyn FnMut(Stage),
    ) {
        const DELAY_SEND: f32 = 0.3;
        const REVERB_SEND: f32 = 0.2;
        const SILENCE: &[f32; BLOCK_FRAMES] = &[0.0; BLOCK_FRAMES];
        let mut outputs = tracks.into_iter().flatten().map(Track::output);
        let outputs: [_; TRACKS] = array::from_fn(|_| outputs.next().unwrap_or((SILENCE, SILENCE)));
        let sends = [(); TRACKS].map(|()| [DELAY_SEND, REVERB_SEND]);
        let [delay_left, delay_right] = &mut self.delay;
        let [reverb_left, reverb_right] = &mut self.reverb;
        sum(
            outputs.map(|(track, _)| track),
            &sends,
            left,
            delay_left,
            reverb_left,
        );
        sum(
            outputs.map(|(_, track)| track),
            &sends,
            right,
            delay_right,
            reverb_right,
        );
        observe(Stage::Mix);

        let Some(effects) = &mut self.effects else {
            return;
        };
        let [delay_left, delay_right] = &mut self.delay;
        effects.delay.process(delay_left, delay_right, lines.delay);
        observe(Stage::Delay);

        let [reverb_left, reverb_right] = &mut self.reverb;
        effects
            .reverb
            .process(reverb_left, reverb_right, lines.reverb);
        add(left, delay_left, reverb_left);
        add(right, delay_right, reverb_right);
        observe(Stage::Reverb);

        effects.eq.process(left, right);
        observe(Stage::MasterEq);
        effects.compressor.process(left, right);
        observe(Stage::MasterCompressor);
        effects.limiter.process(left, right);
        observe(Stage::Limiter);
    }
}

type Block = [f32; BLOCK_FRAMES];

/// Writes the sum of one channel of all `tracks` over `dry`, and with the `sends` of
/// each track over `delay` and `reverb`.
fn sum(
    tracks: [&Block; TRACKS],
    sends: &[[f32; 2]; TRACKS],
    dry: &mut Block,
    delay: &mut Block,
    reverb: &mut Block,
) {
    let [first, second, third, fourth] = tracks;
    let [first_sends, second_sends, third_sends, fourth_sends] = sends;
    let outputs = dry.iter_mut().zip(delay).zip(reverb);
    let inputs = first.iter().zip(second).zip(third).zip(fourth);
    for (((dry, delay), reverb), (((first, second), third), fourth)) in outputs.zip(inputs) {
        *dry = first + second + third + fourth;
        *delay = first_sends[0] * first
            + second_sends[0] * second
            + third_sends[0] * third
            + fourth_sends[0] * fourth;
        *reverb = first_sends[1] * first
            + second_sends[1] * second
            + third_sends[1] * third
            + fourth_sends[1] * fourth;
    }
}

/// Adds the output of both effects to `sums`.
fn add(sums: &mut Block, delay: &Block, reverb: &Block) {
    for ((sum, delay), reverb) in sums.iter_mut().zip(delay).zip(reverb) {
        *sum = *sum + delay + reverb;
    }
}
