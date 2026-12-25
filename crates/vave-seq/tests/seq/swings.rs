use vave_seq::{ClipStep, Note, NoteLength, NoteNumber, Pitch, RepeatLevel, Repeats, Swing};

#[test]
fn a_swing_lies_between_two_equal_steps_and_a_step_of_three_quarters() {
    for share in 0..=u8::MAX {
        let swing = Swing::new(share).ok().map(Swing::share);
        assert_eq!(swing, (50..=75).contains(&share).then_some(share));
    }
    assert_eq!(Swing::STRAIGHT.share(), 50);
}

#[test]
fn the_values_that_share_a_byte_leave_each_other_alone() {
    let levels = [RepeatLevel::Stays, RepeatLevel::Falls, RepeatLevel::Rises];
    let step = |number| ClipStep::new(number).unwrap();
    let pitch = Pitch::Note(NoteNumber::new(42).unwrap());
    let plain = Note::new(step(0), NoteLength::new(1).unwrap(), pitch);
    let mut stored = std::collections::HashSet::new();
    for number in 0..64 {
        for share in 50..=75 {
            for (count, level) in (1..=8).flat_map(|count| levels.map(|level| (count, level))) {
                let repeats = Repeats::new(count, level).unwrap();
                let swing = Swing::new(share).unwrap();
                let note = plain.with_repeats(repeats).with_swing(swing);
                let note = note.with_step(step(number));
                let other = plain.with_swing(swing).with_step(step(number));
                assert_eq!(note, other.with_repeats(repeats));
                assert_eq!(note, note.with_step(step(63)).with_step(step(number)));
                let values = (note.step(), note.repeats(), note.swing());
                assert_eq!(values, (step(number), repeats, swing));
                assert_eq!(Note::from_bytes(note.to_bytes()), Ok(note));
                assert!(stored.insert(note.to_bytes()));
            }
        }
    }
}
