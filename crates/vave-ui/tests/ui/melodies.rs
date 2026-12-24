use vave_seq::{ClipStep, Edit, Note, NoteLength, NoteNumber, Pitch};
use vave_ui::{Button, Control, Knob, Screen};

use crate::stage::{Stage, black, button, white};

/// The number of the leftmost key on track 2, whose octave starts lower.
const LOWEST: u8 = 29;

fn melody() -> Stage {
    let mut stage = Stage::new();
    stage.open(2, 0);
    assert_eq!(stage.interface.screen(), Screen::Steps);
    stage
}

/// Enters a note on `key` from step 0 for `steps` steps, and selects step `at`.
fn with_note(key: Control, steps: i8, at: i8) -> Stage {
    let mut stage = melody();
    stage.press(key);
    stage.turn(Knob::Select, steps - 1);
    stage.release(key);
    stage.turn(Knob::Select, at + 1 - steps);
    stage
}

#[test]
fn all_keys_enter_notes_at_the_selected_step() {
    let mut stage = melody();
    stage.tap(white(0));
    stage.turn(Knob::Select, 3);
    stage.tap(black(0));
    stage.tap(white(15));
    assert_eq!(
        stage.notes(2, 0),
        [
            (0, 16, LOWEST, 100),
            (3, 16, LOWEST + 1, 100),
            (3, 16, LOWEST + 26, 100)
        ]
    );
}

#[test]
fn held_keys_last_through_the_steps_and_shorten_on_the_way_back() {
    let mut stage = melody();
    stage.turn(Knob::Select, 4);
    stage.press(white(0));
    stage.press(white(2));
    stage.turn(Knob::Select, 5);
    let lengths = |stage: &Stage| {
        let notes = stage.notes(2, 0).into_iter();
        notes.map(|note| (note.0, note.1)).collect::<Vec<_>>()
    };
    assert_eq!(lengths(&stage), [(4, 96), (4, 96)]);
    stage.release(white(2));
    stage.turn(Knob::Select, -3);
    assert_eq!(lengths(&stage), [(4, 48), (4, 96)]);
    stage.turn(Knob::Select, -100);
    assert_eq!(lengths(&stage), [(4, 16), (4, 96)]);
    stage.turn(Knob::Select, 100);
    stage.release(white(0));
    assert_eq!(lengths(&stage), [(4, 96), (4, 960)]);
}

#[test]
fn an_existing_note_grows_from_its_present_length() {
    let mut stage = with_note(white(0), 4, 0);
    stage.press(white(0));
    stage.turn(Knob::Select, 2);
    stage.release(white(0));
    assert_eq!(stage.notes(2, 0), [(0, 96, LOWEST, 100)]);
}

#[test]
fn a_longer_note_takes_the_place_of_those_it_covers_when_released() {
    let mut stage = melody();
    stage.turn(Knob::Select, 3);
    stage.tap(white(0));
    stage.tap(white(1));
    stage.turn(Knob::Select, -3);
    stage.press(white(0));
    stage.turn(Knob::Select, 5);
    stage.turn(Knob::Select, -4);
    stage.release(white(0));
    assert_eq!(stage.notes(2, 0).len(), 3, "a note that was passed stays");
    stage.turn(Knob::Select, -1);
    stage.press(white(0));
    stage.turn(Knob::Select, 5);
    stage.release(white(0));
    let notes: Vec<_> = stage
        .notes(2, 0)
        .iter()
        .map(|note| (note.0, note.2))
        .collect();
    assert_eq!(notes, [(0, LOWEST), (3, LOWEST + 2)]);
}

#[test]
fn a_tap_removes_a_note_that_starts_at_the_selected_step_at_once() {
    let mut stage = with_note(white(0), 4, 0);
    stage.press(white(0));
    stage.wait(100);
    assert_eq!(stage.notes(2, 0).len(), 1);
    stage.release(white(0));
    assert_eq!(stage.notes(2, 0), []);
}

#[test]
fn a_tap_on_an_earlier_note_removes_it_only_after_the_time_for_a_second_one() {
    let mut stage = with_note(white(0), 4, 2);
    stage.tap(white(0));
    stage.wait(249);
    assert_eq!(stage.notes(2, 0), [(0, 64, LOWEST, 100)]);
    stage.wait(1);
    assert_eq!(stage.notes(2, 0), []);
}

#[test]
fn a_double_tap_splits_an_earlier_note_and_both_parts_keep_its_values() {
    let mut stage = with_note(white(0), 4, 3);
    stage.press(white(0));
    stage.turn(Knob::One, -10);
    stage.turn(Knob::Two, 5);
    stage.turn(Knob::Four, -2);
    stage.release(white(0));
    stage.tap(white(0));
    stage.wait(249);
    stage.tap(white(0));
    stage.wait(2_000);
    let notes = stage.notes(2, 0);
    assert_eq!(notes, [(0, 48, LOWEST, 60), (3, 16, LOWEST, 60)]);
    for note in stage.raw_notes(2, 0) {
        assert_eq!((note.pan().number(), note.chance().number()), (20, 90));
    }
}

#[test]
fn a_second_tap_after_the_time_enters_a_new_note() {
    let mut stage = with_note(white(0), 4, 2);
    stage.tap(white(0));
    stage.wait(250);
    stage.tap(white(0));
    assert_eq!(stage.notes(2, 0), [(2, 16, LOWEST, 100)]);
}

#[test]
fn a_second_press_that_is_held_or_changes_the_note_does_not_split_it() {
    let mut stage = with_note(white(0), 4, 2);
    stage.tap(white(0));
    stage.press(white(0));
    stage.wait(1_000);
    stage.release(white(0));
    stage.wait(1_000);
    assert_eq!(stage.notes(2, 0), [(0, 64, LOWEST, 100)]);
    stage.tap(white(0));
    stage.press(white(0));
    stage.turn(Knob::One, 1);
    stage.release(white(0));
    stage.wait(1_000);
    assert_eq!(stage.notes(2, 0), [(0, 64, LOWEST, 104)]);
}

#[test]
fn taps_on_two_different_notes_remove_both() {
    let mut stage = melody();
    for key in [white(0), white(1)] {
        stage.press(key);
    }
    stage.turn(Knob::Select, 3);
    for key in [white(0), white(1)] {
        stage.release(key);
    }
    stage.tap(white(0));
    stage.tap(white(1));
    stage.wait(250);
    assert_eq!(stage.notes(2, 0), []);
}

#[test]
fn a_tap_still_counts_when_the_step_or_the_screen_changes_at_once() {
    let mut stage = with_note(white(0), 4, 2);
    stage.tap(white(0));
    stage.turn(Knob::Select, 1);
    assert_eq!(stage.notes(2, 0), []);

    let mut stage = with_note(white(0), 4, 2);
    stage.tap(white(0));
    stage.tap(button(Button::Home));
    assert_eq!(stage.notes(2, 0), []);
}

#[test]
fn a_split_without_room_for_another_note_leaves_the_note_whole() {
    let mut stage = with_note(white(0), 4, 2);
    for key in 1..9 {
        stage.tap(white(key));
    }
    assert!(stage.interface.take_refusal().is_none());
    let before = stage.notes(2, 0);
    assert_eq!(before.len(), 9);
    stage.tap(white(0));
    stage.tap(white(0));
    stage.wait(1_000);
    assert_eq!(stage.notes(2, 0), before);
    assert!(stage.interface.take_refusal().is_some());
}

#[test]
fn the_octave_buttons_move_the_keys_by_12_notes() {
    let mut stage = melody();
    stage.tap(button(Button::OctaveUp));
    stage.tap(white(0));
    for _ in 0..9 {
        stage.tap(button(Button::OctaveDown));
    }
    stage.tap(white(0));
    let numbers: Vec<_> = stage.notes(2, 0).iter().map(|note| note.2).collect();
    assert_eq!(numbers, [17, LOWEST + 12]);
}

#[test]
fn a_key_that_was_down_before_the_editor_opened_changes_no_note() {
    let mut stage = Stage::with_demo();
    let before = stage.notes(2, 0);
    stage.press(white(8));
    stage.tap(button(Button::Edit));
    stage.turn(Knob::One, -5);
    stage.turn(Knob::Select, 5);
    stage.release(white(8));
    assert_eq!(stage.notes(2, 0), before);
}

#[test]
fn a_split_keeps_every_value_of_the_note() {
    let mut stage = with_note(white(0), 4, 3);
    stage.press(white(0));
    for (knob, detents) in [
        (Knob::One, -10),
        (Knob::Two, 5),
        (Knob::Three, 3),
        (Knob::Four, -2),
    ] {
        stage.turn(knob, detents);
    }
    stage.turn(Knob::Presets, 1);
    for (knob, detents) in [
        (Knob::One, 3),
        (Knob::Two, 2),
        (Knob::Three, 1),
        (Knob::Four, -4),
    ] {
        stage.turn(knob, detents);
    }
    stage.release(white(0));
    let [whole] = stage.raw_notes(2, 0)[..] else {
        panic!("one note");
    };
    assert_ne!(whole.engine_value().number(), 0);
    stage.tap(white(0));
    stage.tap(white(0));
    let [first, second] = stage.raw_notes(2, 0)[..] else {
        panic!("two notes");
    };
    let at = |note: Note, like: Note| note.with_step(like.step()).with_length(like.length());
    assert_eq!(first, at(whole, first));
    assert_eq!(second, at(whole, second));
    assert_eq!((first.step().number(), first.length().number()), (0, 720));
    assert_eq!((second.step().number(), second.length().number()), (3, 240));
}

#[test]
fn a_turn_back_stops_at_the_start_of_the_latest_held_note() {
    let mut stage = melody();
    stage.press(white(0));
    stage.turn(Knob::Select, 4);
    stage.press(white(2));
    stage.turn(Knob::Select, -10);
    for key in [white(0), white(2)] {
        stage.release(key);
    }
    stage.tap(white(4));
    let steps: Vec<_> = stage
        .notes(2, 0)
        .iter()
        .map(|note| (note.0, note.1))
        .collect();
    assert_eq!(steps, [(0, 80), (4, 16), (4, 16)]);
}

#[test]
fn a_tap_at_another_step_does_not_count_as_a_second_one() {
    let mut stage = with_note(white(0), 4, 2);
    stage.tap(white(0));
    stage.tap(white(1));
    assert_eq!(stage.notes(2, 0).len(), 1, "another key ends the wait");
}

#[test]
fn a_note_keeps_at_least_a_step_and_ends_with_the_last_page() {
    let number = NoteNumber::new(LOWEST).unwrap();
    let note = |step: u8, length: u16| {
        let step = ClipStep::new(step).unwrap();
        Note::new(step, NoteLength::new(length).unwrap(), Pitch::Note(number))
    };
    for (length, turn, expected) in [(360, -1, 240), (1_920, 61, 62 * 240)] {
        let mut stage = melody();
        let edit = Edit::Note(crate::stage::clip(2, 0), note(2, length));
        stage.session.edit(&edit).unwrap();
        stage.turn(Knob::Select, if turn < 0 { 3 } else { 2 });
        stage.press(white(0));
        stage.turn(Knob::Select, turn);
        stage.release(white(0));
        assert_eq!(stage.raw_notes(2, 0)[0].length().number(), expected);
    }
}
