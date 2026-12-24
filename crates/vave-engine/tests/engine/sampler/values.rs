use vave_dsp::{
    FadeOut, StereoGain,
    envelope::{Attack, Decay, Envelope, Release, Sustain},
};
use vave_mod::{
    Amount, Connection, ConnectionIndex, Modulator, ModulatorKind, Norm, PatchChange, Place, Scope,
    SlotIndex, Source,
};
use vave_seq::Balance;

use super::stage::{
    MIDDLE, PLAIN, Press, Stage, TICK, chop, down, noise, number, recording, reference, up,
};

const HELD: usize = 5000;

/// Returns the seconds of a time whose curve is a square.
fn seconds(value: Norm, longest: f32) -> f32 {
    longest * value.to_f32() * value.to_f32()
}

fn envelope(attack: Norm, release: Norm) -> Envelope {
    let attack = Attack::new(seconds(attack, 0.1).max(Attack::MIN.seconds())).unwrap();
    let release = Release::new(seconds(release, 1.0).max(Release::MIN.seconds())).unwrap();
    let mut envelope = Envelope::new(attack, Decay::MIN, Sustain::MAX, release);
    envelope.start();
    envelope
}

#[test]
fn the_attack_and_the_release_have_their_set_times() {
    let data = noise(80);
    let recordings = [recording(&data, 40_000, 1)];
    let (low, high) = (Norm::new(6000).unwrap(), Norm::new(14_000).unwrap());
    for (attack, release) in [
        (low, high),
        (high, low),
        (Norm::ZERO, high),
        (high, Norm::ZERO),
    ] {
        let settings = [(number::ATTACK, attack), (number::RELEASE, release)];
        let presses = [down(0, 0), up(u32::try_from(HELD).unwrap(), 0)];
        let chops = [chop(0, 0, 40_000)];
        let output = Stage::play(&recordings, &chops, &settings, &presses, 20_000);
        let mut expected = reference(&recordings[0], 0, 20_000);
        let mut envelope = envelope(attack, release);
        let (held, released) = expected.split_at_mut(HELD);
        for tick in held.chunks_mut(TICK) {
            envelope.process(tick);
        }
        envelope.release();
        for tick in released.chunks_mut(TICK) {
            envelope.process(tick);
        }
        for (frame, (output, expected)) in output.iter().zip(&expected).enumerate() {
            assert!(
                (output - MIDDLE * expected).abs() < 1e-3,
                "{frame}: {output}"
            );
        }
    }
}

#[test]
fn a_moving_pitch_changes_the_speed_of_a_sounding_chop() {
    const JUMP: u32 = 2048;
    let data = noise(48);
    let recordings = [recording(&data, 24_000, 1)];
    let mut stage = Stage::new(&recordings, &[chop(0, 0, 24_000)], &PLAIN);
    stage.pitch = Some(Box::new(|frame| if frame < JUMP { 0.0 } else { 12.0 }));
    stage.press(&[down(0, 0)]);
    let end = JUMP + (24_000 - JUMP) / 2;
    stage.run(end - 512);
    assert!(!stage.is_idle());
    stage.run(end + 128);
    assert!(stage.is_idle());
}

#[test]
fn the_engine_value_of_a_note_moves_its_pitch_by_semitones() {
    let data = noise(48);
    let recordings = [recording(&data, 24_000, 1)];
    for (semitones, factor) in [(12, 2), (24, 4)] {
        let mut stage = Stage::new(&recordings, &[chop(0, 0, 24_000)], &PLAIN);
        stage.change = if semitones == 12 {
            |note| note.with_engine_value(Balance::new(12).unwrap())
        } else {
            |note| note.with_engine_value(Balance::new(24).unwrap())
        };
        stage.press(&[down(0, 0)]);
        stage.run(24_000 / factor - 512);
        assert!(!stage.is_idle(), "{semitones}");
        stage.run(24_000 / factor + 128);
        assert!(stage.is_idle(), "{semitones}");
    }
}

#[test]
fn the_pan_of_a_note_moves_only_its_chop() {
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 1)];
    let mut stage = Stage::new(&recordings, &[chop(0, 0, 12_001)], &PLAIN);
    stage.change = |note| note.with_pan(Balance::new(64).unwrap());
    stage.press(&[down(0, 0)]);
    stage.run(1000);
    let expected = reference(&recordings[0], 0, 1000);
    let [left, right] = &stage.audio;
    assert!(left.iter().all(|sample| sample.abs() < 1e-6));
    for (sample, expected) in right.iter().zip(&expected).skip(45) {
        assert!((sample - expected).abs() < 1e-5, "{sample} {expected}");
    }
}

#[test]
fn a_chop_that_is_replaced_during_its_attack_goes_on_from_its_present_level() {
    const START: usize = 1024;
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 1), recording(&[0; 192], 505, 1)];
    let settings = [(number::ATTACK, Norm::ONE), (number::RELEASE, Norm::ZERO)];
    let chops = [chop(0, 300, 12_001), chop(1, 0, 505)];
    let presses = [down(0, 0), down(u32::try_from(START).unwrap(), 1)];
    let output = Stage::play(&recordings, &chops, &settings, &presses, 2000);

    let mut envelope = envelope(Norm::ONE, Norm::ZERO);
    let mut silence = [0.0; START];
    envelope.process(&mut silence);
    let level = envelope.level();
    assert!(level > 0.1 && level < 0.5, "{level}");
    let samples = reference(&recordings[0], 300, 2000);
    let mut fade = StereoGain::new(MIDDLE, MIDDLE).fade_out();
    for first in (START..START + FadeOut::FRAMES).step_by(TICK) {
        let (mut left, mut right) = ([0.0; TICK], [0.0; TICK]);
        let mut input: [f32; TICK] = samples[first..first + TICK].try_into().unwrap();
        input = input.map(|sample| sample * level);
        fade.add(&input, &mut left, &mut right);
        for (sample, expected) in output[first..first + TICK].iter().zip(left) {
            assert!((sample - expected).abs() < 1e-4, "{sample} {expected}");
        }
    }
}

/// Plays two chops while the envelope of a voice moves its level down and its pan.
fn play_with_modulator(presses: &[Press]) -> [Vec<f32>; 2] {
    let data = noise(48);
    let recordings = [
        recording(&data, 24_000, 1),
        recording(&[0; 192 * 48], 24_000, 1),
    ];
    let chops = [chop(1, 0, 3000), chop(0, 5000, 20_000)];
    let mut stage = Stage::new(&recordings, &chops, &PLAIN);
    let slot = SlotIndex::new(0).unwrap();
    let envelope = Modulator::new(ModulatorKind::Envelope, Scope::Voice);
    stage.apply(PatchChange::Slot(slot, Some(envelope)));
    let amounts = [(number::PAN, 16_384), (number::LEVEL, -8192)];
    for (place, (number, amount)) in ConnectionIndex::all().zip(amounts) {
        let patch = stage.modulation.patch();
        let target = patch.parameter(Place::Instrument, number).unwrap();
        let connection = Connection::new(Source::Slot(slot), target, Amount::new(amount).unwrap());
        stage.apply(PatchChange::Connection(place, Some(connection)));
    }
    stage.press(presses);
    stage.run(8000);
    stage.audio
}

#[test]
fn a_modulator_starts_anew_for_each_chop() {
    let alone = play_with_modulator(&[down(4000, 1)]);
    let after_an_end = play_with_modulator(&[down(0, 0), down(4000, 1)]);
    let after_a_replacement = play_with_modulator(&[down(3000, 0), down(4000, 1)]);
    for (side, alone) in alone.iter().enumerate() {
        assert!(alone[4000..].iter().any(|sample| *sample != 0.0));
        assert_eq!(after_an_end[side][4000..], alone[4000..]);
        assert_eq!(after_a_replacement[side][4000..], alone[4000..]);
    }
}

#[test]
fn the_end_of_a_note_releases_its_modulators() {
    let data = noise(48);
    let recordings = [recording(&data, 24_000, 1)];
    let settings = [(number::ATTACK, Norm::ZERO), (number::RELEASE, Norm::ONE)];
    let mut stage = Stage::new(&recordings, &[chop(0, 0, 24_000)], &settings);
    let slot = SlotIndex::new(0).unwrap();
    let envelope = Modulator::new(ModulatorKind::Envelope, Scope::Voice);
    stage.apply(PatchChange::Slot(slot, Some(envelope)));
    let patch = stage.modulation.patch();
    let pan = patch.parameter(Place::Instrument, number::PAN).unwrap();
    let connection = Connection::new(Source::Slot(slot), pan, Amount::new(16_384).unwrap());
    let place = ConnectionIndex::all().next().unwrap();
    stage.apply(PatchChange::Connection(place, Some(connection)));
    stage.press(&[down(0, 0), up(8000, 0)]);
    stage.run(20_000);
    let share = |frames: core::ops::Range<usize>| {
        let [left, right] = stage.audio.each_ref().map(|side| {
            let samples = side[frames.clone()].iter();
            samples.map(|sample| sample.abs()).sum::<f32>()
        });
        right / (left + right)
    };
    let (held, released) = (share(7000..8000), share(18_000..19_000));
    assert!(released < held - 0.1, "{held} {released}");
}
