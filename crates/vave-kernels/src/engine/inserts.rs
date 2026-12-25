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

/// The setting of each parameter of an insert at rest, at which an equalizer changes the
/// signal.
const AT_REST: Norm = Norm::saturating(3 << 13);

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

/// What the first slot holds in a kernel, while the others are empty.
pub(super) struct Single {
    module: Option<&'static ModuleDescriptor>,
    /// Whether every parameter that a modulator can move moves.
    moves: bool,
    /// The largest sample.
    level: f32,
}

impl Single {
    const fn moving(module: &'static ModuleDescriptor) -> Self {
        Self {
            module: Some(module),
            ..NONE
        }
    }
}

pub(super) const NONE: Single = Single {
    module: None,
    moves: true,
    level: 1.0,
};

pub(super) const ONE_FILTER: Single = Single::moving(&FILTER);

/// The signal is quiet, because a distortion takes longer for one that hardly changes.
pub(super) const ONE_DISTORTION: Single = Single {
    level: 0.001,
    ..Single::moving(&DISTORTION)
};

pub(super) const ONE_EQ_AT_REST: Single = Single {
    moves: false,
    ..ONE_EQ
};

pub(super) const ONE_EQ: Single = Single::moving(&EQ);
pub(super) const ONE_COMPRESSOR: Single = Single::moving(&COMPRESSOR);
pub(super) const ONE_GATE: Single = Single::moving(&GATE);
pub(super) const ONE_RING_MODULATOR: Single = Single::moving(&RING_MODULATOR);

/// Reports two blocks of one insert, after the block in which it enters the slot.
pub(super) fn run_single(memory: &mut Memory, single: &Single, emit: &mut dyn FnMut(Event)) {
    let state = start(memory);
    load(&mut state.modulation, [single.module, None, None]);
    if !single.moves {
        for index in ConnectionIndex::all() {
            change(&mut state.modulation, &PatchChange::Connection(index, None));
        }
        let place = InsertIndex::all().map(Place::Insert).next();
        if let Some((place, module)) = place.zip(single.module) {
            for number in numbers(module) {
                if let Some(target) = state.modulation.patch().parameter(place, number) {
                    change(&mut state.modulation, &PatchChange::Base(target, AT_REST));
                }
            }
        }
    }
    let mut random = Random::new();
    for block in 0..3 {
        for (left, right) in state.left.iter_mut().zip(&mut state.right) {
            (*left, *right) = (
                single.level * random.sample(),
                single.level * random.sample(),
            );
        }
        if block == 0 {
            process(state, &mut |_| {});
        } else {
            process(state, emit);
        }
    }
}

/// Returns empty slots, and a modulation whose slots all hold LFOs of the track.
fn start(memory: &mut Memory) -> &mut State {
    let state: &mut State = memory.start().state;
    for (slot, index) in state.slots.iter_mut().zip(InsertIndex::all()) {
        *slot = Some(InsertSlot::new(index));
    }
    let lfo = Modulator::new(ModulatorKind::Lfo, Scope::Track);
    for slot in SlotIndex::all() {
        change(&mut state.modulation, &PatchChange::Slot(slot, Some(lfo)));
    }
    state
}

pub(super) fn run(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    let state = start(memory);
    let mut random = Random::new();
    for block in 0..BLOCKS {
        for (start, modules) in &CHANGES {
            if *start == block {
                load(&mut state.modulation, *modules);
                state.slots.iter_mut().flatten().for_each(InsertSlot::renew);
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

/// Returns the numbers of all parameters of an insert, except its switch.
fn numbers(module: &ModuleDescriptor) -> impl Iterator<Item = u8> {
    let parameters = module.parameters().iter();
    parameters
        .map(Descriptor::number)
        .filter(|number| *number != 0)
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
        for (number, slot) in module.into_iter().flat_map(numbers).zip(slots) {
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
