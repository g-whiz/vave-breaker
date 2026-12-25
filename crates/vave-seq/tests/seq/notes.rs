use vave_mod::{Amount, Norm};
use vave_seq::{
    Balance, Chance, ClipStep, Condition, Degree, FineOffset, Level, Note, NoteLength, NoteNumber,
    PassCycle, Pitch, RepeatLevel, Repeats, Swing,
};

use crate::random::Random;

fn plain() -> Note {
    let pitch = Pitch::Note(NoteNumber::new(60).unwrap());
    Note::new(
        ClipStep::new(5).unwrap(),
        NoteLength::new(240).unwrap(),
        pitch,
    )
}

#[test]
fn a_note_has_the_values_that_it_was_given() {
    let pitch = Pitch::Degree(Degree::new(-64).unwrap());
    let condition = Condition::Cycle(PassCycle::new(3, 8).unwrap());
    let repeats = Repeats::new(8, RepeatLevel::Falls).unwrap();
    let note = Note::new(
        ClipStep::new(63).unwrap(),
        NoteLength::new(61_440).unwrap(),
        pitch,
    )
    .with_fine_offset(FineOffset::new(-100).unwrap())
    .with_micro_timing(-128)
    .with_level(Level::new(1).unwrap())
    .with_pan(Balance::new(-64).unwrap())
    .with_engine_value(Balance::new(64).unwrap())
    .with_chance(Chance::new(1).unwrap())
    .with_condition(condition)
    .with_repeats(repeats)
    .with_swing(Swing::new(75).unwrap());
    let read = Note::from_bytes(note.to_bytes()).unwrap();
    assert_eq!(read, note);
    assert_eq!((read.step().number(), read.length().number()), (63, 61_440));
    assert_eq!((read.pitch(), read.condition()), (pitch, condition));
    assert_eq!((read.repeats(), read.micro_timing()), (repeats, -128));
    assert_eq!(
        (read.fine_offset().number(), read.level().number()),
        (-100, 1)
    );
    assert_eq!(
        (read.pan().number(), read.engine_value().number()),
        (-64, 64)
    );
    assert_eq!((read.chance().number(), read.swing().share()), (1, 75));
}

#[test]
fn each_value_has_its_own_place() {
    let pitch = Pitch::Note(NoteNumber::new(61).unwrap());
    let length = NoteLength::new(0x0203).unwrap();
    let note = Note::new(ClipStep::new(7).unwrap(), length, pitch)
        .with_fine_offset(FineOffset::new(-5).unwrap())
        .with_micro_timing(-6)
        .with_level(Level::new(99).unwrap())
        .with_pan(Balance::new(-8).unwrap())
        .with_engine_value(Balance::new(9).unwrap())
        .with_chance(Chance::new(10).unwrap())
        .with_condition(Condition::Cycle(PassCycle::new(2, 3).unwrap()))
        .with_repeats(Repeats::new(4, RepeatLevel::Falls).unwrap())
        .with_swing(Swing::new(61).unwrap());
    let step = 1 << 6 | 7;
    let repeats = 11 << 3 | 3;
    let bytes = [step, 3, 2, 61, 0xfb, 0xfa, 99, 0xf8, 9, 10, 0x21, repeats];
    assert_eq!(note.to_bytes(), bytes);
    assert_eq!(Note::from_bytes(bytes), Ok(note));
}

#[test]
fn conditions_repeats_and_swings_have_fixed_bytes() {
    let cycle = |pass, passes| Condition::Cycle(PassCycle::new(pass, passes).unwrap());
    let conditions = [
        (0, Condition::Always),
        (1, Condition::FirstPass),
        (2, Condition::NotFirstPass),
        (3, Condition::Fill),
        (4, Condition::NotFill),
        (0x10, cycle(1, 2)),
        (0x77, cycle(8, 8)),
    ];
    for (byte, condition) in conditions {
        assert_eq!(plain().with_condition(condition).to_bytes()[10], byte);
    }
    let levels = [
        (0, RepeatLevel::Stays),
        (0x40, RepeatLevel::Falls),
        (0x80, RepeatLevel::Rises),
    ];
    for (byte, level) in levels {
        let repeats = Repeats::new(1, level).unwrap();
        assert_eq!(plain().with_repeats(repeats).to_bytes()[0], byte | 5);
    }
    for (byte, count, share) in [
        (0, 1, 50),
        (7, 8, 50),
        (1 << 3, 1, 51),
        (25 << 3 | 7, 8, 75),
    ] {
        let note = plain()
            .with_repeats(Repeats::new(count, RepeatLevel::Stays).unwrap())
            .with_swing(Swing::new(share).unwrap());
        assert_eq!(note.to_bytes()[11], byte);
    }
}

#[test]
fn the_stored_form_has_12_bytes_in_a_fixed_order() {
    assert_eq!(
        plain().to_bytes(),
        [5, 240, 0, 60, 0, 0, 128, 0, 0, 100, 0, 0]
    );
}

#[test]
fn every_pitch_has_a_byte_of_its_own() {
    let notes = (0..=127).map(|note| Pitch::Note(NoteNumber::new(note).unwrap()));
    let degrees = (-64..=63).map(|degree| Pitch::Degree(Degree::new(degree).unwrap()));
    let mut bytes: Vec<_> = notes
        .chain(degrees)
        .map(|pitch| {
            let note = Note::new(plain().step(), plain().length(), pitch);
            assert_eq!(note.pitch(), pitch);
            note.to_bytes()[3]
        })
        .collect();
    bytes.sort_unstable();
    assert!(bytes.into_iter().eq(0..=u8::MAX));
}

#[test]
fn every_byte_of_a_stored_note_is_checked() {
    let accepted = [192, 255, 240, 256, 201, 256, 129, 129, 129, 100, 40, 208];
    for (position, expected) in accepted.into_iter().enumerate() {
        let count = (0..=u8::MAX)
            .filter(|byte| {
                let mut bytes = plain().to_bytes();
                bytes[position] = *byte;
                Note::from_bytes(bytes).is_ok_and(|note| {
                    assert_eq!(note.to_bytes(), bytes);
                    true
                })
            })
            .count();
        assert_eq!(count, expected, "byte {position}");
    }
}

#[test]
fn random_bytes_give_the_same_bytes_or_an_error() {
    let mut random = Random::new(0x5eed_0004);
    let mut accepted = 0;
    for _ in 0..1_000_000 {
        let mut bytes = [0; Note::BYTES];
        bytes.fill_with(|| random.byte_below(256) >> random.below(8));
        if let Ok(note) = Note::from_bytes(bytes) {
            accepted += 1;
            assert_eq!(note.to_bytes(), bytes);
        }
    }
    assert!(accepted > 1000);
}

#[test]
fn a_cycle_names_a_pass_that_exists() {
    let cycles = (0..=u8::MAX).flat_map(|pass| (0..=u8::MAX).map(move |passes| (pass, passes)));
    let valid = cycles.filter(|(pass, passes)| PassCycle::new(*pass, *passes).is_ok());
    assert_eq!(valid.count(), 35);
}

#[test]
fn values_convert_to_those_of_the_modulation() {
    for (level, expected) in [(0, Norm::ZERO), (64, Norm::HALF), (128, Norm::ONE)] {
        assert_eq!(Norm::from(Level::new(level).unwrap()), expected);
    }
    for (balance, steps) in [(-64, -16_384), (0, 0), (64, 16_384)] {
        let amount = Amount::from(Balance::new(balance).unwrap());
        assert_eq!(amount, Amount::new(steps).unwrap());
    }
}
