use vave_mod::{
    Amount, Connection, ConnectionIndex, Modulator, ModulatorKind, Norm, PatchChange, Place, Scope,
    SlotIndex, Source,
};

use super::stage::{Press, Stage, TICK, down, number, plain, seconds, up};
use crate::random::Random;

fn settings() -> Vec<(u8, Norm)> {
    let mut settings = plain();
    settings.extend([
        (number::SECOND_SHAPE, Norm::ONE),
        (number::MIX, Norm::HALF),
        (number::INTERVAL, Norm::saturating(16_500)),
        (number::CUTOFF, Norm::HALF),
        (number::ATTACK, seconds(0.004, 10.0)),
        (number::DECAY, seconds(0.03, 10.0)),
        (number::SUSTAIN, Norm::HALF),
        (number::RELEASE, seconds(0.05, 10.0)),
    ]);
    settings
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|sample| sample.to_bits()).collect()
}

#[test]
fn a_note_sounds_the_same_from_every_frame_of_a_block() {
    let presses = |shift| [down(shift, 0, 50, 100), up(shift + 777, 0)];
    let expected = Stage::play(&settings(), &presses(0), 4096);
    assert!(expected[3800..].iter().all(|sample| *sample == 0.0));
    for shift in 0..128 {
        let sound = Stage::play(&settings(), &presses(shift), 4096 + 128);
        let start = usize::try_from(shift).unwrap();
        assert!(sound[..start].iter().all(|sample| *sample == 0.0));
        assert!(
            bits(&sound[start..start + 4096]) == bits(&expected),
            "{shift} frames later"
        );
    }
}

/// Returns random notes that overlap, each on a key of its own.
fn random_notes(random: &mut Random, shift: u32) -> Vec<Press> {
    let mut presses = Vec::new();
    let mut frame = shift;
    for key in 0..60 {
        frame += random.below(700);
        let (number, level) = (30 + random.byte_below(50), 1 + random.byte_below(128));
        presses.push(down(frame, key, number, level));
        presses.push(up(frame + 1 + random.below(3000), key));
    }
    presses.sort_by_key(|press| press.frame);
    presses
}

#[test]
fn a_song_sounds_the_same_from_every_tick_with_free_modulators() {
    let play = |seed, shift: u32| {
        let mut stage = Stage::new(&settings());
        let slot = SlotIndex::new(0).unwrap();
        let lfo = Modulator::new(ModulatorKind::Lfo, Scope::Voice);
        stage.apply(PatchChange::Slot(slot, Some(lfo)));
        stage.set(number::GLIDE_TIME, seconds(0.05, 5.0));
        let mut connections = Vec::new();
        let patch = stage.modulation.patch();
        for (place, number) in
            ConnectionIndex::all().zip([number::CUTOFF, number::PITCH, number::PAN, number::MIX])
        {
            let target = patch.parameter(Place::Instrument, number).unwrap();
            let amount = Amount::new(2000).unwrap();
            let connection = Connection::new(Source::Slot(slot), target, amount);
            connections.push(PatchChange::Connection(place, Some(connection)));
        }
        for change in connections {
            stage.apply(change);
        }
        stage.press(&random_notes(&mut Random::new(seed), shift));
        stage.run(40_000 + shift);
        stage.audio
    };
    for seed in 1..4 {
        let expected = play(seed, 0);
        for ticks in [1, 2, 3, 4, 7] {
            let shift = ticks * TICK;
            let sound = play(seed, u32::try_from(shift).unwrap());
            for (sound, expected) in sound.iter().zip(&expected) {
                assert!(
                    bits(&sound[shift..shift + 40_000]) == bits(&expected[..40_000]),
                    "{ticks} ticks later with the seed {seed}"
                );
            }
        }
    }
}
