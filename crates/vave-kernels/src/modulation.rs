use core::hint::black_box;

use vave_mod::{
    Amount, Connection, ConnectionIndex, Curve, Descriptor, Interpolation, Lane, LaneIndex,
    MACRO_PARAMETERS, MacroIndex, Modulator, ModulatorKind, ModuleDescriptor, ModuleKind, Norm,
    NoteValue, NoteValues, ParameterIndex, PatchChange, Place, Scope, Segment, SlotIndex,
    SongPosition, Source, StepIndex, TrackModulation, Unit, VoiceIndex,
};

use crate::{Digest, Event, Memory, bits, random::Random};

const TICKS: u32 = 300;

const SLOTS: [(ModulatorKind, Scope); vave_mod::SLOTS] = [
    (ModulatorKind::Lfo, Scope::Voice),
    (ModulatorKind::Envelope, Scope::Voice),
    (ModulatorKind::Steps, Scope::Track),
    (ModulatorKind::Random, Scope::Track),
];

/// Instrument parameters that cover every curve but that of a choice, and every
/// value of a note.
static SOUND: [Descriptor; 6] = {
    const fn parameter(number: u8, curve: Curve) -> Descriptor {
        Descriptor::new(number, "P", Unit::None, curve, Norm::HALF)
    }
    const LINEAR: Curve = Curve::Linear {
        min: -1.0,
        max: 1.0,
    };
    const GAIN: Curve = Curve::Decibels {
        min: -60.0,
        max: 6.0,
    };
    let cutoff = Curve::Exponential {
        min: 20.0,
        octaves: 10.0,
    };
    [
        parameter(0, cutoff).per_voice(),
        parameter(1, GAIN).with_note_value(NoteValue::Level),
        parameter(2, LINEAR).with_note_value(NoteValue::Pan),
        parameter(3, Curve::Square { max: 10.0 }).with_note_value(NoteValue::Engine),
        parameter(4, GAIN),
        parameter(5, LINEAR),
    ]
};

pub(crate) static INSTRUMENT: ModuleDescriptor =
    ModuleDescriptor::declare(ModuleKind::new(0), &SOUND);
pub(crate) static CHANNEL: ModuleDescriptor =
    ModuleDescriptor::declare(ModuleKind::new(0), &MACRO_PARAMETERS);

pub(crate) fn amount(random: &mut Random) -> Amount {
    let [low, high, ..] = random.word().to_le_bytes();
    Amount::new(i16::from_le_bytes([low, high]) / 2).unwrap_or_default()
}

/// Chooses a parameter of `slot` or, one time in three, of the instrument.
fn target(track: &TrackModulation, slot: u8, random: &mut Random) -> Option<ParameterIndex> {
    let place = if random.below(3) == 0 {
        Place::Instrument
    } else {
        Place::Slot(SlotIndex::new(slot).ok()?)
    };
    track.patch().parameter(place, random.below(7))
}

/// Sets up every modulator, and connections and lanes to random parameters. The
/// patch refuses some of them, on the device the same ones as on the host.
fn set_up(track: &mut TrackModulation, random: &mut Random, emit: &mut dyn FnMut(u32)) {
    let mut apply = |track: &mut TrackModulation, change| {
        emit(u32::from(track.apply(&change).is_ok()));
    };
    apply(
        track,
        PatchChange::Seed {
            project: black_box(0x1234_5678),
            track: 1,
        },
    );
    for (place, module) in [(Place::Instrument, &INSTRUMENT), (Place::Channel, &CHANNEL)] {
        apply(track, PatchChange::Module(place, Some(module)));
        for descriptor in module.parameters() {
            if let Some(parameter) = track.patch().parameter(place, descriptor.number()) {
                apply(track, PatchChange::Base(parameter, random.norm()));
            }
        }
    }
    for (slot, (kind, scope)) in SlotIndex::all().zip(SLOTS) {
        let modulator = Modulator::new(kind, scope);
        apply(track, PatchChange::Slot(slot, Some(modulator)));
        for number in 0..7 {
            if let Some(parameter) = track.patch().parameter(Place::Slot(slot), number) {
                apply(track, PatchChange::Base(parameter, random.norm()));
            }
        }
        for step in StepIndex::all() {
            apply(track, PatchChange::Step(slot, step, amount(random)));
        }
    }
    for place in ConnectionIndex::all() {
        let slot = 1 + random.below(3);
        let source = match random.below(8) {
            0 => Source::NoteLevel,
            1 => Source::KeyTracking,
            2 => Source::NoteRandom,
            3 => MacroIndex::new(random.below(4)).map_or(Source::NoteLevel, Source::Macro),
            _ => SlotIndex::new(random.below(slot)).map_or(Source::NoteLevel, Source::Slot),
        };
        if let Some(target) = target(track, slot, random) {
            let connection = Connection::new(source, target, amount(random));
            let connection = if random.below(2) == 0 {
                connection.scaled_by(Source::NoteLevel)
            } else {
                connection
            };
            apply(track, PatchChange::Connection(place, Some(connection)));
        }
    }
    for lane in LaneIndex::all() {
        let slot = random.below(4);
        if let Some(target) = target(track, slot, random) {
            apply(track, PatchChange::Lane(lane, Some(Lane::new(target))));
            let interpolation = if random.below(2) == 0 {
                Interpolation::Linear
            } else {
                Interpolation::Smooth
            };
            let (from, to) = (random.norm(), random.norm());
            let segment = Segment::new(from, to, interpolation, random.word() >> 1, 1 << 23);
            track.set_segment(lane, Some(segment));
        }
    }
}

/// Plays random notes on `track`, which is empty, and jumps once to another place
/// in the song.
#[inline(never)]
pub(crate) fn run(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    let track: &mut TrackModulation = memory.start().state;
    let emit = &mut |word| emit(Event::Result(word));
    let mut random = Random::new();
    set_up(track, &mut random, emit);
    let mut position = SongPosition::new(black_box(3), 1 << 31);
    track.set_position(position);
    for tick in 0..TICKS {
        if tick == TICKS / 2 {
            position = SongPosition::new(black_box(1), 7);
            track.set_position(position);
            track.start_clip(SongPosition::START);
        }
        if let Some(voice) = VoiceIndex::all().nth(usize::from(random.below(32))) {
            let pitch = 60.0 + 60.0 * random.sample();
            let note = NoteValues::new(tick, pitch, random.norm())
                .with_pan(amount(&mut random))
                .with_engine_value(amount(&mut random));
            track.note_on(voice, &note);
        }
        if let Some(voice) = VoiceIndex::all().nth(usize::from(random.below(32))) {
            track.note_off(voice);
        }
        position = position.advanced(6_000_000);
        track.tick(position);
        let mut digest = Digest::new();
        let modulators = ParameterIndex::all().take(64);
        let sounds = (0..6).filter_map(|number| track.patch().parameter(Place::Instrument, number));
        for parameter in modulators.chain(sounds) {
            digest.add(bits(track.track_value(parameter)));
            digest.add(bits(track.modulation(parameter)));
            for voice in VoiceIndex::all() {
                digest.add(bits(track.voice_value(parameter, voice)));
            }
        }
        emit(digest.value());
    }
}
