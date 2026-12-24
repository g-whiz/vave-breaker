use vave_mod::{
    Amount, Connection, ConnectionIndex, Modulator, ModulatorKind, Norm, PatchChange, Place, Scope,
    SlotIndex, Source,
};

use super::stage::{Stage, down, largest, number, plain, up};
use crate::random::Random;

const PARAMETERS: u8 = 24;

/// The loudest sound of 4 voices at the highest resonance, with a margin for the overshoot
/// of moving parameters.
const LOUDEST: f32 = 4.0 * 40.0 * 4.0;

fn play_notes(stage: &mut Stage, random: &mut Random, blocks: u32) {
    let mut presses = Vec::new();
    for key in 0..50 {
        let frame = random.below(blocks * 128 - 600);
        let number = [0, 127, random.byte_below(128)][random.below(3) as usize];
        presses.push(down(frame, key, number, 1 + random.byte_below(128)));
        presses.push(up(frame + 1 + random.below(500), key));
    }
    presses.sort_by_key(|press| press.frame);
    stage.press(&presses);
}

fn assert_finite(stage: &Stage) {
    for samples in &stage.audio {
        for sample in samples {
            assert!(sample.abs() < LOUDEST, "{sample}");
        }
    }
}

#[test]
fn every_parameter_at_its_ends_gives_finite_sound() {
    let mut random = Random::new(77);
    for _ in 0..60 {
        let settings: Vec<_> = (0..PARAMETERS)
            .map(|number| (number, [Norm::ZERO, Norm::ONE][random.below(2) as usize]))
            .collect();
        let mut stage = Stage::new(&settings);
        play_notes(&mut stage, &mut random, 60);
        stage.run(60 * 128);
        assert_finite(&stage);
    }
}

/// Between two steps, a low pulse is constant, and what the filter leaves of it falls
/// through the subnormal numbers.
#[test]
fn a_filtered_pulse_that_falls_through_subnormal_numbers_sounds_again() {
    for choice in [1, 2] {
        let mut settings = plain();
        settings.extend([
            (number::FIRST_SHAPE, Norm::ONE),
            (number::FILTER, Norm::for_choice(choice, 3)),
        ]);
        let sound = Stage::play(&settings, &[down(0, 0, 0, 128)], 30_000);
        assert!(sound.iter().any(|sample| sample.is_subnormal()));
        for cycle in sound[..30_000].chunks(6000) {
            let peak = largest(cycle);
            assert!((0.01..1.5).contains(&peak), "{peak}");
        }
    }
}

#[test]
fn full_modulation_and_random_changes_give_finite_sound() {
    const KINDS: [ModulatorKind; 4] = [
        ModulatorKind::Lfo,
        ModulatorKind::Envelope,
        ModulatorKind::Steps,
        ModulatorKind::Random,
    ];
    let mut random = Random::new(5);
    for _ in 0..12 {
        let mut stage = Stage::new(&[]);
        for (slot, kind) in SlotIndex::all().zip(KINDS.into_iter().cycle()) {
            let modulator = Modulator::new(kind, Scope::Voice);
            stage.apply(PatchChange::Slot(slot, Some(modulator)));
            let rate = stage.modulation.patch().parameter(Place::Slot(slot), 1);
            if kind == ModulatorKind::Lfo {
                stage.apply(PatchChange::Base(rate.unwrap(), Norm::ONE));
            }
        }
        for place in ConnectionIndex::all() {
            let number = random.byte_below(PARAMETERS.into());
            let slot = SlotIndex::new(random.byte_below(4)).unwrap();
            let patch = stage.modulation.patch();
            let target = patch.parameter(Place::Instrument, number).unwrap();
            let sign = [Amount::ONE, Amount::new(-16_384).unwrap()][random.below(2) as usize];
            let connection = Connection::new(Source::Slot(slot), target, sign);
            let change = PatchChange::Connection(place, Some(connection));
            if stage.modulation.apply(&change).is_ok() {
                assert!((4..=20).contains(&number) || [1, 3, 22, 23].contains(&number));
            }
        }
        play_notes(&mut stage, &mut random, 100);
        for block in 0..100 {
            let number = random.byte_below(PARAMETERS.into());
            let value = [Norm::ZERO, Norm::ONE][random.below(2) as usize];
            stage.set(number, value);
            if random.below(8) == 0 {
                let count = random.byte_below(5);
                stage.synthesizer.limit_voices(count, &mut stage.modulation);
            }
            stage.run((block + 1) * 128);
        }
        assert_finite(&stage);
    }
}
