use core::{hint::black_box, iter};

use vave_engine::{
    COMPRESSOR, DISTORTION, EQ, FILTER, GATE, RING_MODULATOR, TrackReport, context::TickContext,
    slot::InsertSlot,
};
use vave_mod::{
    Access, Amount, Connection, ConnectionIndex, Descriptor, INSERTS, InsertIndex, Modulator,
    ModulatorKind, ModuleDescriptor, Norm, PatchChange, Place, Scope, SlotIndex, SongPosition,
    Source, TrackModulation,
};
use vave_seq::TickIndex;

use super::{BLOCK, TICK};
use crate::{Digest, Event, Memory, bits, load::Stage, random::Random};

const BLOCKS: usize = 24;

/// The blocks at which every slot changes its module at once, and to which one.
const CHANGES: [(usize, [Option<&ModuleDescriptor>; INSERTS]); 6] = [
    (0, [Some(&DISTORTION), Some(&FILTER), Some(&DISTORTION)]),
    (4, [Some(&FILTER), Some(&DISTORTION), Some(&FILTER)]),
    (8, [Some(&DISTORTION); INSERTS]),
    (12, [Some(&EQ), Some(&COMPRESSOR), Some(&GATE)]),
    (16, [Some(&RING_MODULATOR), Some(&EQ), Some(&COMPRESSOR)]),
    (20, [None; INSERTS]),
];

/// Three slots, the modulation of their track, and the block that they change, which are too
/// large for the stack.
#[derive(Clone, Debug)]
pub(crate) struct State {
    modulation: TrackModulation,
    slots: [Option<InsertSlot>; INSERTS],
    left: [f32; BLOCK],
    right: [f32; BLOCK],
}

impl State {
    pub(crate) const fn new() -> Self {
        Self {
            modulation: TrackModulation::new(),
            slots: [const { None }; INSERTS],
            left: [0.0; BLOCK],
            right: [0.0; BLOCK],
        }
    }
}

pub(super) fn run(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    let state: &mut State = memory.start().state;
    for (slot, index) in state.slots.iter_mut().zip(InsertIndex::all()) {
        *slot = Some(InsertSlot::new(index));
    }
    let lfo = Modulator::new(ModulatorKind::Lfo, Scope::Track);
    for slot in SlotIndex::all() {
        change(&mut state.modulation, &PatchChange::Slot(slot, Some(lfo)));
    }
    let mut random = Random::new();
    for block in 0..BLOCKS {
        for (start, modules) in &CHANGES {
            if *start == block {
                load(&mut state.modulation, *modules);
            }
        }
        for (left, right) in state.left.iter_mut().zip(&mut state.right) {
            (*left, *right) = (random.sample(), random.sample());
        }
        process(state, emit);
    }
}

fn change(modulation: &mut TrackModulation, change: &PatchChange) {
    let result = modulation.apply(black_box(change));
    debug_assert!(result.is_ok(), "{change:?} gave {result:?}");
}

/// Gives the slots their modules and moves every parameter that a modulator can move.
#[inline(never)]
fn load(modulation: &mut TrackModulation, modules: [Option<&'static ModuleDescriptor>; INSERTS]) {
    for index in ConnectionIndex::all() {
        change(modulation, &PatchChange::Connection(index, None));
    }
    let mut connections = ConnectionIndex::all();
    for (index, module) in InsertIndex::all().zip(modules) {
        let place = Place::Insert(index);
        change(modulation, &PatchChange::Module(place, module));
        let slots = iter::repeat_with(SlotIndex::all).flatten();
        for (number, slot) in (1..=10).zip(slots) {
            let Some(target) = modulation.patch().parameter(place, number) else {
                continue;
            };
            change(modulation, &PatchChange::Base(target, Norm::HALF));
            let access = modulation
                .patch()
                .descriptor(target)
                .map(Descriptor::access);
            if access == Some(Access::Modulated)
                && let Some(connection) = connections.next()
                && let Ok(amount) = Amount::new(black_box(1500))
            {
                let item = Connection::new(Source::Slot(slot), target, amount);
                change(modulation, &PatchChange::Connection(connection, Some(item)));
            }
        }
    }
}

#[inline(never)]
fn process(state: &mut State, emit: &mut dyn FnMut(Event)) {
    let modulation = &mut state.modulation;
    let mut report = TrackReport::new();
    let (lefts, _) = state.left.as_chunks_mut::<TICK>();
    let (rights, _) = state.right.as_chunks_mut::<TICK>();
    emit(Event::BlockStart);
    for (_, (left, right)) in TickIndex::all().zip(lefts.iter_mut().zip(rights)) {
        modulation.tick(SongPosition::START);
        emit(Event::StageEnd(Stage::Modulation));
        let context = TickContext::new(modulation, &[], 0.0);
        for slot in state.slots.iter_mut().flatten() {
            slot.process(&context, &mut report, left, right);
        }
        emit(Event::StageEnd(Stage::Distortion));
    }
    let mut digest = Digest::new();
    for sample in state.left.iter().chain(&state.right) {
        digest.add(bits(*sample));
    }
    emit(Event::Result(digest.value()));
}
