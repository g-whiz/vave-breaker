use core::hint::black_box;

use vave_engine::{
    CHANNEL, StereoBlock, TrackAudio, TrackReport,
    channel::Channel,
    mixer::{Mixer, MixerChange, Performance},
};
use vave_mod::{
    Amount, Connection, ConnectionIndex, Modulator, ModulatorKind, Norm, PatchChange, Place, Scope,
    SlotIndex, Source, TrackModulation,
};
use vave_seq::{TRACKS, TrackIndex};

use super::BLOCKS;
use crate::{Digest, Event, Memory, bits, load::Stage, memory::Lent, random::Random, sequencer};

/// The mixer with what goes into it and out of it, and what moves it.
#[derive(Clone, Debug)]
pub(crate) struct State {
    modulation: TrackModulation,
    sequencer: sequencer::State,
    mixer: Mixer,
    channels: [Option<Channel>; TRACKS],
    tracks: [TrackAudio; TRACKS],
    output: StereoBlock,
}

impl State {
    pub(crate) const fn new() -> Self {
        Self {
            modulation: TrackModulation::new(),
            sequencer: sequencer::State::new(),
            mixer: Mixer::new(),
            channels: [const { None }; TRACKS],
            tracks: [const { TrackAudio::SILENT }; TRACKS],
            output: StereoBlock::SILENT,
        }
    }
}

/// Mixes four tracks of noise. Their levels, pans, and sends move in each tick. Single mutes,
/// solos, and throws come first. In two blocks after them, all of these gains and all
/// parameters move at once, which is the most work that the mixer can have. The delay starts at
/// its shortest time, so that its repeats are among the results.
pub(super) fn run(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    let mut lent: Lent<'_, State> = memory.start();
    let state = &mut *lent.state;
    set_up(&mut state.modulation);
    for channel in &mut state.channels {
        *channel = Some(Channel::new(state.modulation.patch()));
    }
    let mut random = Random::new();
    let mut performance = Performance::NONE;
    change(&mut state.mixer, 0, Norm::ZERO);
    change(&mut state.mixer, 1, Norm::ZERO);
    for number in 0..BLOCKS {
        perform(&mut lent.state.mixer, &mut performance, number);
        lent.state.sequencer.next_block();
        fill(&mut lent.state.tracks, &mut random);
        render_block(&mut lent, &performance, emit);
    }
}

fn set_up(modulation: &mut TrackModulation) {
    let mut apply = |change| {
        let result = modulation.apply(&change);
        debug_assert!(result.is_ok(), "{change:?} gave {result:?}");
    };
    apply(PatchChange::Module(Place::Channel, Some(&CHANNEL)));
    let lfo = Modulator::new(ModulatorKind::Lfo, Scope::Track);
    let slot = SlotIndex::all().next();
    if let Some(slot) = slot {
        apply(PatchChange::Slot(slot, Some(lfo)));
    }
    for (place, number) in ConnectionIndex::all().zip(4..8) {
        if let Some(target) = modulation.patch().parameter(Place::Channel, number)
            && let (Some(slot), Ok(amount)) = (slot, Amount::new(black_box(1500)))
        {
            let connection = Connection::new(Source::Slot(slot), target, amount);
            let changes = [
                PatchChange::Base(target, Norm::saturating(30_000)),
                PatchChange::Connection(place, Some(connection)),
            ];
            for change in changes {
                let result = modulation.apply(&change);
                debug_assert!(result.is_ok(), "{change:?} gave {result:?}");
            }
        }
    }
}

fn change(mixer: &mut Mixer, number: u8, value: Norm) {
    let result = mixer.apply(MixerChange::new(number, black_box(value)));
    debug_assert!(result.is_ok(), "{number} gave {result:?}");
}

/// Does what a performer would do before the block `number`, which takes up to two blocks to
/// be heard.
fn perform(mixer: &mut Mixer, performance: &mut Performance, number: u32) {
    let mut tracks = TrackIndex::all();
    let (Some(first), Some(second)) = (tracks.next(), tracks.next()) else {
        return;
    };
    match number {
        1 => {
            change(mixer, 8, Norm::ONE);
            *performance = performance.with_delay_throw(second, true);
        }
        2 => *performance = performance.with_reverb_throw(second, true),
        3 => {
            change(mixer, 8, Norm::ZERO);
            *performance = Performance::NONE.with_solo(first, true);
        }
        5 => {
            change(mixer, 8, Norm::ONE);
            *performance = Performance::NONE;
            for track in TrackIndex::all() {
                *performance = performance
                    .with_delay_throw(track, true)
                    .with_reverb_throw(track, true);
            }
            for number in 0..7 {
                change(mixer, number, Norm::HALF);
            }
        }
        6 => {
            for number in 0..7 {
                change(mixer, number, Norm::ONE);
            }
        }
        _ => {}
    }
}

#[inline(never)]
fn fill(tracks: &mut [TrackAudio; TRACKS], random: &mut Random) {
    for track in tracks {
        for (_, mut tick) in track.ticks_mut() {
            for sample in tick.channels().into_iter().flatten() {
                *sample = random.sample();
            }
        }
    }
}

#[inline(never)]
fn render_block(
    lent: &mut Lent<'_, State>,
    performance: &Performance,
    emit: &mut dyn FnMut(Event),
) {
    let State {
        modulation,
        sequencer,
        mixer,
        channels,
        tracks,
        output,
    } = &mut *lent.state;
    let events = &sequencer.output;
    emit(Event::BlockStart);
    let mut report = TrackReport::new();
    for (channel, track) in channels.iter_mut().zip(&mut *tracks) {
        for (index, mut tick) in track.ticks_mut() {
            modulation.tick(events.position(index));
            emit(Event::StageEnd(Stage::Modulation));
            if let Some(channel) = channel {
                channel.process(modulation, &mut tick);
            }
            emit(Event::StageEnd(Stage::Channel));
        }
        let _is_sound = track.finish(&mut report);
        emit(Event::StageEnd(Stage::Channel));
    }
    let (sum, delay, reverb, master) = mixer.split();
    sum.run(tracks.each_ref(), performance);
    emit(Event::StageEnd(Stage::Mix));
    delay.run(sum.delay(), events, lent.delay);
    emit(Event::StageEnd(Stage::Delay));
    reverb.run(sum.reverb(), lent.line);
    emit(Event::StageEnd(Stage::Reverb));
    master.run(sum.dry(), delay.output(), reverb.output(), output);
    emit(Event::StageEnd(Stage::Limiter));
    let mut digest = Digest::new();
    for sample in output.left().iter().chain(output.right()) {
        digest.add(bits(*sample));
    }
    for peak in report.peaks() {
        digest.add(bits(peak));
    }
    emit(Event::Result(digest.value()));
}
