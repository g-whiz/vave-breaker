use core::hint::black_box;

use vave_engine::{
    SYNTHESIZER,
    overload::{Cycles, Sharing, TrackLoad, TrackPlan, VoiceLoad, plan},
};
use vave_mod::{Norm, VOICES};

use super::{SetUp, State, create, play_chord, render_block, set_up};
use crate::{Event, Memory};

/// A chord whose voices cost the same in each block, because nothing moves.
const SET_UP: SetUp = SetUp {
    module: &SYNTHESIZER,
    modulators: &[],
    connections: 0,
    voice_parameters: &[],
    track_parameters: &[],
    settings: &[(2, Norm::ONE), (9, Norm::saturating(12_000))],
};

/// The blocks that begin with the end of voices, and the number of voices that stay.
const ENDINGS: [(u32, u8); 2] = [(2, 3), (4, 1)];

/// The last ring-down is over before the last block.
const BLOCKS: u32 = 16;

const VOICE: Cycles = Cycles::new(30_000);

/// Room for the ring-down and for the plan itself, which is less than a voice.
const ENDS: Cycles = Cycles::new(25_000);

/// Plays a chord of which a plan ends one voice, and then two at once while the first one
/// still rings down.
pub(super) fn run(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    let State {
        modulation,
        sequencer,
        synthesizer,
        block,
        ..
    } = memory.start().state;
    set_up(&SET_UP, modulation, sequencer);
    let synthesizer = create(synthesizer, modulation);
    play_chord(sequencer, 0, super::VOICES);
    for number in 0..BLOCKS {
        let ending = ENDINGS.iter().find(|(block, _)| *block == number);
        let plan =
            ending.map(|(_, staying)| ending_all_but(*staying, synthesizer.voice_loads(VOICE)));
        sequencer.next_block();
        render_block(synthesizer, &[], plan, block, modulation, sequencer, emit);
    }
}

/// Returns a plan without new notes that keeps this number of voices, each of which costs
/// [`VOICE`].
pub(super) fn ending_all_but(staying: u8, voices: [Option<VoiceLoad>; VOICES]) -> TrackPlan {
    let budget = Cycles::new(VOICE.number() * u32::from(staying)).plus(ENDS);
    let track = TrackLoad::new(Sharing::Voices(super::VOICES), Cycles::ZERO).with_voices(voices);
    let [plan] = plan(black_box(&[track]), budget).tracks();
    plan
}
