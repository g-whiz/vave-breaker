use vave_engine::{Recording, SampleFormat};
use vave_mod::{
    Amount, Connection, ConnectionIndex, Lane, LaneIndex, Modulator, ModulatorKind, Norm,
    ParameterIndex, PatchChange, Place, Scope, SlotIndex, Source, VoiceIndex,
};

use super::stage::{
    CLAVES, CYMBAL, Hit, KICK_808, NOISE, OPEN_HAT, PITCH, Stage, TICK, choke, constant, decay,
    hit, largest, memory, number, sound,
};

const LAST: u8 = 80;

fn select(stage: &mut Stage<'_>, own: u8, entry: u8) {
    if entry > NOISE {
        stage.select(own, entry);
    } else {
        stage.set(own, number::SAMPLE, sound(entry));
    }
}

fn is_silent(stage: &Stage<'_>) -> bool {
    let mut kit = stage.kit.clone();
    !kit.end_oldest_hit(&mut stage.modulation.clone())
}

/// Runs until no voice sounds, and returns the frames since the start.
fn run_until_silent(stage: &mut Stage<'_>) -> usize {
    while !is_silent(stage) {
        assert!(stage.frames() < 400_000, "a hit never ends");
        stage.tick();
    }
    stage.frames()
}

/// The machine itself cuts the open hi-hat off at a higher level than the others. Any
/// connection to the level of the tone, even with an amount of 0, leaves the end to the sound.
#[test]
fn every_hit_ends_when_it_is_inaudible() {
    for (level, is_connected) in [(128, false), (40, false), (128, true)] {
        for entry in [0].into_iter().chain(NOISE..=LAST) {
            let mut memory = memory();
            let mut stage = Stage::new(&mut memory);
            select(&mut stage, 0, entry);
            if is_connected {
                connect_by(
                    &mut stage,
                    ModulatorKind::Lfo,
                    Scope::Track,
                    number::TONE_LEVEL,
                    Amount::ZERO,
                );
            }
            stage.play(&[Hit { level, ..hit(0, 0) }]);
            stage.tick();
            let end = run_until_silent(&mut stage);
            stage.run(end + 1280 + TICK);
            let audio = &stage.audio[0];
            let before = largest(&audio[end - 2 * TICK..end]);
            let limit = if entry == OPEN_HAT { 0.000_8 } else { 0.000_2 };
            assert!(before < limit, "{entry} {level} {is_connected}: {before}");
            assert_eq!(largest(&audio[end + 1280..]), 0.0);
        }
    }
}

/// The low part of a bass drum rings on for longer than the rest.
#[test]
fn a_kit_rings_down_exactly_as_long_as_the_low_part_of_a_bass_drum_sounds() {
    let mut memory = memory();
    let mut stage = Stage::new(&mut memory);
    stage.select(0, KICK_808);
    stage.set(0, number::DECAY, decay(4.0));
    stage.play(&[hit(0, 0)]);
    stage.run(4000);
    assert!(!stage.kit.is_ringing_down());
    for voice in VoiceIndex::all() {
        stage.kit.end_hit(voice, &mut stage.modulation);
    }
    let mut ticks = 0;
    while stage.kit.is_ringing_down() {
        let start = stage.frames();
        stage.tick();
        assert!(largest(&stage.audio[0][start..]) > 0.0, "tick {ticks}");
        ticks += 1;
    }
    assert!(ticks > 10, "it rang for {ticks} ticks");
    let end = stage.frames();
    stage.run(end + 1280);
    assert_eq!(largest(&stage.audio[0][end..]), 0.0);
}

/// Short decays end while the filters of the models still ring.
#[test]
fn a_hit_does_not_end_with_a_step() {
    for entry in KICK_808..=LAST {
        for parameter in 0..5_u8 {
            let mut memory = memory();
            let mut stage = Stage::new(&mut memory);
            stage.select(0, entry);
            stage.set(0, number::DECAY, decay(0.004 * f32::from(parameter)));
            stage.set(0, number::SAMPLE_DECAY, Norm::ZERO);
            stage.play(&[hit(0, 0)]);
            stage.tick();
            let end = run_until_silent(&mut stage);
            stage.run(end + 1280 + TICK);
            let audio = &stage.audio[0];
            let last = audio.iter().rposition(|sample| *sample != 0.0).unwrap();
            assert!(audio[last].abs() < 0.000_05, "{entry}: {}", audio[last]);
        }
    }
}

#[test]
fn a_hit_ends_with_its_recording() {
    for (entry, format) in [(1, SampleFormat::ThreeBit), (2, SampleFormat::FourBit)] {
        let data = [SampleFormat::ThreeBit, SampleFormat::FourBit]
            .map(|format| (format, constant(format, 9000, 5)));
        let recordings = data
            .each_ref()
            .map(|(format, data)| Recording::new(*format, data, 44_117.6, 2205, 1).unwrap());
        let mut memory = memory();
        let mut stage = Stage::new(&mut memory).with_recordings(&recordings);
        stage.set(0, number::SAMPLE, sound(entry));
        stage.set(0, number::TONE_LEVEL, Norm::ZERO);
        stage.set(0, number::DECAY, decay(4.0));
        stage.set(0, number::SAMPLE_DECAY, decay(4.0));
        stage.play(&[hit(0, 0)]);
        stage.tick();
        let end = run_until_silent(&mut stage);
        assert!((2205..2205 + 2 * TICK).contains(&end), "{format:?}: {end}");
        assert_eq!(stage.silent_recordings(), 0);
    }
}

fn parameter(stage: &Stage<'_>, number: u8) -> ParameterIndex {
    let patch = stage.modulation.patch();
    patch.parameter(Place::Instrument, number).unwrap()
}

/// Connects a new modulator to a parameter at the full amount.
fn connect(stage: &mut Stage<'_>, kind: ModulatorKind, scope: Scope, number: u8) {
    connect_by(stage, kind, scope, number, Amount::ONE);
}

fn connect_by(
    stage: &mut Stage<'_>,
    kind: ModulatorKind,
    scope: Scope,
    number: u8,
    amount: Amount,
) {
    let slot = SlotIndex::new(0).unwrap();
    stage.apply(PatchChange::Slot(slot, Some(Modulator::new(kind, scope))));
    let target = parameter(stage, number);
    let connection = Connection::new(Source::Slot(slot), target, amount);
    let place = ConnectionIndex::new(0).unwrap();
    stage.apply(PatchChange::Connection(place, Some(connection)));
}

/// A modulator or a lane can raise the level again, so the hit waits for its own end.
#[test]
fn a_silent_hit_ends_only_if_nothing_can_raise_it() {
    let end = |set_up: &dyn Fn(&mut Stage<'_>)| {
        let mut memory = memory();
        let mut stage = Stage::new(&mut memory);
        stage.set(2, number::DECAY, decay(0.5));
        stage.set(2, number::TONE_LEVEL, Norm::ZERO);
        set_up(&mut stage);
        stage.play(&[hit(0, 2)]);
        stage.tick();
        run_until_silent(&mut stage)
    };
    let own = |number| 16 * 2 + number;
    let connected =
        |number| end(&move |stage| connect(stage, ModulatorKind::Steps, Scope::Track, number));
    let automated = |number| {
        end(&move |stage| {
            let lane = Lane::new(parameter(stage, number));
            stage.apply(PatchChange::Lane(LaneIndex::new(0).unwrap(), Some(lane)));
        })
    };
    assert_eq!(end(&|_| {}), TICK);
    for number in [number::SAMPLE_LEVEL, number::TONE_LEVEL] {
        assert!(connected(own(number)) > 22_000);
        assert!(automated(own(number)) > 22_000);
        assert_eq!(connected(16 + number), TICK);
    }
    for number in [number::DECAY, number::LEVEL] {
        assert_eq!(connected(own(number)), TICK);
    }
}

/// Turns `number` of a long hit to `silent` for 0.2 s and then to `back`. Returns the largest
/// sample after that, and that of the same hit with `back` from the start.
fn largest_after_silence(entry: u8, number: u8, [silent, back]: [Norm; 2]) -> [f32; 2] {
    [silent, back].map(|value| {
        let mut memory = memory();
        let mut stage = Stage::new(&mut memory);
        stage.select(0, entry);
        stage.set(0, number::DECAY, decay(1.0));
        stage.set(0, number, value);
        stage.play(&[hit(0, 0)]);
        stage.run(9600);
        stage.set(0, number, back);
        stage.run(12_800);
        largest(&stage.audio[0][9600 + 2 * TICK..])
    })
}

/// The second sine of the claves dies away long before the first one, which `Balance` hides.
#[test]
fn a_hidden_sound_comes_back() {
    let cases = [
        (CLAVES, number::INDEX, [Norm::ONE, Norm::ZERO]),
        (CYMBAL, number::LEVEL, [Norm::ZERO, Norm::ONE]),
    ];
    for (entry, number, values) in cases {
        let [after_silence, unchanged] = largest_after_silence(entry, number, values);
        assert!(unchanged > 0.05, "{entry}: {unchanged}");
        assert!(after_silence > 0.99 * unchanged, "{entry}: {after_silence}");
    }
}

#[test]
fn an_lfo_on_the_balance_ends_no_audible_hit() {
    let mut memory = memory();
    let mut stage = Stage::new(&mut memory);
    stage.select(0, CLAVES);
    stage.set(0, number::DECAY, decay(1.0));
    stage.set(0, number::INDEX, Norm::ONE);
    connect(&mut stage, ModulatorKind::Lfo, Scope::Voice, number::INDEX);
    stage.play(&[hit(0, 0)]);
    stage.tick();
    let end = run_until_silent(&mut stage);
    assert!(end > 40_000, "{end}");
}

#[test]
fn the_tone_finishes_its_sweep_while_another_sound_is_selected() {
    for entry in [NOISE, KICK_808, CYMBAL] {
        let play = |change: bool| {
            let mut memory = memory();
            let mut stage = Stage::new(&mut memory);
            stage.set(0, number::DECAY, decay(1.0));
            stage.set(0, number::SWEEP, Norm::ONE);
            stage.set(0, number::SWEEP_TIME, decay(0.3));
            stage.play(&[hit(0, 0)]);
            stage.run(TICK);
            if change {
                stage.set(0, number::SAMPLE, sound(entry));
            }
            stage.run(16_000);
            stage.audio
        };
        assert_eq!(play(true), play(false));
    }
}

/// Returns the value of `Pitch` for the first voice, which a modulator moves.
fn pitch(stage: &Stage<'_>) -> f32 {
    let voice = VoiceIndex::new(0).unwrap();
    stage.modulation.voice_value(parameter(stage, PITCH), voice)
}

#[test]
fn the_end_of_a_note_releases_its_modulators() {
    let play = |release: bool| {
        let mut memory = memory();
        let mut stage = Stage::new(&mut memory);
        stage.set(0, number::DECAY, decay(4.0));
        connect(&mut stage, ModulatorKind::Envelope, Scope::Voice, PITCH);
        let slot = Place::Slot(SlotIndex::new(0).unwrap());
        let parameters = ModulatorKind::Envelope.descriptor().parameters();
        let sustain = parameters
            .iter()
            .find(|parameter| parameter.name() == "Sustain")
            .unwrap();
        let sustain = stage.modulation.patch().parameter(slot, sustain.number());
        stage.apply(PatchChange::Base(sustain.unwrap(), Norm::ONE));
        stage.play(&[hit(0, 0)]);
        stage.run(6400);
        if release {
            stage.end_note(0);
        }
        stage.run(19_200);
        assert!(!is_silent(&stage));
        pitch(&stage)
    };
    assert!(play(true) < play(false) - 1.0);
}

/// The voice of a hit that dies away, that another one chokes, or that the caller ends. Its
/// modulators stand still from then on.
#[test]
fn the_modulators_of_a_voice_end_with_its_hit() {
    for ending in 0..3 {
        let mut memory = memory();
        let mut stage = Stage::new(&mut memory);
        connect(&mut stage, ModulatorKind::Lfo, Scope::Voice, PITCH);
        for own in 0..2 {
            stage.set(own, number::CHOKE, choke(1));
        }
        stage.play(&[hit(32, 0)]);
        let moves = |stage: &mut Stage<'_>| {
            stage.tick();
            let before = pitch(stage).to_bits();
            stage.tick();
            before != pitch(stage).to_bits()
        };
        stage.run(3200);
        assert!(moves(&mut stage));
        match ending {
            0 => {
                run_until_silent(&mut stage);
            }
            1 => stage.play(&[hit(stage.frames(), 1)]),
            _ => assert!(stage.kit.end_oldest_hit(&mut stage.modulation)),
        }
        assert!(!moves(&mut stage), "{ending}");
    }
}

#[test]
fn a_recording_that_fails_while_it_plays_counts_once() {
    let data = constant(SampleFormat::ThreeBit, 9000, 9);
    let recording = Recording::new(SampleFormat::ThreeBit, &data, 44_117.6, 4545, 1).unwrap();
    let four_bit = constant(SampleFormat::FourBit, 9000, 9);
    let four_bit = Recording::new(SampleFormat::FourBit, &four_bit, 44_117.6, 4545, 1).unwrap();
    for later in [vec![], vec![four_bit]] {
        let mut memory = memory();
        let mut stage = Stage::new(&mut memory).with_recordings(&[recording]);
        stage.set(0, number::SAMPLE, sound(1));
        stage.set(0, number::DECAY, decay(1.0));
        stage.play(&[hit(0, 0)]);
        stage.run(640);
        assert_eq!(stage.silent_recordings(), 0);
        let mut stage = stage.with_recordings(&later);
        stage.run(1280);
        assert_eq!(stage.silent_recordings(), 1);
    }
}
